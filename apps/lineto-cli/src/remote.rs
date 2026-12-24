use crate::{Args, receipt};
use base64::{Engine, engine::general_purpose::STANDARD};
use lineto_automation::{Error, Files, Result, desktop, fingerprint, publish, read_bytes};
use lineto_log::Trace;
use serde_json::{Value, json};
use std::path::Path;

pub fn invoke(files: &Files, instance: &str, tool: &str, args: Value) -> Result<Value> {
    let output = args["output"]
        .as_str()
        .map(|p| files.output(Path::new(p)))
        .transpose()?;
    if tool == "save_document" && output.is_none() {
        return Err(Error::input("missing_output"));
    }
    let trace = Trace::current().unwrap_or_else(|| Trace::start(None));
    let request = desktop::Request {
        token: desktop::token()?,
        workflow: trace.workflow.to_string(),
        trace: trace.request.to_string(),
        parent: trace.span.to_string(),
        tool: tool.into(),
        arguments: args.clone(),
    };
    let address = desktop::address(instance).ok_or(Error::input("invalid_desktop_instance"))?;
    tracing::info!(target:"automation",event="bridge.sent",backend="desktop");
    let wire = exchange(&address, &request)?;
    tracing::info!(target:"automation",event="bridge.returned",backend="desktop");
    if let Some(error) = wire.get("error") {
        return Err(remote_error(error));
    }
    let mut value =
        wire.get("result")
            .cloned()
            .ok_or(Error::new("invalid_bridge_response", "bridge", 7))?;
    if let Some(output) = output {
        if tool == "save_document" {
            check_extension(&output, "lto")?;
            let key = args["key"].as_str().ok_or(Error::input("missing_key"))?;
            let bytes = decode(value["snapshot"].take())?;
            let request = fingerprint(
                &serde_json::to_vec(&json!([instance, tool, args, output, fingerprint(&bytes)]))
                    .map_err(|_| Error::input("invalid_request"))?,
            );
            let version = value["version"].take();
            return receipt::publish(key, &request, &output, || {
                Ok((
                    bytes,
                    json!({"result":"ok","version":version,"commit_count":0}),
                ))
            });
        }
        if tool == "render_view" {
            let extension = if value["extension"] == "svg" {
                "svg"
            } else {
                "png"
            };
            check_extension(&output, extension)?;
            let bytes = decode(value["image"].take())?;
            let artifact = publish(&output, &bytes)?;
            if let Some(fields) = value.as_object_mut() {
                fields.remove("image");
            }
            value["artifact_id"] = json!(artifact);
        }
    }
    Ok(value)
}

#[cfg(windows)]
fn exchange(address: &str, request: &desktop::Request) -> Result<Value> {
    use std::{io, time::Duration};
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::windows::named_pipe::ClientOptions,
        time::{sleep, timeout},
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::new("bridge_init_failed", "bridge", 7))?;
    runtime.block_on(async {
        let connect = async {
            loop {
                match ClientOptions::new()
                    .security_qos_flags(0x0001_0000)
                    .open(address)
                {
                    Ok(pipe) => return Ok(pipe),
                    Err(error) if error.raw_os_error() == Some(231) => {
                        sleep(Duration::from_millis(25)).await
                    }
                    Err(error) => return Err(error),
                }
            }
        };
        let mut pipe = timeout(Duration::from_secs(2), connect)
            .await
            .ok()
            .and_then(io::Result::ok)
            .ok_or(Error::new("desktop_unavailable", "bridge", 5))?;
        let mut bytes = serde_json::to_vec(request).map_err(|_| Error::input("invalid_request"))?;
        bytes.push(b'\n');
        if bytes.len() as u64 > desktop::MAX_FRAME {
            return Err(Error::input("bridge_frame_limit"));
        }
        let read = timeout(Duration::from_secs(35), async {
            pipe.write_all(&bytes).await?;
            let mut frame = Vec::new();
            BufReader::new(pipe.take(12 * 1024 * 1024))
                .read_until(b'\n', &mut frame)
                .await?;
            if frame.last() != Some(&b'\n') {
                return Err(io::Error::other("invalid_bridge_frame"));
            }
            serde_json::from_slice::<Value>(&frame).map_err(io::Error::other)
        })
        .await;
        read.ok()
            .and_then(io::Result::ok)
            .ok_or(Error::new("commit_unknown", "bridge", 6))
    })
}

