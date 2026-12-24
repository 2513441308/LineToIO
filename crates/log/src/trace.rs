use crate::{FieldValue, next_op, session_id, with_op};
use std::{cell::Cell, fmt, num::NonZeroU64};

/// Internal identifier. The wire form admits only the canonical two hex components.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TraceId {
    process: u64,
    number: NonZeroU64,
}

impl TraceId {
    pub fn allocate() -> Self {
        Self {
            process: u64::from_str_radix(session_id(), 16).unwrap_or_default(),
            number: NonZeroU64::new(next_op()).unwrap_or(NonZeroU64::MIN),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let (process, number) = value.split_once('-')?;
        let id = Self {
            process: u64::from_str_radix(process, 16).ok()?,
            number: NonZeroU64::new(u64::from_str_radix(number, 16).ok()?)?,
        };
        (id.to_string() == value).then_some(id)
    }
}

impl fmt::Display for TraceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:012x}-{:016x}", self.process, self.number)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Trace {
    pub workflow: TraceId,
    pub request: TraceId,
    pub span: TraceId,
    pub parent: Option<TraceId>,
}

impl Trace {
    pub fn current() -> Option<Self> {
        CURRENT.get()
    }
    pub fn start(workflow: Option<TraceId>) -> Self {
        let request = TraceId::allocate();
        Self {
            request,
            workflow: workflow.unwrap_or(request),
            span: request,
            parent: None,
        }
    }

    pub fn child(self) -> Self {
        Self {
            span: TraceId::allocate(),
            parent: Some(self.span),
            ..self
        }
    }

    /// Pass Trace explicitly across threads. Previous context is restored on unwind too.
    pub fn enter<T>(self, execute: impl FnOnce() -> T) -> T {
        let _scope = Scope(CURRENT.replace(Some(self)));
        with_op(next_op(), execute)
    }
}

thread_local! {
    static CURRENT: Cell<Option<Trace>> = const { Cell::new(None) };
}

struct Scope(Option<Trace>);

impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

pub(crate) fn capture_fields(fields: &mut Vec<(String, FieldValue)>) {
    if let Some(trace) = CURRENT.get() {
        for (name, value) in [
            ("workflow_id", Some(trace.workflow)),
            ("trace_id", Some(trace.request)),
            ("span_id", Some(trace.span)),
            ("parent_span_id", trace.parent),
        ] {
            if let Some(value) = value {
                fields.push((name.into(), FieldValue::Str(value.to_string())));
            }
        }
    }
}
