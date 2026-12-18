//! 端点拖动只保留草稿，释放时由会话验证并一次提交。
use lineto_doc::{ArrowEndpoint, ElementId};
#[derive(Debug)]
pub(super) struct EndpointDraft {
    pub id: ElementId,
    pub original: (ArrowEndpoint, ArrowEndpoint),
    pub endpoints: (ArrowEndpoint, ArrowEndpoint),
    pub editing_start: bool,
    pub valid: bool,
}
impl EndpointDraft {
    pub fn update(&mut self, endpoint: Option<ArrowEndpoint>) {
        self.valid = endpoint.is_some();
        if let Some(endpoint) = endpoint {
            if self.editing_start {
                self.endpoints.0 = endpoint;
            } else {
                self.endpoints.1 = endpoint;
            }
        }
    }
}