#[cfg(not(windows))]
fn exchange(_address: &str, _request: &desktop::Request) -> Result<Value> {
    Err(Error::new("desktop_platform_unavailable", "bridge", 5))
}

fn remote_error(value: &Value) -> Error {
    let (code, stage, exit) = match value["code"].as_str() {
        Some("stale_document") => ("stale_document", "version", 4),
        Some("version_conflict") => ("version_conflict", "version", 4),
        Some("interaction_busy") => ("interaction_busy", "target", 4),
        Some("bridge_busy") => ("bridge_busy", "queue", 4),
        Some("queue_timeout") => ("queue_timeout", "queue", 6),
        Some("commit_unknown") => ("commit_unknown", "receipt", 6),
        Some("key_conflict") => ("key_conflict", "receipt", 4),
        Some("render_limit") => ("render_limit", "render", 5),
        Some("render_missing_glyph") => ("render_missing_glyph", "render", 5),
        Some("inline_image_limit") => ("inline_image_limit", "render", 5),
        Some("snapshot_limit") => ("snapshot_limit", "save", 5),
        Some("missing_element" | "unknown_alias") => ("missing_element", "validate", 2),
        _ => ("desktop_request_rejected", "validate", 2),
    };
    Error {
        item: value["item"].as_u64().and_then(|n| usize::try_from(n).ok()),
        ..Error::new(code, stage, exit)
    }
}

fn decode(value: Value) -> Result<Vec<u8>> {
    value
        .as_str()
        .and_then(|s| STANDARD.decode(s).ok())
        .ok_or(Error::new("invalid_bridge_payload", "bridge", 7))
}

fn check_extension(path: &Path, expected: &str) -> Result<()> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
    {
        Ok(())
    } else {
        Err(Error::input("output_extension_mismatch"))
    }
}

pub fn cli(files: &Files, instance: &str, mut args: Args) -> Result<Value> {
    let (tool, mut params) = match args.command.as_str() {
        "documents" => ("list_documents", json!({})),
        "status" => ("operation_status", json!({"key":args.take("--key")?})),
        "capabilities" => ("capabilities", json!({})),
        "inspect" => ("inspect_document", json!({"query":take_query(&mut args)?})),
        "apply" => {
            let batch = files.input(Path::new(&args.take("--batch")?))?;
            let bytes = read_bytes(&batch, 1024 * 1024)?;
            let batch: Value =
                serde_json::from_slice(&bytes).map_err(|_| Error::input("invalid_batch"))?;
            (
                "apply_batch",
                json!({"operations":batch["operations"],"key":args.take("--key")?,"dry_run":args.dry_run}),
            )
        }
        "undo" => ("undo", json!({"key":args.take("--key")?})),
        "redo" => ("redo", json!({"key":args.take("--key")?})),
        "save" => (
            "save_document",
            json!({"key":args.take("--key")?,"output":args.take("--out")?}),
        ),
        "render" => ("render_view", crate::command::view_options(&mut args)?),
        _ => return Err(Error::input("unknown_desktop_command")),
    };
    if !matches!(tool, "list_documents" | "operation_status" | "capabilities") {
        params["document"] = json!(args.take("--document")?);
        if let Some(version) = args.options.remove("--expected-version") {
            params["expected_version"] = json!(version);
        }
    }
    args.done()?;
    if tool == "capabilities" {
        let mut caps = lineto_automation::capabilities();
        caps["backend"] = json!("desktop");
        return Ok(caps);
    }
    if tool == "operation_status" {
        match receipt::status(files, params["key"].as_str().unwrap_or_default()) {
            Err(error) if error.code == "receipt_not_found" => {}
            result => return result,
        }
    }
    invoke(files, instance, tool, params)
}

fn take_query(args: &mut Args) -> Result<Value> {
    args.options
        .remove("--query")
        .map(|q| serde_json::from_str(&q).map_err(|_| Error::input("invalid_query")))
        .transpose()
        .map(|q| q.unwrap_or(json!({})))
}
