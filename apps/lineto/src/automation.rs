mod security;

use lineto_automation::{
    Error,
    desktop::{self, Desktop, Outcome, Pending, Request},
};
use lineto_ui::LineToIoApp;
use serde_json::{Value, json};
use std::{
    io,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::NamedPipeServer,
    time::timeout,
};

pub fn attach(app: &mut LineToIoApp, ctx: egui::Context, instance: &str) -> io::Result<()> {
    let token = desktop::token().map_err(|e| io::Error::other(e.code))?;
    let address =
        desktop::address(instance).ok_or_else(|| io::Error::other("invalid_desktop_instance"))?;
    let (send, receive) = mpsc::sync_channel(32);
    let wake = ctx.clone();
    std::thread::Builder::new().name("lineto-automation".into()).spawn(move || {
        if serve(&address, &token, send, wake).is_err() {
            tracing::warn!(target: "automation", event = "bridge.stopped", reason = "pipe_failed");
            eprintln!("LineToIO automation pipe stopped");
        }
    })?;
    let mut desktop = Desktop::default();
    app.set_session_bridge(Box::new(move |session, busy| {
        for _ in 0..4 {
            match receive.try_recv() {
                Ok(pending) => desktop.run(session, busy, pending),
                Err(_) => break,
            }
        }
    }));
    Ok(())
}

fn serve(
    address: &str,
    token: &str,
    queue: mpsc::SyncSender<Pending>,
    ctx: egui::Context,
) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut pipe = security::create(address)?;
        tracing::info!(target: "automation", event = "bridge.ready", backend = "desktop");
        loop {
            pipe.connect().await?;
            let _ = connection(&mut pipe, token, &queue, &ctx).await;
            pipe.disconnect()?;
        }
    })
}

async fn connection(
    pipe: &mut NamedPipeServer,
    token: &str,
    queue: &mpsc::SyncSender<Pending>,
    ctx: &egui::Context,
) -> io::Result<()> {
    let mut frame = Vec::new();
    timeout(
        Duration::from_secs(2),
        BufReader::new(pipe.take(desktop::MAX_FRAME + 1)).read_until(b'\n', &mut frame),
    )
    .await??;
    if frame.len() as u64 > desktop::MAX_FRAME {
        return Err(io::Error::other("bridge_frame_limit"));
    }
    let request = serde_json::from_slice::<Request>(&frame).map_err(io::Error::other)?;
    if request.token != token {
        tracing::warn!(target: "automation", event = "bridge.rejected", reason = "unauthorized");
        return Err(io::Error::other("unauthorized"));
    }
    let trace = request
        .context()
        .ok_or_else(|| io::Error::other("invalid_trace"))?;
    let result = trace.enter(|| execute(queue, ctx, request, trace));
    let value = match result {
        Ok(value) => json!({"result":value}),
        Err(error) => json!({"error":error}),
    };
    let mut bytes = serde_json::to_vec(&value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    let sent = timeout(Duration::from_secs(2), pipe.write_all(&bytes)).await;
    trace.enter(|| {
        tracing::info!(target: "automation", event = "bridge.response_written",
        result = if matches!(sent,Ok(Ok(()))) {"ok"} else {"failed"})
    });
    sent?
}

fn execute(
    queue: &mpsc::SyncSender<Pending>,
    ctx: &egui::Context,
    request: Request,
    trace: lineto_log::Trace,
) -> lineto_automation::Result<Value> {
    let tool = request.tool.clone();
    tracing::info!(target: "automation", event = "bridge.received", backend = "desktop");
    let (reply, wait) = mpsc::sync_channel(1);
    queue
        .try_send(Pending {
            request,
            trace,
            queued: Instant::now(),
            reply,
        })
        .map_err(|_| Error::conflict("bridge_busy"))?;
    tracing::info!(target: "automation", event = "queue.accepted", backend = "desktop");
    ctx.request_repaint();
    let result = wait
        .recv_timeout(desktop::DEADLINE)
        .map_err(|_| Error::new("commit_unknown", "queue", 6))??;
    match result {
        Outcome::Value(value) => Ok(value),
        Outcome::Snapshot {
            doc,
            version,
            arguments,
        } => desktop::snapshot(&tool, &doc, &version, arguments),
    }
}
