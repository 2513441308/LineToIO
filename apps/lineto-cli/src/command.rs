use crate::{Args, receipt};
use lineto_automation::{
    Batch, Error, Files, Query, Result, Session, View, apply, capabilities, encode_document,
    fingerprint, inspect, publish, read_bytes, render,
};
use serde_json::{Value, json};
use std::path::Path;

pub fn execute(files: &Files, mut args: Args) -> Result<Value> {
    if args.dry_run && args.command != "apply" {
        return Err(Error::input("unexpected_dry_run"));
    }
    match args.command.as_str() {
        "capabilities" => {
            args.done()?;
            Ok(capabilities())
        }
        "inspect" => inspect_file(files, args),
        "apply" => apply_file(files, args),
        "render" => render_file(files, args),
        "status" => {
            let key = args.take("--key")?;
            args.done()?;
            receipt::status(files, &key)
        }
        _ => Err(Error::input("unknown_command")),
    }
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Error::input("invalid_json"))
}

fn inspect_file(files: &Files, mut args: Args) -> Result<Value> {
    let input = args.take("--input")?;
    let query = args.options.remove("--query");
    args.done()?;
    let loaded = files.load(Path::new(&input))?;
    let query = query
        .map(|s| decode::<Query>(s.as_bytes()))
        .transpose()?
        .unwrap_or_default();
    inspect(&loaded.doc, &loaded.version, query)
}

fn apply_file(files: &Files, mut args: Args) -> Result<Value> {
    let file = args.take("--input")?;
    let source = files.input(Path::new(&file))?;
    let expected = args.take("--expected-version")?;
    let batch_file = args.take("--batch")?;
    let batch_bytes = read_bytes(&files.input(Path::new(&batch_file))?, 1024 * 1024)?;
    let batch = decode::<Batch>(&batch_bytes)?;
    let destination = if args.dry_run {
        None
    } else {
        Some(args.take("--out")?)
    };
    let key = if args.dry_run {
        None
    } else {
        Some(args.take("--key")?)
    };
    args.done()?;
    let perform = || {
        let loaded = files.load(&source)?;
        Error::check_version(&loaded.version, Some(&expected))?;
        let mut session = Session::new();
        session.load(loaded.doc);
        let mut result = apply(&mut session, &batch, args.dry_run)?;
        result["version"] = json!(loaded.version);
        Ok((session, result))
    };
    let (Some(destination), Some(key)) = (destination, key) else {
        return perform().map(|(_, result)| result);
    };
    let destination = files.output(Path::new(&destination))?;
    if !destination
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("lto"))
    {
        return Err(Error::input("expected_lto_extension"));
    }
    let request = fingerprint(&serde_json::to_vec(&json!({
        "source":source,"destination":destination,"version":expected,"batch":fingerprint(&batch_bytes)
    })).map_err(|_| Error::new("request_encode_failed", "validate", 7))?);
    receipt::publish(&key, &request, &destination, || {
        let (session, result) = perform()?;
        Ok((encode_document(session.doc())?, result))
    })
}

fn render_file(files: &Files, mut args: Args) -> Result<Value> {
    let input = args.take("--input")?;
    let destination = args.take("--out")?;
    let expected = args.options.remove("--expected-version");
    args.options.insert("--out".into(), destination.clone());
    let mut params = view_options(&mut args)?;
    params.as_object_mut().map(|fields| fields.remove("output"));
    args.done()?;
    let view: View = serde_json::from_value(params).map_err(|_| Error::input("invalid_view"))?;
    let loaded = files.load(Path::new(&input))?;
    Error::check_version(&loaded.version, expected.as_deref())?;
    let destination = files.output(Path::new(&destination))?;
    let image = render(&loaded.doc, view)?;
    save_image(image, &destination, &loaded.version)
}

pub fn save_image(
    image: lineto_automation::Image,
    destination: &Path,
    version: &str,
) -> Result<Value> {
    if !destination
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(image.extension))
    {
        return Err(Error::input("image_extension_mismatch"));
    }
    let id = publish(destination, &image.bytes)?;
    let mut result = image.metadata;
    result["version"] = json!(version);
    result["artifact_id"] = json!(id);
    result["result"] = json!("ok");
    Ok(result)
}

fn size(input: Option<String>) -> Result<Option<u16>> {
    input
        .map(|s| s.parse().map_err(|_| Error::input("invalid_size")))
        .transpose()
}

pub fn view_options(args: &mut Args) -> Result<Value> {
    let destination = args.take("--out")?;
    let scope = args.options.remove("--scope");
    let width = size(args.options.remove("--width"))?;
    let height = size(args.options.remove("--height"))?;
    let background = args
        .options
        .remove("--background")
        .unwrap_or_else(|| "white".into());
    let value = match scope.as_deref().unwrap_or("all") {
        "all" => json!({"type":"all"}),
        "region" => {
            let bounds = args
                .take("--bounds")?
                .split(',')
                .map(str::parse::<f64>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| Error::input("invalid_bounds"))?;
            json!({"type":"region","bounds":bounds})
        }
        "objects" => {
            json!({"type":"objects","ids":args.take("--ids")?.split(',').collect::<Vec<_>>()})
        }
        _ => return Err(Error::input("invalid_scope")),
    };
    let format = args.options.remove("--format").unwrap_or_else(|| {
        Path::new(&destination)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase()
    });
    Ok(
        json!({"scope":value,"width":width,"height":height,"format":format,
        "background":background,"output":destination}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_options_preserve_background_for_headless_and_desktop()
    -> std::result::Result<(), String> {
        for mode in [None, Some("white"), Some("document"), Some("transparent")] {
            let mut input = vec!["render", "--out", "view.png"];
            if let Some(mode) = mode {
                input.extend(["--background", mode]);
            }
            let mut args = Args::parse(input.into_iter().map(str::to_owned).collect())
                .map_err(|e| format!("{e:?}"))?;
            let mut options = view_options(&mut args).map_err(|e| format!("{e:?}"))?;
            assert_eq!(options["background"], mode.unwrap_or("white"));
            args.done().map_err(|e| format!("{e:?}"))?;
            options
                .as_object_mut()
                .ok_or("expected options")?
                .remove("output");
            assert!(serde_json::from_value::<View>(options).is_ok());
        }
        Ok(())
    }
}
