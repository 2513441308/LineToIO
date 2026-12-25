use std::fmt::Write;

use super::{Error, Object, Value, invalid};
use lineto_doc::{Document, ElementId};

pub(super) fn write(out: &mut String, doc: &Document) {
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

pub(super) fn read(value: Option<&Value>, version: u32, doc: &mut Document) -> Result<(), Error> {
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
