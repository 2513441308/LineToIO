//! 全链路日志的公共上下文、字段提取、格式化和内存收集。
//!
//! 本 crate 只依赖 `tracing`，不认识 egui、文件路径或界面。记录事件的
//! crate 直接声明 `tracing`；桌面程序负责接收、筛选并写盘。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::cell::Cell;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber};

mod trace;
pub use trace::{Trace, TraceId};
pub mod writer;

/// 日志格式版本，写入每条记录的 `v` 字段。
pub const FORMAT_VERSION: u32 = 1;
/// 单个字符串字段的最大长度，超出或含非法字符时脱敏。
const MAX_FIELD_LEN: usize = 64;

/// 文本与 JSON 共用的字段允许清单。未列入的字段在提取阶段直接丢弃。
const ALLOWED_FIELDS: &[&str] = &[
    "event",
    "tag",
    "op",
    "parent_op",
    "task",
    "doc",
    "doc_before",
    "frame",
    "command",
    "result",
    "reason",
    "stage",
    "tool",
    "kind",
    "category",
    "source",
    "problem",
    "subject",
    "other",
    "subject",
    "count",
    "duration_us",
    "format",
    "focused",
    "ctrl",
    "blocked",
    "text_blocked",
    "preview",
    "bold",
    "has_selection",
    "connecting",
    "body_drag",
    "endpoint_drag",
    "shape_count",
    "arrow_count",
    "backend",
    "bytes",
    "item",
    "attempt",
    "queue_us",
    "commit_count",
    "publish_count",
    "artifact_id",
    "receipt_id",
];

// ---------------------------------------------------------------- 编号

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);

/// 分配一个操作编号；同一进程内操作与后台任务共用同一序列，互不重复。
pub fn next_op() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// 分配一个后台任务编号。
pub fn next_task() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// 分配事件序号，用于排序和排查缺行。
pub fn next_seq() -> u64 {
    NEXT_SEQ.fetch_add(1, Ordering::Relaxed)
}

/// 本次启动的会话编号，只由时间与进程号混合得到，不含用户名、机器名或路径。
pub fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let pid = u64::from(std::process::id());
        let low = nanos as u64;
        let high = (nanos >> 64) as u64;
        let mix = low ^ high.rotate_left(23) ^ pid.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        format!("{:012x}", mix & 0xFFFF_FFFF_FFFF)
    })
}

// ---------------------------------------------------------------- 操作上下文

thread_local! {
    static CURRENT_OP: Cell<Option<u64>> = const { Cell::new(None) };
    static PARENT_OP: Cell<Option<u64>> = const { Cell::new(None) };
}

/// 当前线程正在执行的操作编号。
pub fn current_op() -> Option<u64> {
    CURRENT_OP.get()
}

/// 当前操作直接因果的上游操作编号（例如打开新图前先保存旧图）。
pub fn parent_op() -> Option<u64> {
    PARENT_OP.get()
}

struct OpGuard {
    previous: Option<u64>,
}

impl Drop for OpGuard {
    fn drop(&mut self) {
        CURRENT_OP.set(self.previous);
    }
}

/// 在给定操作编号下执行闭包，期间事件自动带上该编号；退出时恢复上一层。
pub fn with_op<T>(op: u64, f: impl FnOnce() -> T) -> T {
    let guard = OpGuard {
        previous: CURRENT_OP.replace(Some(op)),
    };
    let result = f();
    drop(guard);
    result
}

struct ParentGuard {
    previous: Option<u64>,
}

impl Drop for ParentGuard {
    fn drop(&mut self) {
        PARENT_OP.set(self.previous);
    }
}

/// 在给定上游操作下执行闭包；期间新分配的编号会在事件中带上 `parent_op`。
pub fn with_parent<T>(parent: u64, f: impl FnOnce() -> T) -> T {
    let guard = ParentGuard {
        previous: PARENT_OP.replace(Some(parent)),
    };
    let result = f();
    drop(guard);
    result
}

