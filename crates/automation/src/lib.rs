pub mod desktop;
mod edit;
mod files;
mod inspect;
mod view;

pub use edit::{ApplyArguments, Batch, Operation, apply};
pub use files::{Files, Loaded, MAX_DOC, fingerprint, publish, publish_as, read_bytes};
pub use lineto_doc::Document;
pub use lineto_engine::Session;

pub fn encode_document(doc: &Document) -> Result<Vec<u8>> {
    let result = lineto_io::encode_document(doc);
    tracing::info!(target: "automation", event = "document.encode_result",
        result = if result.is_ok() {"ok"} else {"failed"});
    result.map_err(|_| Error::new("encode_failed", "encode", 5))
}
pub use inspect::{Query, inspect};
pub use view::{Background, Image, ImageFormat, Scope, View, render};

use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Serialize)]
pub struct Error {
    pub code: &'static str,
    pub stage: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<usize>,
    pub exit: u8,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(code: &'static str, stage: &'static str, exit: u8) -> Self {
        Self {
            code,
            stage,
            item: None,
            exit,
        }
    }
    pub fn input(code: &'static str) -> Self {
        Self::new(code, "validate", 2)
    }
    pub fn conflict(code: &'static str) -> Self {
        Self::new(code, "version", 4)
    }
    pub fn check_version(actual: &str, expected: Option<&str>) -> Result<()> {
        if expected.is_some_and(|version| version != actual) {
            return Err(Self::conflict("version_conflict"));
        }
        Ok(())
    }
}

pub fn capabilities() -> Value {
    json!({
        "contract_version": 1,
        "backend":"headless",
        "operations":["add_shape","move","resize","set_text","connect","delete","set_style"],
        "formats":["png","svg"],
        "render_scopes":["all","region","objects"],
        "render_backgrounds":["white","document","transparent"],
        "default_background":"white",
        "max_operations":256,
        "overwrite":false,
        "webpage_content":"placeholder"
    })
}

pub use lineto_io::write_new;
