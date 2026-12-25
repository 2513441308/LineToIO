use lineto_automation::{Error, Files, Result, fingerprint};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
    time::{Duration, SystemTime},
};

const RETENTION: Duration = Duration::from_secs(24 * 60 * 60);

pub fn status(files: &Files, key: &str) -> Result<Value> {
    let claim = Claim::lock(key)?;
    let value = claim.read()?.ok_or(Error::conflict("receipt_not_found"))?;
    let destination = value["destination"].as_str().ok_or(failed())?;
    let destination = files.output(Path::new(destination))?;
    resolve(value, &destination)
}

fn resolve(value: Value, destination: &Path) -> Result<Value> {
    let body = value.get("body").ok_or(failed())?.clone();
    if !destination
        .symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_file())
    {
        return Err(Error::new("commit_unknown", "receipt", 6));
    }
    let expected = body["output_version"].as_str().ok_or(failed())?;
    let actual = lineto_automation::read_bytes(destination, lineto_automation::MAX_DOC);
    let receipt_id = body["receipt_id"].as_str().unwrap_or("unknown");
    let confirmed = actual.is_ok_and(|bytes| fingerprint(&bytes) == expected);
    tracing::info!(target: "automation", event = "receipt.reconciled", receipt_id, result = if confirmed {"committed"} else {"unknown"});
    if confirmed {
        Ok(body)
    } else {
        Err(Error::new("commit_unknown", "receipt", 6))
    }
}

pub fn publish(
    key: &str,
    request: &str,
    destination: &Path,
    produce: impl FnOnce() -> Result<(Vec<u8>, Value)>,
) -> Result<Value> {
    let claim = Claim::lock(key)?;
    let old = claim.read()?;
    tracing::info!(target: "automation", event = "receipt.checked", result = if old.is_some() {"found"} else {"new"});
    if let Some(value) = old {
        if value["request"] != request {
            return Err(Error::conflict("key_conflict"));
        }
        let mut result = resolve(value, destination)?;
        result["replayed"] = json!(true);
        result["commit_count"] = json!(0);
        result["publish_count"] = json!(0);
        return Ok(result);
    }
    if destination.symlink_metadata().is_ok() {
        return Err(Error::conflict("output_exists"));
    }
    let (bytes, mut body) = produce()?;
    body["output_version"] = json!(fingerprint(&bytes));
    let id = lineto_log::TraceId::allocate().to_string();
    body["receipt_id"] = json!(id);
    body["artifact_id"] = json!(id);
    body["publish_count"] = json!(1);
    claim.store(&json!({"request":request,"destination":destination,"body":body}))?;
    match lineto_automation::publish_as(destination, &bytes, &id) {
        Ok(()) => {}
        Err(error) => {
            if error.code != "published_unverified" {
                let _ = fs::remove_file(&claim.path);
            }
            return Err(error);
        }
    };
    Ok(body)
}

struct Claim {
    path: std::path::PathBuf,
    _lock: File,
}

impl Claim {
    fn lock(key: &str) -> Result<Self> {
        if key.is_empty() || key.len() > 128 {
            return Err(Error::input("invalid_key"));
        }
        let dir = lineto_log::writer::log_dir()
            .ok_or(failed())?
            .join("receipts");
        fs::create_dir_all(&dir).map_err(|_| failed())?;
        let name = fingerprint(key.as_bytes());
        let path = dir.join(format!("{name}.json"));
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(format!("{name}.lock")))
            .map_err(|_| failed())?;
        file.try_lock()
            .map_err(|_| Error::conflict("receipt_busy"))?;
        Ok(Self { path, _lock: file })
    }

    fn read(&self) -> Result<Option<Value>> {
        let modified = match self.path.metadata().and_then(|m| m.modified()) {
            Ok(modified) => modified,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(failed()),
        };
        if SystemTime::now()
            .duration_since(modified)
            .is_ok_and(|d| d > RETENTION)
        {
            fs::remove_file(&self.path).map_err(|_| failed())?;
            return Ok(None);
        }
        let bytes = fs::read(&self.path).map_err(|_| failed())?;
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| failed())
    }

    fn store(&self, value: &Value) -> Result<()> {
        let bytes = serde_json::to_vec(value).map_err(|_| failed())?;
        lineto_automation::write_new(&self.path, &bytes).map_err(|_| failed())?;
        Ok(())
    }
}

fn failed() -> Error {
    Error::new("receipt_io_failed", "receipt", 5)
}