/// 分配一个新操作编号并在其上下文中执行闭包。
pub fn with_new_op<T>(f: impl FnOnce(u64) -> T) -> T {
    let op = next_op();
    with_op(op, || f(op))
}

// ---------------------------------------------------------------- 文档版本

/// 文档版本：代数与修订号必须一起看，新建或打开换代，撤销回到旧修订号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocVersion {
    pub generation: u64,
    pub revision: u64,
}

impl DocVersion {
    pub const fn new(generation: u64, revision: u64) -> Self {
        Self {
            generation,
            revision,
        }
    }

    /// 打包成单个 u64 作为 tracing 字段值，避免输出任意 Debug 对象。
    /// 事件中 `doc` / `doc_before` 字段统一使用这个打包值。
    pub fn packed(self) -> u64 {
        (self.generation << 32) | (self.revision & 0xFFFF_FFFF)
    }

    pub fn from_packed(value: u64) -> Self {
        Self {
            generation: value >> 32,
            revision: value & 0xFFFF_FFFF,
        }
    }
}

impl std::fmt::Display for DocVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.generation, self.revision)
    }
}

// ---------------------------------------------------------------- 字段提取

/// 允许记录的单值类型；不记录任意 Debug 对象或原始错误串。
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    U64(u64),
    I64(i64),
    Bool(bool),
    Str(String),
}

/// 一条已按允许清单提取的事件。
#[derive(Clone, Debug)]
pub struct CapturedEvent {
    pub seq: u64,
    pub level: Level,
    pub target: String,
    pub fields: Vec<(String, FieldValue)>,
}

impl CapturedEvent {
    /// 事件名（`event` 字段）。
    pub fn name(&self) -> Option<&str> {
        self.str_field("event")
    }

    pub fn field(&self, name: &str) -> Option<&FieldValue> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    pub fn str_field(&self, name: &str) -> Option<&str> {
        match self.field(name) {
            Some(FieldValue::Str(value)) => Some(value),
            _ => None,
        }
    }

    pub fn u64_field(&self, name: &str) -> Option<u64> {
        match self.field(name) {
            Some(FieldValue::U64(value)) => Some(*value),
            _ => None,
        }
    }

