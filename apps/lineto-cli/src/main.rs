mod command;
mod mcp;
mod receipt;
mod remote;

use lineto_automation::{Error, Files, Result};
use lineto_log::{
    Trace, TraceId,
    writer::{self, AutomationRole, Format},
};
use serde_json::{Value, json};
use std::{collections::HashMap, io::Write, path::PathBuf, process::ExitCode, time::Instant};

const HELP: &str = "lineto-cli [--read-root DIR] [--write-root DIR] COMMAND [OPTIONS]
  capabilities
  inspect --input FILE [--query JSON]
  apply --input FILE --expected-version VERSION --batch FILE --key KEY --out FILE
  apply --input FILE --expected-version VERSION --batch FILE --dry-run
  render --input FILE --out FILE [--scope all|region|objects] [--bounds x,y,w,h] [--ids id,id]
         [--width N] [--height N] [--format png|svg] [--expected-version VERSION]
         [--background white|document|transparent] (default: white)
  status --key KEY
  mcp
  --desktop INSTANCE documents|inspect|apply|render|undo|redo|save|status|mcp

CLI results are JSON. Automation logs are written under LINETO_LOG_DIR or the user log directory.
";

fn main() -> ExitCode {
    let raw: Vec<_> = std::env::args_os().skip(1).collect();
    if raw.is_empty() || raw == ["--help"] {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let is_mcp = raw.iter().any(|a| a == "mcp");
    let role = if is_mcp {
        AutomationRole::Mcp
    } else {
        AutomationRole::Cli
    };
    let _writer = writer::init_automation(Format::Json, Some(role));
    tracing::info!(target: "automation", event = "process.started",
        source = if is_mcp {"mcp"} else {"cli"}, backend = "headless", format = env!("CARGO_PKG_VERSION"));
    let workflow = raw
        .windows(2)
        .find(|pair| pair[0] == "--workflow-id")
        .and_then(|pair| pair[1].to_str())
        .and_then(TraceId::parse);
    let trace = Trace::start(workflow);
    trace.enter(|| run(raw, trace))
}

fn run(raw: Vec<std::ffi::OsString>, trace: Trace) -> ExitCode {
    let started = Instant::now();
    tracing::info!(target: "automation", event = "request.received", source = "cli", count = raw.len() as u64);
    let parsed = raw
        .into_iter()
        .map(|arg| {
            arg.into_string()
                .map_err(|_| Error::input("invalid_argument"))
        })
        .collect::<Result<Vec<_>>>()
        .and_then(Args::parse);
    tracing::info!(target: "automation", event = "request.parsed", result = if parsed.is_ok() {"ok"} else {"failed"});
    let prepared = parsed.and_then(|mut args| {
        if args
            .options
            .remove("--workflow-id")
            .is_some_and(|id| TraceId::parse(&id).is_none())
        {
            return Err(Error::input("invalid_workflow"));
        }
        Ok((Files::new(&args.read, &args.write)?, args))
    });
    match prepared {
        Ok((files, args))
            if args.command == "mcp"
                && args.options.keys().all(|key| key == "--desktop")
                && !args.dry_run =>
        {
            tracing::info!(target: "automation", event = "request.finished", result = "ok", stage = "startup");
            let result = mcp::serve(&files, args.options.get("--desktop").map(String::as_str));
            let ok = result.is_ok();
            tracing::info!(target: "automation", event = "process.stopped", result = if ok {"ok"} else {"failed"});
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(6)
            }
        }
        prepared => {
            let result = prepared.and_then(|(files, mut args)| {
                if let Some(instance) = args.options.remove("--desktop") {
                    remote::cli(&files, &instance, args)
                } else {
                    command::execute(&files, args)
                }
            });
            respond(result, trace, started)
        }
    }
}

fn respond(result: Result<Value>, trace: Trace, started: Instant) -> ExitCode {
    let (value, exit, reason) = match result {
        Ok(value) => (value, 0, None),
        Err(error) => (
            json!({"result":"failed","error":error}),
            error.exit,
            Some(error.code),
        ),
    };
    let value = envelope(value, trace);
    tracing::info!(target: "automation", event = "response.encoded",
        commit_count = value["commit_count"].as_u64(), publish_count = value["publish_count"].as_u64());
    let mut out = std::io::stdout().lock();
    let written = serde_json::to_writer(&mut out, &value).is_ok()
        && writeln!(out).and_then(|()| out.flush()).is_ok();
    tracing::info!(target: "automation", event = "response.written", result = if written {"ok"} else {"failed"});
    finish(started, exit == 0, written, reason);
    ExitCode::from(if written { exit } else { 6 })
}

fn envelope(mut value: Value, trace: Trace) -> Value {
    value["trace_id"] = json!(trace.request.to_string());
    value["workflow_id"] = json!(trace.workflow.to_string());
    value
}

fn finish(start: Instant, ok: bool, written: bool, reason: Option<&'static str>) {
    tracing::info!(target: "automation", event = "request.finished",
        duration_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
        result = if !written {"delivery_failed"} else if ok {"ok"} else {"failed"}, reason);
}

struct Args {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    command: String,
    options: HashMap<String, String>,
    dry_run: bool,
}

impl Args {
    fn parse(input: Vec<String>) -> Result<Self> {
        let mut args = Self {
            read: Vec::new(),
            write: Vec::new(),
            command: String::new(),
            options: HashMap::new(),
            dry_run: false,
        };
        let mut input = input.into_iter();
        while let Some(arg) = input.next() {
            match arg.as_str() {
                "--read-root" => args
                    .read
                    .push(input.next().ok_or(Error::input("missing_root"))?.into()),
                "--write-root" => args
                    .write
                    .push(input.next().ok_or(Error::input("missing_root"))?.into()),
                "--json" => {}
                "--dry-run" => args.dry_run = true,
                _ if arg.starts_with("--") => {
                    let value = input.next().ok_or(Error::input("missing_option_value"))?;
                    if args.options.insert(arg, value).is_some() {
                        return Err(Error::input("duplicate_option"));
                    }
                }
                _ if args.command.is_empty() => args.command = arg,
                _ => return Err(Error::input("unexpected_argument")),
            }
        }
        Ok(args)
    }

    fn take(&mut self, key: &str) -> Result<String> {
        self.options
            .remove(key)
            .ok_or(Error::input("missing_option"))
    }

    fn done(&self) -> Result<()> {
        if self.options.is_empty() {
            Ok(())
        } else {
            Err(Error::input("unknown_option"))
        }
    }
}

fn workflow(value: Option<&Value>) -> Option<TraceId> {
    value.and_then(Value::as_str).and_then(TraceId::parse)
}
