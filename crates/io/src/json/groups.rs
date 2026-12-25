use std::fmt::Write;

use super::{Error, Object, Value, invalid, write_f64};
use lineto_doc::{Document, ElementId};
use lineto_geom::Point;

pub(super) fn needs_v10(doc: &Document) -> bool {
    doc.elements().groups().next().is_some() || doc.elements().outlines().next().is_some()
}

pub(super) fn write(out: &mut String, doc: &Document) -> Result<(), Error> {
    write_outlines(out, doc)?;
    write_groups(out, doc);
    Ok(())
}

fn write_groups(out: &mut String, doc: &Document) {
    let mut groups = doc.elements().groups().peekable();
    if groups.peek().is_none() {
        return;
    }
    out.push_str(",\n  \"groups\": [");
    for (index, group) in groups.enumerate() {
        if index != 0 {
            out.push(',');
        }
        out.push('[');
        for (index, id) in group.iter().enumerate() {
            if index != 0 {
                out.push(',');
            }
            let _ = write!(out, "{}", id.0);
        }
        out.push(']');
    }
    out.push(']');
}

pub(super) fn read(root: &Object, version: u32, doc: &mut Document) -> Result<(), Error> {
    read_outlines(root.get("outlines"), version, doc)?;
    read_groups(root.get("groups"), version, doc)
}

fn read_groups(value: Option<&Value>, version: u32, doc: &mut Document) -> Result<(), Error> {
    let Some(value) = value else {
        return Ok(());
    };
    if version < 10 {
        return Err(invalid("编组需要版本 10 或更高"));
    }
    for group in value.as_array().ok_or_else(|| invalid("编组列表无效"))? {
        let members = group
            .as_array()
            .ok_or_else(|| invalid("编组成员列表无效"))?;
        let ids = members
            .iter()
            .map(|member| {
                unsigned(member)
                    .map(ElementId)
                    .ok_or_else(|| invalid("编组成员编号无效"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        doc.elements_mut()
            .restore_group(ids)
            .map_err(|_| invalid("编组成员缺失、重复或不足两个"))?;
    }
    Ok(())
}

fn unsigned<T: std::str::FromStr>(value: &Value) -> Option<T> {
    let Value::Number(raw) = value else {
        return None;
    };
    raw.bytes()
        .all(|digit| digit.is_ascii_digit())
        .then(|| raw.parse().ok())
        .flatten()
}

pub(super) fn get_unsigned<T: std::str::FromStr>(obj: &Object, key: &str) -> Result<T, Error> {
    if let Some(number) = obj.get(key).and_then(unsigned) {
        return Ok(number);
    }
    Err(invalid(&format!("字段 {key} 必须是范围内的非负整数")))
}

fn write_outlines(out: &mut String, doc: &Document) -> Result<(), Error> {
    let mut outlines = doc.elements().outlines().peekable();
    if outlines.peek().is_none() {
        return Ok(());
    }
    out.push_str(",\n  \"outlines\": [");
    for (index, (id, points)) in outlines.enumerate() {
        if index != 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"id\":{},\"points\":[", id.0);
        for (index, point) in points.iter().enumerate() {
            if index != 0 {
                out.push(',');
            }
            out.push('[');
            write_f64(out, point.x)?;
            out.push(',');
            write_f64(out, point.y)?;
            out.push(']');
        }
        out.push_str("]}");
    }
    out.push(']');
    Ok(())
}

fn read_outlines(value: Option<&Value>, version: u32, doc: &mut Document) -> Result<(), Error> {
    let Some(value) = value else {
        return Ok(());
    };
    if version < 10 {
        return Err(invalid("自定义轮廓需要版本 10 或更高"));
    }
    for outline in value.as_array().ok_or_else(|| invalid("轮廓列表无效"))? {
        let obj = outline.as_object().ok_or_else(|| invalid("轮廓记录无效"))?;
        let id = ElementId(get_unsigned(obj, "id")?);
        let points = obj
            .get("points")
            .and_then(Value::as_array)
            .filter(|points| (3..=256).contains(&points.len()))
            .ok_or_else(|| invalid("轮廓顶点数无效"))?;
        let points = points
            .iter()
            .map(|value| {
                if let Some(coords) = value.as_array()
                    && let [x, y] = coords.as_slice()
                    && let (Some(x), Some(y)) = (x.as_number(), y.as_number())
                {
                    return Ok(Point::new(x, y));
                }
                Err(invalid("轮廓顶点坐标无效"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let store = doc.elements_mut();
        if store.outline_vertices(id).is_some() {
            return Err(invalid("轮廓编号重复"));
        }
        store
            .restore_outline(id, points)
            .map_err(|_| invalid("轮廓几何或目标无效"))?;
    }
    Ok(())
}
