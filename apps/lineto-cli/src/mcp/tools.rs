use crate::{command::save_image, receipt};
use base64::{Engine, engine::general_purpose::STANDARD};
use lineto_automation::{
    ApplyArguments as Apply, Batch, Error, Files, Query, Result, Session, View, apply,
    capabilities, encode_document, fingerprint, inspect, render,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path};

const MAX_SESSIONS: usize = 16;

pub struct Tools<'a> {
    files: &'a Files,
    instance: Option<&'a str>,
    documents: HashMap<String, Document>,
}

struct Document {
    session: Session,
    source_version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inspect {
    document: String,
    expected_version: Option<String>,
    #[serde(default)]
    query: Query,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Render {
    document: String,
    expected_version: Option<String>,
    output: Option<String>,
    #[serde(default)]
    scope: lineto_automation::Scope,
    width: Option<u16>,
    height: Option<u16>,
    #[serde(default)]
    format: lineto_automation::ImageFormat,
    #[serde(default)]
    background: lineto_automation::Background,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    document: String,
    expected_version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    document: String,
    expected_version: String,
    output: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Close {
    document: String,
    #[serde(default)]
    discard: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Status {
    key: String,
}

pub struct Reply {
    pub data: Value,
    pub image: Option<String>,
}

impl From<Value> for Reply {
    fn from(data: Value) -> Self {
        Self { data, image: None }
    }
}

impl<'a> Tools<'a> {
    pub fn new(files: &'a Files, instance: Option<&'a str>) -> Self {
        Self {
            files,
            instance,
            documents: HashMap::new(),
        }
    }

    pub fn is_desktop(&self) -> bool {
        self.instance.is_some()
    }

    fn desktop(&self, instance: &str, tool: &str, args: Value) -> Result<Reply> {
        if tool == "capabilities" {
            let mut caps = capabilities();
            caps["backend"] = json!("desktop");
            return Ok(caps.into());
        }
        if matches!(tool, "open_document" | "close_document") {
            return Err(Error::input("tool_unavailable_in_desktop"));
        }
        if tool == "operation_status" {
            let args: Status = decode(args)?;
            return match receipt::status(self.files, &args.key) {
                Ok(data) => Ok(data.into()),
                Err(error) if error.code == "receipt_not_found" => {
                    crate::remote::invoke(self.files, instance, tool, json!({"key":args.key}))
                        .map(Into::into)
                }
                Err(error) => Err(error),
            };
        }
        let mut data = crate::remote::invoke(self.files, instance, tool, args)?;
        let image = data
            .as_object_mut()
            .and_then(|fields| fields.remove("image"))
            .and_then(|value| value.as_str().map(str::to_owned));
        if image.is_some() && data["extension"] != "png" {
            return Err(Error::input("svg_requires_output"));
        }
        Ok(Reply { data, image })
    }

    pub fn invoke(&mut self, tool: &str, args: Value) -> Result<Reply> {
        if let Some(instance) = self.instance {
            return self.desktop(instance, tool, args);
        }
        let result = match tool {
            "capabilities" => {
                decode::<Empty>(args)?;
                capabilities()
            }
            "open_document" => self.open(decode(args)?)?,
            "list_documents" => {
                decode::<Empty>(args)?;
                self.list()
            }
            "inspect_document" => self.inspect(decode(args)?)?,
            "render_view" => return self.render(decode(args)?),
            "apply_batch" => self.apply(decode(args)?)?,
            "undo" => self.history(decode(args)?, false)?,
            "redo" => self.history(decode(args)?, true)?,
            "save_document" => self.save(decode(args)?)?,
            "close_document" => self.close(decode(args)?)?,
            "operation_status" => receipt::status(self.files, &decode::<Status>(args)?.key)?,
            _ => return Err(Error::input("unknown_tool")),
        };
        Ok(result.into())
    }

    fn open(&mut self, args: Open) -> Result<Value> {
        if self.documents.len() >= MAX_SESSIONS {
            return Err(Error::conflict("session_limit"));
        }
        let loaded = self.files.load(Path::new(&args.path))?;
        let id = lineto_log::TraceId::allocate().to_string();
        let mut session = Session::new();
        session.load(loaded.doc);
        let version = version(&id, &session);
        self.documents.insert(
            id.clone(),
            Document {
                session,
                source_version: loaded.version.clone(),
            },
        );
        Ok(json!({"document":id,"version":version,"source_version":loaded.version}))
    }

    fn get(&self, id: &str) -> Result<&Session> {
        self.documents
            .get(id)
            .map(|doc| &doc.session)
            .ok_or(Error::input("unknown_document"))
    }

    fn get_mut(&mut self, id: &str, expected: &str) -> Result<&mut Session> {
        let session = &mut self
            .documents
            .get_mut(id)
            .ok_or(Error::input("unknown_document"))?
            .session;
        Error::check_version(&version(id, session), Some(expected))?;
        Ok(session)
    }

    fn list(&self) -> Value {
        let mut documents = self.documents.iter().map(|(id, doc)| json!({
            "document":id,"version":version(id,&doc.session),"dirty":doc.session.has_unsaved_changes(),
            "source_version":doc.source_version
        })).collect::<Vec<_>>();
        documents.sort_by(|a, b| a["document"].as_str().cmp(&b["document"].as_str()));
        json!({"documents":documents})
    }

    fn inspect(&self, args: Inspect) -> Result<Value> {
        let session = self.get(&args.document)?;
        let version = version(&args.document, session);
        Error::check_version(&version, args.expected_version.as_deref())?;
        inspect(session.doc(), &version, args.query)
    }

    fn apply(&mut self, args: Apply) -> Result<Value> {
        let session = self.get_mut(&args.document, &args.expected_version)?;
        let mut response = apply(
            session,
            &Batch {
                operations: args.operations,
            },
            args.dry_run,
        )?;
        response["version"] = json!(version(&args.document, session));
        Ok(response)
    }

    fn history(&mut self, args: History, redo: bool) -> Result<Value> {
        let session = self.get_mut(&args.document, &args.expected_version)?;
        let before = session.doc_version();
        if redo {
            session.redo();
        } else {
            session.undo();
        }
        let changed = session.doc_version() != before;
        Ok(json!({"version":version(&args.document,session),
            "result":if changed {"applied"} else {"unchanged"}, "commit_count":u8::from(changed)}))
    }

    fn save(&mut self, args: Save) -> Result<Value> {
        let path = self.files.output(Path::new(&args.output))?;
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lto"))
        {
            return Err(Error::input("expected_lto_extension"));
        }
        let session = self.get_mut(&args.document, &args.expected_version)?;
        let bytes = encode_document(session.doc())?;
        let request = fingerprint(
            &serde_json::to_vec(&json!([
                args.document,
                args.expected_version,
                path,
                fingerprint(&bytes)
            ]))
            .map_err(|_| Error::new("request_encode_failed", "save", 7))?,
        );
        let result = receipt::publish(&args.key, &request, &path, || {
            Ok((
                bytes,
                json!({"result":"ok","version":args.expected_version,"commit_count":0}),
            ))
        })?;
        session.mark_saved();
        Ok(result)
    }

    fn render(&self, args: Render) -> Result<Reply> {
        let session = self.get(&args.document)?;
        let version = version(&args.document, session);
        Error::check_version(&version, args.expected_version.as_deref())?;
        let output = args
            .output
            .map(|p| self.files.output(Path::new(&p)))
            .transpose()?;
        let view = View {
            scope: args.scope,
            width: args.width,
            height: args.height,
            format: args.format,
            background: args.background,
        };
        let image = render(session.doc(), view)?;
        if let Some(path) = output {
            return Ok(save_image(image, &path, &version)?.into());
        }
        if image.mime != "image/png" {
            return Err(Error::input("svg_requires_output"));
        }
        if image.bytes.len() > 8 * 1024 * 1024 {
            return Err(Error::input("inline_image_limit"));
        }
        let mut data = image.metadata;
        data["version"] = json!(version);
        Ok(Reply {
            data,
            image: Some(STANDARD.encode(image.bytes)),
        })
    }

    fn close(&mut self, args: Close) -> Result<Value> {
        if self.get(&args.document)?.has_unsaved_changes() && !args.discard {
            return Err(Error::conflict("unsaved_document"));
        }
        self.documents.remove(&args.document);
        Ok(json!({"result":"closed"}))
    }
}

fn version(id: &str, session: &Session) -> String {
    format!("{id}:{}", session.doc_version())
}

fn decode<T: serde::de::DeserializeOwned>(args: Value) -> Result<T> {
    let decoded = serde_json::from_value(args).map_err(|_| Error::input("invalid_tool_arguments"));
    tracing::info!(target: "automation", event = "schema.checked",
        result = if decoded.is_ok() {"ok"} else {"failed"});
    decoded
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_render_accepts_all_background_modes_and_rejects_invalid_types()
    -> std::result::Result<(), String> {
        let files = Files::new(&[], &[]).map_err(|e| format!("{e:?}"))?;
        let mut tools = Tools::new(&files, None);
        let mut doc = lineto_automation::Document::new();
        let mut settings = doc.settings();
        settings.background = Some([12, 34, 56, 128]);
        doc.set_settings(settings).map_err(|e| format!("{e:?}"))?;
        let mut session = Session::new();
        session.load(doc);
        let before = session.doc_version();
        tools.documents.insert(
            "test".into(),
            Document {
                session,
                source_version: "source".into(),
            },
        );
        for (mode, expected) in [
            (None, [255; 4]),
            (Some("white"), [255; 4]),
            (Some("document"), [12, 34, 56, 128]),
            (Some("transparent"), [0; 4]),
        ] {
            let mut args = json!({"document":"test", "width":8,"height":8});
            if let Some(mode) = mode {
                args["background"] = json!(mode);
            }
            let reply = tools
                .invoke("render_view", args)
                .map_err(|e| format!("{e:?}"))?;
            assert_eq!(reply.data["background"], json!(expected));
            assert!(reply.image.is_some());
        }
        for invalid in [json!("auto"), json!(true), Value::Null] {
            let result = tools.invoke(
                "render_view",
                json!({"document":"test","background":invalid}),
            );
            assert!(matches!(
                result,
                Err(Error {
                    code: "invalid_tool_arguments",
                    ..
                })
            ));
        }
        let session = tools.get("test").map_err(|e| format!("{e:?}"))?;
        assert_eq!(session.doc_version(), before);
        assert!(!session.has_unsaved_changes());
        Ok(())
    }
}
