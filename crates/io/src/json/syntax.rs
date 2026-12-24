//! Bounded legacy JSON syntax; retain exact integer tokens for IDs.
use super::{Error, invalid};

const MAX_DEPTH: usize = 64;
const MAX_VALUES: usize = 4_000_000;
const MAX_NUMBER_BYTES: usize = 1024;

pub(super) fn parse(text: &str) -> Result<Value, Error> {
    if text.len() > crate::MAX_DOCUMENT_BYTES {
        return Err(invalid("文档超过文件大小上限"));
    }
    let mut parser = Parser::new(text);
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.peek().is_some() {
        return Err(invalid("文档结束后还有多余内容"));
    }
    Ok(value)
}

/// The writer emits valid syntax with a fixed nesting depth. Count its values without
/// building a second tree, so it cannot replace a file with one our parser rejects.
pub(super) fn check_generated(text: &str) -> Result<(), Error> {
    if text.len() > crate::MAX_DOCUMENT_BYTES {
        return Err(invalid("文档超过文件大小上限"));
    }
    let mut bytes = text.bytes().peekable();
    let mut remaining = MAX_VALUES;
    while let Some(byte) = bytes.next() {
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' | b']' | b'}' | b',' | b':' => continue,
            b'{' | b'[' => {}
            b'"' => {
                while let Some(next) = bytes.next() {
                    if next == b'"' {
                        break;
                    }
                    if next == b'\\' {
                        bytes.next();
                    }
                }
                while bytes.next_if(u8::is_ascii_whitespace).is_some() {}
                if bytes.next_if_eq(&b':').is_some() {
                    continue;
                }
            }
            _ => {
                while bytes
                    .next_if(|c| !c.is_ascii_whitespace() && !matches!(c, b']' | b'}' | b','))
                    .is_some()
                {}
            }
        }
        remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| invalid("超过 JSON 值数量上限"))?;
    }
    Ok(())
}

fn is_json_number(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let integer = unsigned.split(['.', 'e', 'E']).next().unwrap_or_default();
    !integer.is_empty()
        && (integer.len() == 1 || !integer.starts_with('0'))
        && integer.bytes().all(|b| b.is_ascii_digit())
        && !unsigned.contains(".e")
        && !unsigned.contains(".E")
        && !unsigned.ends_with('.')
}

pub(super) type Object = std::collections::BTreeMap<String, Value>;

/// 只覆盖本格式所需的 JSON 子集：对象、数组、字符串、数字、布尔、null。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<Value>),
    Object(Object),
}

impl Value {
    pub(super) fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }
    pub(super) fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    pub(super) fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub(super) fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => n.parse::<f64>().ok().filter(|n| n.is_finite()),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    values_left: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Parser {
            bytes: text.as_bytes(),
            pos: 0,
            values_left: MAX_VALUES,
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<Value, Error> {
        if depth > MAX_DEPTH {
            return Err(invalid("超过 JSON 嵌套上限"));
        }
        self.values_left = self
            .values_left
            .checked_sub(1)
            .ok_or_else(|| invalid("超过 JSON 值数量上限"))?;
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth),
            Some(b'[') => self.parse_array(depth),
            Some(b'"') => Ok(Value::Str(self.parse_string()?)),
            Some(b't') => self.parse_literal("true", Value::Bool(true)),
            Some(b'f') => self.parse_literal("false", Value::Bool(false)),
            Some(b'n') => self.parse_literal("null", Value::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(invalid(&format!("意外的字符 {}", c as char))),
            None => Err(invalid("意外的结尾")),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Value, Error> {
        self.expect(b'{')?;
        let mut map = Object::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let std::collections::btree_map::Entry::Vacant(entry) = map.entry(key) else {
                return Err(invalid("JSON 对象包含重复字段"));
            };
            entry.insert(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => return Err(invalid("对象缺少 , 或 }")),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Value, Error> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(invalid("数组缺少 , 或 ]")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, Error> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err(invalid("字符串未闭合")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let esc = self.peek().ok_or_else(|| invalid("转义未完成"))?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            // 代理对：高代理后紧跟 \u 低代理才组成一个字符。
                            if (0xD800..0xDC00).contains(&code)
                                && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                            {
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..0xE000).contains(&low) {
                                    return Err(invalid("非法代理对"));
                                }
                                let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                out.push(
                                    char::from_u32(combined)
                                        .ok_or_else(|| invalid("非法代理对"))?,
                                );
                            } else {
                                out.push(char::from_u32(code).ok_or_else(|| invalid("非法转义"))?);
                            }
                        }
                        other => {
                            return Err(invalid(&format!("未知转义 \\{}", other as char)));
                        }
                    }
                }
                Some(_) => {
                    let start = self.pos;
                    while let Some(c) = self.peek() {
                        if c == b'"' || c == b'\\' {
                            break;
                        }
                        if c < 0x20 {
                            return Err(invalid("字符串包含未转义的控制字符"));
                        }
                        self.pos += 1;
                    }
                    // 输入来自已通过 UTF-8 校验的 &str，这段字节一定是合法边界。
                    out.push_str(
                        std::str::from_utf8(&self.bytes[start..self.pos])
                            .map_err(|_| invalid("字符串含非法 UTF-8"))?,
                    );
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u32, Error> {
        if self.pos + 4 > self.bytes.len() {
            return Err(invalid("\\u 转义不完整"));
        }
        let mut value = 0u32;
        for i in 0..4 {
            let c = self.bytes[self.pos + i];
            let digit = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => return Err(invalid("\\u 含非十六进制字符")),
            };
            value = value * 16 + u32::from(digit);
        }
        self.pos += 4;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<Value, Error> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || c == b'+' || c == b'-' {
                self.pos += 1;
                if self.pos - start > MAX_NUMBER_BYTES {
                    return Err(invalid("数值长度超过上限"));
                }
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| invalid("数字含非法字节"))?;
        if !is_json_number(text) || !text.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err(invalid("非法数值"));
        }
        Ok(Value::Number(text.into()))
    }

    fn parse_literal(&mut self, word: &str, value: Value) -> Result<Value, Error> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(invalid(&format!("期望 {word}")))
        }
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(invalid(&format!("期望 {}", byte as char)))
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
}
