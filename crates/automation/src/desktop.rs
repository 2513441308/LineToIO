use crate::{Batch, Document, Error, Query, Result, Session, apply, inspect};
use lineto_log::{Trace, TraceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::mpsc,
    time::{Duration, Instant},
};

pub const DEADLINE: Duration = Duration::from_secs(2);
pub const MAX_FRAME: u64 = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub token: String,
    pub workflow: String,
    pub trace: String,
    pub parent: String,
    pub tool: String,
    pub arguments: Value,
}

impl Request {
    pub fn context(&self) -> Option<Trace> {
        let workflow = TraceId::parse(&self.workflow)?;
        let request = TraceId::parse(&self.trace)?;
        let parent = TraceId::parse(&self.parent)?;
        Some(
            Trace {
                workflow,
                request,
                span: parent,
                parent: None,
            }
            .child(),
        )
    }
}

pub enum Outcome {
    Value(Value),
    Snapshot {
        doc: Document,
        version: String,
        arguments: Value,
    },
}

pub struct Pending {
    pub request: Request,
    pub trace: Trace,
    pub queued: Instant,
    pub reply: mpsc::SyncSender<Result<Outcome>>,
}

#[derive(Default)]
pub struct Desktop {
    completed: VecDeque<(String, String, Value)>,
    generation: Option<u64>,
}

impl Desktop {
    pub fn run(&mut self, session: &mut Session, busy: bool, pending: Pending) {
        pending.trace.child().enter(|| {
            let elapsed = pending.queued.elapsed();
            tracing::info!(target: "automation", event = "queue.started", queue_us = elapsed.as_micros() as u64);
            let result = if elapsed >= DEADLINE {
                Err(Error::new("queue_timeout", "queue", 6))
            } else {
                self.dispatch(session, busy, pending.request)
            };
            if let Err(error) = &result {
                tracing::warn!(target: "automation", event = "target.checked", result = "failed", reason = error.code);
            }
            let _ = pending.reply.send(result);
        });
    }

