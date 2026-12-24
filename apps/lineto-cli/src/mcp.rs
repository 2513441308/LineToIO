mod catalog;
mod tools;

use crate::{envelope, finish, workflow};
use lineto_automation::{Error, Files};
use lineto_log::Trace;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    time::Instant,
};
use tools::{Reply, Tools};

const MAX_FRAME: usize = 2 * 1024 * 1024;
const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Default, PartialEq)]
enum State {
    #[default]
    Starting,
    Initializing,
    Ready,
}

pub fn serve(files: &Files, instance: Option<&str>) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut buffer = Vec::new();
    let mut state = State::default();
    let mut tools = Tools::new(files, instance);
    loop {
        buffer.clear();
        let count = (&mut input)
            .take(MAX_FRAME as u64 + 1)
            .read_until(b'\n', &mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        let oversized = count > MAX_FRAME;
        if oversized && buffer.last() != Some(&b'\n') {
            input.skip_until(b'\n')?;
        }
        let request = if oversized {
            None
        } else {
            serde_json::from_slice::<Value>(&buffer).ok()
        };
        let trace = Trace::start(workflow(
            request
                .as_ref()
                .and_then(|r| r.pointer("/params/arguments/workflow_id")),
        ));
        trace.enter(|| {
            let start = Instant::now();
            tracing::info!(target: "automation", event = "request.received", source = "mcp", bytes = count as u64);
            let response = match request {
                Some(request) => dispatch(&mut state, &mut tools, request, trace),
                None => Some(protocol_error(Value::Null, -32700, if oversized {"frame_too_large"} else {"parse_error"},trace)),
            };
            let mut ok = true;
            let written = if let Some(value) = response {
                ok = value.get("error").is_none() && value.pointer("/result/isError") != Some(&Value::Bool(true));
                tracing::info!(target: "automation", event = "response.encoded", result = if ok {"ok"} else {"error"},
                    commit_count = value.pointer("/result/structuredContent/commit_count").and_then(|value| value.as_u64()),
                    publish_count = value.pointer("/result/structuredContent/publish_count").and_then(|value| value.as_u64()));
                let result = serde_json::to_writer(&mut output,&value).map_err(io::Error::other)
                    .and_then(|()| writeln!(output)).and_then(|()| output.flush());
                tracing::info!(target: "automation", event = "response.written", result = if result.is_ok() {"ok"} else {"failed"});
                result
            } else { Ok(()) };
            finish(start,ok,written.is_ok(),None);
            written
        })?;
    }
}

fn dispatch(
    state: &mut State,
    tools: &mut Tools<'_>,
    request: Value,
    trace: Trace,
) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request["method"].as_str();
    if request["jsonrpc"] != "2.0"
        || method.is_none()
        || id
            .as_ref()
            .is_some_and(|v| !v.is_string() && !v.is_i64() && !v.is_u64())
    {
        return Some(protocol_error(
            Value::Null,
            -32600,
            "invalid_request",
            trace,
        ));
    }
    let method = method?;
    tracing::info!(target: "automation", event = "request.parsed", result = "ok");
    if id.is_none() {
        if method == "notifications/initialized" && *state == State::Initializing {
            *state = State::Ready;
            tracing::info!(target: "automation", event = "protocol.ready");
        }
        if method == "notifications/cancelled" {
            tracing::info!(target: "automation", event = "cancel.received", result = "no_active_request");
        }
        return None;
    }
    let id = id?;
    let result = match method {
        "initialize" if *state == State::Starting => {
            let requested = request
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str);
            let Some(requested) = requested else {
                return Some(protocol_error(id, -32602, "invalid_initialize", trace));
            };
            let negotiated = PROTOCOLS
                .iter()
                .find(|&&v| v == requested)
                .unwrap_or(&PROTOCOLS[0]);
            *state = State::Initializing;
            json!({"protocolVersion":negotiated,"capabilities":{"tools":{}},
                "serverInfo":{"name":"LineToIO","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        _ if *state != State::Ready => {
            return Some(protocol_error(id, -32002, "not_initialized", trace));
        }
        "tools/list" => catalog::list(tools.is_desktop()),
        "tools/call" => {
            let Some(name) = request.pointer("/params/name").and_then(Value::as_str) else {
                return Some(protocol_error(id, -32602, "invalid_tool_name", trace));
            };
            let mut args = request
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or(json!({}));
            let Some(fields) = args.as_object_mut() else {
                return Some(protocol_error(id, -32602, "invalid_arguments", trace));
            };
            if fields
                .remove("workflow_id")
                .is_some_and(|v| workflow(Some(&v)).is_none())
            {
                return Some(protocol_error(id, -32602, "invalid_workflow", trace));
            }
            trace
                .child()
                .enter(|| tool_result(tools.invoke(name, args), trace))
        }
        _ => return Some(protocol_error(id, -32601, "method_not_found", trace)),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn tool_result(result: Result<Reply, Error>, trace: Trace) -> Value {
    let (reply, is_error) = match result {
        Ok(reply) => (reply, false),
        Err(error) => {
            tracing::warn!(target: "automation", event = "tool.failed", reason = error.code, stage = error.stage);
            (json!({"result":"failed","error":error}).into(), true)
        }
    };
    let value = envelope(reply.data, trace);
    let mut content = vec![json!({"type":"text","text":value.to_string()})];
    if let Some(image) = reply.image {
        content.push(json!({"type":"image","mimeType":"image/png","data":image}));
    }
    json!({"content":content,"structuredContent":value,"isError":is_error})
}

fn protocol_error(id: Value, code: i32, message: &'static str, trace: Trace) -> Value {
    tracing::warn!(target: "automation", event = "protocol.failed", reason = message);
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message,"data":envelope(json!({}),trace)}})
}