    pub fn bool_field(&self, name: &str) -> Option<bool> {
        match self.field(name) {
            Some(FieldValue::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    pub fn doc_field(&self, name: &str) -> Option<DocVersion> {
        self.u64_field(name).map(DocVersion::from_packed)
    }
}

struct FieldVisitor {
    fields: Vec<(String, FieldValue)>,
}

impl FieldVisitor {
    fn push(&mut self, field: &Field, value: FieldValue) {
        self.fields.push((field.name().to_owned(), value));
    }
}

impl Visit for FieldVisitor {
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.push(field, FieldValue::U64(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.push(field, FieldValue::I64(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.push(field, FieldValue::Bool(value));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.push(field, FieldValue::Str(value.to_owned()));
    }

    // 其余类型（Debug 对象、错误、浮点、字节等）一律不落盘，避免带入原始值。
    fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
    fn record_error(&mut self, _field: &Field, _value: &(dyn std::error::Error + 'static)) {}
    fn record_f64(&mut self, _field: &Field, _value: f64) {}
    fn record_bytes(&mut self, _field: &Field, _value: &[u8]) {}
}

/// 字段名与字符串值都只允许安全字符，越界值统一替换为 `[redacted]`。
///
/// 枚举、编号、固定原因码和布局诊断摘要由程序自己构造，允许非 ASCII 文本；
/// 但含路径分隔符、协议分隔符、控制字符或超长的一律视为可能夹带敏感信息。
fn safe_token(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_FIELD_LEN * 3
        && value.len() <= MAX_FIELD_LEN * 4
        && !value.contains('\\')
        && !value.contains('/')
        && !value.contains("://")
        && !value.chars().any(char::is_control)
}

/// 从 tracing 事件提取允许字段并分配事件序号。
pub fn capture_event(event: &Event<'_>) -> CapturedEvent {
    let metadata = event.metadata();
    let mut visitor = FieldVisitor { fields: Vec::new() };
    event.record(&mut visitor);
    let mut fields: Vec<(String, FieldValue)> = visitor
        .fields
        .into_iter()
        .filter(|(key, _)| ALLOWED_FIELDS.contains(&key.as_str()))
        .map(|(key, value)| {
            let value = match value {
                FieldValue::Str(text) if safe_token(&text) => FieldValue::Str(text),
                FieldValue::Str(_) => FieldValue::Str("[redacted]".to_owned()),
                other => other,
            };
            (key, value)
        })
        .collect();
    // 当前线程的操作编号与上游操作编号自动补入，调用方无需逐条传递。
    if !fields.iter().any(|(key, _)| key == "op")
        && let Some(op) = current_op()
    {
        fields.push(("op".to_owned(), FieldValue::U64(op)));
    }
    if !fields.iter().any(|(key, _)| key == "parent_op")
        && let Some(parent) = parent_op()
    {
        fields.push(("parent_op".to_owned(), FieldValue::U64(parent)));
    }
    trace::capture_fields(&mut fields);
    CapturedEvent {
        seq: next_seq(),
        level: *metadata.level(),
        target: metadata.target().to_owned(),
        fields,
    }
}

// ---------------------------------------------------------------- 时间

/// 当前 UTC 时间，格式 `YYYY-MM-DDTHH:MM:SS.mmmZ`。
pub fn utc_timestamp() -> String {
    format_timestamp(SystemTime::now())
}

/// 把系统时间格式化为 UTC ISO-8601（毫秒精度）。
pub fn format_timestamp(time: SystemTime) -> String {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = duration.as_secs();
    let millis = duration.subsec_millis();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

// ---------------------------------------------------------------- 格式化

fn format_value(value: &FieldValue) -> String {
    match value {
        FieldValue::U64(number) => number.to_string(),
        FieldValue::I64(number) => number.to_string(),
        FieldValue::Bool(flag) => flag.to_string(),
        FieldValue::Str(text) => text.clone(),
    }
}

/// 可读文本格式。字段顺序保持调用时的顺序，`doc_before` 与 `doc` 合并显示为迁移箭头。
pub fn format_text(event: &CapturedEvent, timestamp: &str) -> String {
    let version = event_version(event);
    let mut out = String::with_capacity(160);
    let name = event.name().unwrap_or("unknown");
    let _ = write!(
        out,
        "{timestamp} {} {} {name} v={version} seq={} session={}",
        event.level,
        event.target,
        event.seq,
        session_id()
    );
    if let Some(tag) = event.str_field("tag") {
        let _ = write!(out, " [{tag}]");
    }
    // 操作号与上游操作号固定紧跟公共字段，便于按操作阅读；其余字段保持记录顺序。
    if let Some(FieldValue::U64(op)) = event.field("op") {
        let _ = write!(out, " op={op}");
    }
    if let Some(FieldValue::U64(parent)) = event.field("parent_op") {
        let _ = write!(out, " parent_op={parent}");
    }
    let doc_before = event.doc_field("doc_before");
    for (key, value) in &event.fields {
        match key.as_str() {
            "event" | "tag" | "doc_before" | "op" | "parent_op" => continue,
            "doc" => {
                if let Some(before) = doc_before {
                    let after = match value {
                        FieldValue::U64(packed) => DocVersion::from_packed(*packed),
                        other => {
                            let _ = write!(out, " doc={}", format_value(other));
                            continue;
                        }
                    };
                    let _ = write!(out, " doc={before}→{after}");
                } else {
                    let text = match value {
                        FieldValue::U64(packed) => DocVersion::from_packed(*packed).to_string(),
                        other => format_value(other),
                    };
                    let _ = write!(out, " doc={text}");
                }
            }
            _ => {
                let _ = write!(out, " {key}={}", format_value(value));
            }
        }
    }
    out
}

fn write_json_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

/// 每行一个 JSON 对象，字段与文本格式共用同一份允许清单。
pub fn format_json(event: &CapturedEvent, timestamp: &str) -> String {
    let version = event_version(event);
    let mut out = String::with_capacity(200);
    let _ = write!(
        out,
        "{{\"v\":{version},\"ts\":\"{timestamp}\",\"seq\":{},\"session\":\"{}\",\"level\":\"{}\",\"target\":",
        event.seq,
        session_id(),
        event.level
    );
    write_json_string(&mut out, &event.target);
    out.push_str(",\"event\":");
    write_json_string(&mut out, event.name().unwrap_or("unknown"));
    let doc_before = event.doc_field("doc_before");
    for (key, value) in &event.fields {
        if key == "event" {
            continue;
        }
        out.push(',');
        write_json_string(&mut out, key);
        out.push(':');
        match value {
            FieldValue::U64(number) if key == "doc" || key == "doc_before" => {
                write_json_string(&mut out, &DocVersion::from_packed(*number).to_string());
            }
            FieldValue::U64(number) => {
                let _ = write!(out, "{number}");
            }
            FieldValue::I64(number) => {
                let _ = write!(out, "{number}");
            }
            FieldValue::Bool(flag) => {
                let _ = write!(out, "{flag}");
            }
            FieldValue::Str(text) => write_json_string(&mut out, text),
        }
    }
    let _ = doc_before;
    out.push('}');
    out
}

fn event_version(event: &CapturedEvent) -> u32 {
    if event.field("trace_id").is_some() {
        2
    } else {
        FORMAT_VERSION
    }
}

// ---------------------------------------------------------------- 内存收集

thread_local! {
    /// 当前线程正在使用的内存收集槽；只有 capture 闭包执行期间有值。
    static CAPTURE_SINK: std::cell::RefCell<Option<Arc<Mutex<Vec<CapturedEvent>>>>> =
        const { std::cell::RefCell::new(None) };
}

static CAPTURE_INSTALLED: OnceLock<()> = OnceLock::new();

/// 进程级内存收集器：始终“感兴趣”，事件按线程投递到 capture 的收集槽，
/// 非 capture 线程的事件直接丢弃。进程级安装避免调用点兴趣缓存随测试线程变化。
struct CaptureSubscriber;

impl Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let has_sink = CAPTURE_SINK.with(|sink| sink.borrow().is_some());
        if !has_sink {
            return;
        }
        let captured = capture_event(event);
        CAPTURE_SINK.with(|sink| {
            if let Some(events) = sink.borrow().as_ref()
                && let Ok(mut guard) = events.lock()
            {
                guard.push(captured);
            }
        });
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

struct CaptureGuard {
    previous: Option<Arc<Mutex<Vec<CapturedEvent>>>>,
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        CAPTURE_SINK.with(|sink| {
            *sink.borrow_mut() = self.previous.take();
        });
    }
}

/// 在当前线程收集内存事件执行闭包，返回结果与捕获到的事件。供测试断言字段和关联关系。
///
/// 首次调用时安装进程级内存收集器；若进程已安装其他全局收集器（正式运行时），
/// 本函数不会收集到事件。同一进程内的 capture 串行执行，闭包内其他线程产生的事件不收集。
pub fn capture<T>(f: impl FnOnce() -> T) -> (T, Vec<CapturedEvent>) {
    static CAPTURE_LOCK: Mutex<()> = Mutex::new(());
    let _serial = CAPTURE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = CAPTURE_INSTALLED.get_or_init(|| {
        let _ = tracing::subscriber::set_global_default(CaptureSubscriber);
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let previous = CAPTURE_SINK.with(|sink| sink.replace(Some(Arc::clone(&events))));
    let _guard = CaptureGuard { previous };
    let result = f();
    drop(_guard);
    let captured = events
        .lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default();
    (result, captured)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_utc_with_milliseconds() {
        let time = UNIX_EPOCH + std::time::Duration::from_millis(1_700_000_000_123);
        assert_eq!(format_timestamp(time), "2023-11-14T22:13:20.123Z");
        let epoch = format_timestamp(UNIX_EPOCH);
        assert_eq!(epoch, "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn capture_keeps_allowed_fields_and_drops_debug_values() {
        let (_, events) = capture(|| {
            let doc = DocVersion::new(2, 8);
            tracing::event!(
                target: "ui",
                Level::INFO,
                event = "arrow.drag.finished",
                tag = "arrow-trace",
                op = 41_u64,
                doc = doc.packed(),
                preview = false,
                note = format!("secret {}", 1),
                debug_only = ?vec![1, 2, 3]
            );
        });
        let event = events.last().expect("事件");
        assert_eq!(event.name(), Some("arrow.drag.finished"));
        assert_eq!(event.u64_field("op"), Some(41));
        assert_eq!(event.doc_field("doc"), Some(DocVersion::new(2, 8)));
        assert_eq!(event.bool_field("preview"), Some(false));
        assert!(event.field("note").is_none());
        assert!(event.field("debug_only").is_none());
        let text = format_text(event, "2026-12-22T00:00:00.000Z");
        assert!(
            text.contains("INFO ui arrow.drag.finished v=1 seq="),
            "{text}"
        );
        assert!(text.contains("[arrow-trace]"), "{text}");
        assert!(text.contains("op=41 doc=2/8 preview=false"), "{text}");
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn unsafe_string_values_are_redacted_in_both_formats() {
        let (_, events) = capture(|| {
            tracing::event!(
                target: "io",
                Level::WARN,
                event = "document.open_finished",
                result = "failed",
                reason = "C:\\Users\\alice\\secret.lto"
            );
        });
        let event = events.last().expect("事件");
        let text = format_text(event, "2026-12-22T00:00:00.000Z");
        let json = format_json(event, "2026-12-22T00:00:00.000Z");
        assert!(
            !text.contains("alice") && !json.contains("alice"),
            "{text} / {json}"
        );
        assert!(text.contains("reason=[redacted]"), "{text}");
        assert!(json.contains("\"reason\":\"[redacted]\""), "{json}");
        assert!(json.starts_with('{') && json.ends_with('}') && !json.contains('\n'));
    }

    #[test]
    fn doc_before_and_after_share_one_arrow_in_text_and_split_in_json() {
        let (_, events) = capture(|| {
            tracing::event!(
                target: "engine",
                Level::INFO,
                event = "command.finished",
                op = 41_u64,
                command = "set_arrow_endpoints",
                result = "applied",
                doc_before = DocVersion::new(2, 7).packed(),
                doc = DocVersion::new(2, 8).packed()
            );
        });
        let event = events.last().expect("事件");
        let text = format_text(event, "2026-12-22T00:00:00.000Z");
        assert!(
            text.contains("op=41 command=set_arrow_endpoints result=applied doc=2/7→2/8"),
            "{text}"
        );
        let json = format_json(event, "2026-12-22T00:00:00.000Z");
        assert!(json.contains("\"doc_before\":\"2/7\""), "{json}");
        assert!(json.contains("\"doc\":\"2/8\""), "{json}");
    }

    #[test]
    fn op_context_is_restored_and_parent_is_visible() {
        let (_, events) = capture(|| {
            assert_eq!(current_op(), None);
            with_op(7, || {
                assert_eq!(current_op(), Some(7));
                with_parent(99, || {
                    assert_eq!(parent_op(), Some(99));
                    tracing::event!(target: "ui", Level::INFO, event = "test.inner", op = current_op(), parent_op = parent_op());
                });
                assert_eq!(parent_op(), None);
            });
            assert_eq!(current_op(), None);
        });
        let event = events.last().expect("事件");
        assert_eq!(event.u64_field("op"), Some(7));
        assert_eq!(event.u64_field("parent_op"), Some(99));
    }

    #[test]
    fn session_id_is_stable_hex_without_identity() {
        let id = session_id();
        assert_eq!(id.len(), 12);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(id, session_id());
    }
}