    fn dispatch(&mut self, session: &mut Session, busy: bool, request: Request) -> Result<Outcome> {
        if self.generation != Some(session.document_generation()) {
            self.generation = Some(session.document_generation());
            self.completed.clear();
        }
        let version = format!("{}:{}", lineto_log::session_id(), session.doc_version());
        let handle = format!(
            "{}:{}",
            lineto_log::session_id(),
            session.document_generation()
        );
        let mut args = request.arguments;
        match request.tool.as_str() {
            "list_documents" => {
                return Ok(Outcome::Value(
                    json!({"documents":[{"document":handle,"version":version,
                "dirty":session.has_unsaved_changes(),"pending_interaction":busy}]}),
                ));
            }
            "operation_status" => {
                let key = args["key"].as_str().ok_or(Error::input("missing_key"))?;
                let result = self
                    .completed
                    .iter()
                    .find(|(id, _, _)| id == key)
                    .map(|(_, _, v)| v.clone())
                    .ok_or(Error::new("commit_unknown", "receipt", 6))?;
                return Ok(Outcome::Value(result));
            }
            _ => {}
        }
        if args.get("document").and_then(Value::as_str) != Some(handle.as_str()) {
            return Err(Error::conflict("stale_document"));
        }
        // A drag can apply transient positions to the live Session.
        let write = matches!(request.tool.as_str(), "apply_batch" | "undo" | "redo");
        let expected = args.get("expected_version").and_then(Value::as_str);
        if matches!(
            request.tool.as_str(),
            "apply_batch" | "undo" | "redo" | "save_document"
        ) && expected.is_none()
        {
            return Err(Error::input("missing_version"));
        }
        tracing::info!(target: "automation", event = "target.checked", result = "ok", doc = session.doc_version().packed());
        if !write {
            if busy {
                return Err(Error::conflict("interaction_busy"));
            }
            Error::check_version(&version, expected)?;
            return match request.tool.as_str() {
                "inspect_document" | "render_view" | "save_document" => {
                    tracing::info!(target: "automation", event = "snapshot.ready", doc = session.doc_version().packed());
                    Ok(Outcome::Snapshot {
                        doc: session.doc().clone(),
                        version,
                        arguments: args,
                    })
                }
                _ => Err(Error::input("unknown_tool")),
            };
        }
        let key = args
            .get("key")
            .and_then(Value::as_str)
            .ok_or(Error::input("missing_key"))?
            .to_owned();
        if key.is_empty() || key.len() > 128 {
            return Err(Error::input("invalid_key"));
        }
        let hash = crate::fingerprint(
            &serde_json::to_vec(&json!([request.tool, args]))
                .map_err(|_| Error::input("invalid_request"))?,
        );
        if let Some((_, old, existing)) = self.completed.iter().find(|(id, _, _)| *id == key) {
            if *old != hash {
                return Err(Error::conflict("key_conflict"));
            }
            let mut value = existing.clone();
            value["replayed"] = json!(true);
            value["commit_count"] = json!(0);
            return Ok(Outcome::Value(value));
        }
        if busy {
            return Err(Error::conflict("interaction_busy"));
        }
        Error::check_version(&version, expected)?;
        let mut result = match request.tool.as_str() {
            "apply_batch" => {
                let operations = args
                    .get_mut("operations")
                    .map(Value::take)
                    .ok_or(Error::input("invalid_batch"))?;
                let batch = serde_json::from_value::<Batch>(json!({"operations":operations}))
                    .map_err(|_| Error::input("invalid_batch"))?;
                apply(session, &batch, args["dry_run"] == true)?
            }
            "undo" | "redo" => {
                let before = session.doc_version();
                if request.tool == "redo" {
                    session.redo();
                } else {
                    session.undo();
                }
                let changed = before != session.doc_version();
                json!({"result":if changed {"applied"} else {"unchanged"},"commit_count":u8::from(changed)})
            }
            _ => return Err(Error::input("unknown_tool")),
        };
        result["document"] = json!(handle);
        result["version"] = json!(format!(
            "{}:{}",
            lineto_log::session_id(),
            session.doc_version()
        ));
        result["receipt_id"] = json!(TraceId::allocate().to_string());
        self.completed.push_back((key, hash, result.clone()));
        if self.completed.len() > 128 {
            self.completed.pop_front();
        }
        Ok(Outcome::Value(result))
    }
}

pub fn snapshot(tool: &str, doc: &Document, version: &str, mut args: Value) -> Result<Value> {
    match tool {
        "inspect_document" => {
            let query = if args["query"].is_null() {
                Query::default()
            } else {
                serde_json::from_value(args["query"].take())
                    .map_err(|_| Error::input("invalid_query"))?
            };
            inspect(doc, version, query)
        }
        "render_view" => {
            if let Some(fields) = args.as_object_mut() {
                for key in ["document", "expected_version", "output"] {
                    fields.remove(key);
                }
            }
            let view = serde_json::from_value(args).map_err(|_| Error::input("invalid_view"))?;
            let image = crate::render(doc, view)?;
            if image.bytes.len() > 8 * 1024 * 1024 {
                return Err(Error::input("inline_image_limit"));
            }
            let mut data = image.metadata;
            data["version"] = json!(version);
            data["image"] = json!(encode(&image.bytes));
            data["extension"] = json!(image.extension);
            Ok(data)
        }
        "save_document" => {
            let bytes = crate::encode_document(doc)?;
            if bytes.len() > 8 * 1024 * 1024 {
                return Err(Error::input("snapshot_limit"));
            }
            Ok(json!({"version":version,"snapshot":encode(&bytes)}))
        }
        _ => Err(Error::input("unknown_tool")),
    }
}

fn encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn address(instance: &str) -> Option<String> {
    (!instance.is_empty()
        && instance.len() <= 64
        && instance
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
    .then(|| format!(r"\\.\pipe\LineToIO-{instance}"))
}

pub fn token() -> Result<String> {
    let token = std::env::var("LINETO_AUTOMATION_TOKEN")
        .map_err(|_| Error::input("missing_desktop_token"))?;
    if token.len() != 64 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::input("invalid_desktop_token"));
    }
    Ok(token)
}
