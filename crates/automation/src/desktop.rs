use crate::{ApplyArguments, Batch, Document, Error, Query, Result, Session, apply, inspect};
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
        let args = request.arguments;
        // Validate the complete write contract before receipts or any mutation.
        // Desktop adds an idempotency key to the shared headless contract.
        let batch = if request.tool == "apply_batch" {
            let mut payload = args.clone();
            if let Some(fields) = payload.as_object_mut() {
                fields.remove("key");
            }
            Some(
                serde_json::from_value::<ApplyArguments>(payload)
                    .map_err(|_| Error::input("invalid_tool_arguments"))?,
            )
        } else {
            None
        };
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
                let args = batch.ok_or(Error::input("invalid_batch"))?;
                apply(
                    session,
                    &Batch {
                        operations: args.operations,
                    },
                    args.dry_run,
                )?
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_snapshot_honors_background_without_changing_document()
    -> std::result::Result<(), String> {
        let mut doc = Document::new();
        let mut settings = doc.settings();
        settings.background = Some([12, 34, 56, 128]);
        doc.set_settings(settings).map_err(|e| format!("{e:?}"))?;
        let before = crate::encode_document(&doc).map_err(|e| format!("{e:?}"))?;
        for (mode, expected) in [
            ("white", [255; 4]),
            ("document", [12, 34, 56, 128]),
            ("transparent", [0; 4]),
        ] {
            let result = snapshot(
                "render_view",
                &doc,
                "v1",
                json!({
                    "document":"active", "expected_version":"v1", "output":"test.png",
                    "width":8,"height":8,"background":mode
                }),
            )
            .map_err(|e| format!("{e:?}"))?;
            assert_eq!(result["background"], json!(expected));
            assert_eq!(result["version"], "v1");
            assert!(result["image"].as_str().is_some_and(|s| !s.is_empty()));
        }
        assert_eq!(
            crate::encode_document(&doc).map_err(|e| format!("{e:?}"))?,
            before
        );
        Ok(())
    }

    fn arguments(session: &Session) -> Value {
        json!({
            "document":format!("{}:{}", lineto_log::session_id(), session.document_generation()),
            "expected_version":format!("{}:{}", lineto_log::session_id(), session.doc_version()),
            "key":"test-write",
            "operations":[{"op":"add_shape","kind":"rectangle","bounds":[0,0,20,20]}]
        })
    }

    fn run(desktop: &mut Desktop, session: &mut Session, arguments: Value) -> Result<Value> {
        let trace = lineto_log::Trace::start(None);
        let (reply, result) = mpsc::sync_channel(1);
        desktop.run(
            session,
            false,
            Pending {
                request: Request {
                    token: String::new(),
                    workflow: String::new(),
                    trace: String::new(),
                    parent: String::new(),
                    tool: "apply_batch".into(),
                    arguments,
                },
                trace,
                queued: Instant::now(),
                reply,
            },
        );
        match result.recv().unwrap()? {
            Outcome::Value(value) => Ok(value),
            _ => panic!("expected write receipt"),
        }
    }

    #[test]
    fn invalid_write_arguments_leave_document_and_history_untouched() {
        for invalid in [json!("true"), json!(1), Value::Null, json!([]), json!({})] {
            let mut session = Session::new();
            let mut desktop = Desktop::default();
            let before = session.doc_version();
            let mut args = arguments(&session);
            args["dry_run"] = invalid;
            assert_eq!(
                run(&mut desktop, &mut session, args).unwrap_err().code,
                "invalid_tool_arguments"
            );
            assert_eq!(session.doc_version(), before);
            assert_eq!(session.doc().elements().len(), 0);
            assert!(!session.has_unsaved_changes());
            assert!(!session.history().can_undo());
            assert!(!session.history().can_redo());
            let args = arguments(&session);
            assert_eq!(
                run(&mut desktop, &mut session, args).unwrap()["result"],
                "applied"
            );
        }
    }

    #[test]
    fn unknown_write_fields_are_rejected_before_mutation() {
        let mut session = Session::new();
        let mut desktop = Desktop::default();
        let before = session.doc_version();
        let mut args = arguments(&session);
        args["dry_run"] = json!(true);
        args["dryRun"] = json!(true);
        assert_eq!(
            run(&mut desktop, &mut session, args).unwrap_err().code,
            "invalid_tool_arguments"
        );
        assert_eq!(session.doc_version(), before);
        assert!(!session.history().can_undo());
        assert!(!session.has_unsaved_changes());
    }

    #[test]
    fn boolean_and_default_write_modes_have_expected_side_effects() {
        for dry_run in [None, Some(false), Some(true)] {
            let mut session = Session::new();
            let mut desktop = Desktop::default();
            let before = session.doc_version();
            let mut args = arguments(&session);
            if let Some(value) = dry_run {
                args["dry_run"] = json!(value);
            }
            let planned = dry_run == Some(true);
            let value = run(&mut desktop, &mut session, args.clone()).unwrap();
            assert_eq!(value["result"], if planned { "planned" } else { "applied" });
            assert_eq!(value["commit_count"], u8::from(!planned));
            assert_eq!(session.doc().elements().len(), usize::from(!planned));
            assert_eq!(session.doc_version() == before, planned);
            assert_eq!(session.has_unsaved_changes(), !planned);
            assert_eq!(session.history().can_undo(), !planned);
            let replay = run(&mut desktop, &mut session, args).unwrap();
            assert_eq!(replay["commit_count"], 0);
            assert_eq!(replay["replayed"], true);
            session.undo();
            assert_eq!(session.doc().elements().len(), 0);
            assert!(!session.has_unsaved_changes());
        }
    }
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
