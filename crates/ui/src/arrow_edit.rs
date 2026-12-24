//! Associates a desktop interaction log with a core arrow edit draft.
use lineto_engine::{ArrowEditGesture, ArrowEditTarget};

#[derive(Debug)]
pub(super) struct ArrowEdit {
    pub draft: ArrowEditGesture,
    pub op: u64,
}

impl ArrowEdit {
    pub fn label(&self) -> &'static str {
        match self.draft.target() {
            ArrowEditTarget::Body => "body_drag",
            ArrowEditTarget::Start | ArrowEditTarget::End => "endpoint_drag",
        }
    }
}
