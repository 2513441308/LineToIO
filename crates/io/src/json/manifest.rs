//! Versioned manifest for the binary `.lto` container.

use super::{
    Error, Object, Value, get_number, get_str, get_unsigned, groups, invalid, read_document,
    read_rect, read_rgba, syntax,
    writer::{ImageIds, write_elements, write_f64, write_rect, write_rgba, write_string},
};
use lineto_doc::{
    Document, DocumentGrid, DocumentLayer, DocumentSettings, ElementId, LayerId, RasterImage,
};
use lineto_geom::Point;
use std::sync::Arc;

pub(crate) const VERSION: u32 = 10;

fn checked_object<'a>(value: &'a Value, fields: &[&str]) -> Result<&'a Object, Error> {
    let obj = value
        .as_object()
        .ok_or_else(|| invalid("清单字段必须是对象"))?;
    if obj.keys().any(|key| !fields.contains(&key.as_str())) {
        return Err(invalid("清单含未知字段"));
    }
    Ok(obj)
}

fn array<'a>(obj: &'a Object, key: &str) -> Result<&'a [Value], Error> {
    obj.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(&format!("缺少数组字段 {key}")))
}

fn boolean(obj: &Object, key: &str) -> Result<bool, Error> {
    match obj.get(key) {
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(invalid(&format!("字段 {key} 必须是布尔值"))),
    }
}

pub(crate) struct Manifest {
    root: Object,
}

impl Manifest {
    pub(crate) fn parse(text: &str) -> Result<Self, Error> {
        let Value::Object(root) = syntax::parse(text)? else {
            return Err(invalid("清单顶层必须是对象"));
        };
        let version = get_unsigned(&root, "version")?;
        if version > VERSION {
            return Err(Error::UnsupportedVersion(version));
        }
        if version != VERSION
            || root.keys().any(|key| {
                ![
                    "version",
                    "assets",
                    "settings",
                    "layers",
                    "assignments",
                    "containers",
                    "groups",
                    "outlines",
                    "elements",
                ]
                .contains(&key.as_str())
            })
        {
            return Err(invalid("清单版本或字段无效"));
        }
        Ok(Self { root })
    }

    pub(crate) fn assets(&self) -> Result<Vec<&str>, Error> {
        array(&self.root, "assets")?
            .iter()
            .map(|value| match value.as_str() {
                Some(format @ ("png" | "jpeg")) => Ok(format),
                _ => Err(invalid("清单图像格式无效")),
            })
            .collect()
    }

    pub(crate) fn document(
        &self,
        load_image: impl FnMut(usize) -> Result<Arc<RasterImage>, Error>,
    ) -> Result<Document, Error> {
        let mut doc = read_document(VERSION, array(&self.root, "elements")?, load_image)
            .map_err(|failure| failure.error)?;
        doc.set_settings(read_settings(
            self.root
                .get("settings")
                .ok_or_else(|| invalid("缺少文档设置"))?,
        )?)
        .map_err(|_| invalid("文档设置无效"))?;
        let layers = array(&self.root, "layers")?
            .iter()
            .map(read_layer)
            .collect::<Result<_, _>>()?;
        let assignments = array(&self.root, "assignments")?
            .iter()
            .map(|item| {
                let item = checked_object(item, &["element", "layer"])?;
                Ok((
                    ElementId(get_unsigned(item, "element")?),
                    LayerId(get_unsigned(item, "layer")?),
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let links = array(&self.root, "containers")?
            .iter()
            .map(|item| {
                let item = checked_object(item, &["child", "parent"])?;
                Ok((
                    ElementId(get_unsigned(item, "child")?),
                    ElementId(get_unsigned(item, "parent")?),
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        doc.elements_mut()
            .restore_persisted_structure(layers, &assignments, &links)
            .map_err(invalid)?;
        groups::read(&self.root, VERSION, &mut doc, false)?;
        Ok(doc)
    }
}

fn read_layer(item: &Value) -> Result<DocumentLayer, Error> {
    let obj = checked_object(item, &["id", "name", "visible", "locked"])?;
    Ok(DocumentLayer {
        id: LayerId(get_unsigned(obj, "id")?),
        name: get_str(obj, "name")?.into(),
        visible: boolean(obj, "visible")?,
        locked: boolean(obj, "locked")?,
    })
}

fn read_settings(item: &Value) -> Result<DocumentSettings, Error> {
    let obj = checked_object(item, &["page", "background", "grid"])?;
    let grid = obj
        .get("grid")
        .map(|grid| -> Result<DocumentGrid, Error> {
            let grid = checked_object(grid, &["x", "y", "spacing"])?;
            Ok(DocumentGrid {
                origin: Point::new(get_number(grid, "x")?, get_number(grid, "y")?),
                spacing: get_number(grid, "spacing")?,
            })
        })
        .transpose()?;
    Ok(DocumentSettings {
        page: obj.get("page").map(read_rect).transpose()?,
        background: read_rgba(obj.get("background"))?,
        grid,
    })
}

pub(crate) fn encode(
    doc: &Document,
    ids: &ImageIds<'_>,
    formats: &[&str],
) -> Result<String, Error> {
    use std::fmt::Write as _;
    let mut out = format!("{{\"version\":{VERSION},\"assets\":[");
    for (index, format) in formats.iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        write_string(&mut out, format);
    }
    out.push_str("],\"settings\":");
    write_settings(&mut out, doc.settings())?;
    out.push_str(",\"layers\":[");
    let store = doc.elements();
    for (index, layer) in store.layers().iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"id\":{},\"visible\":{},\"locked\":{},\"name\":",
            layer.id.0, layer.visible, layer.locked
        );
        write_string(&mut out, &layer.name);
        out.push('}');
    }
    out.push_str("],\"assignments\":[");
    for (index, (element, layer)) in store.layer_assignments().enumerate() {
        if index != 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"element\":{},\"layer\":{}}}", element.0, layer.0);
    }
    out.push_str("],\"containers\":[");
    for (index, (child, parent)) in store.container_links().enumerate() {
        if index != 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"child\":{},\"parent\":{}}}", child.0, parent.0);
    }
    out.push(']');
    groups::write(&mut out, doc, false)?;
    write_elements(&mut out, doc, ids)?;
    out.push('}');
    syntax::check_generated(&out)?;
    Ok(out)
}

fn write_settings(out: &mut String, value: DocumentSettings) -> Result<(), Error> {
    out.push('{');
    if let Some(page) = value.page {
        out.push_str("\"page\":");
        write_rect(out, page)?;
    }
    if let Some(background) = value.background {
        if !out.ends_with('{') {
            out.push(',');
        }
        out.push_str("\"background\":");
        write_rgba(out, background);
    }
    if let Some(grid) = value.grid {
        if !out.ends_with('{') {
            out.push(',');
        }
        out.push_str("\"grid\":{\"x\":");
        write_f64(out, grid.origin.x)?;
        out.push_str(",\"y\":");
        write_f64(out, grid.origin.y)?;
        out.push_str(",\"spacing\":");
        write_f64(out, grid.spacing)?;
        out.push('}');
    }
    out.push('}');
    Ok(())
}
