//! 箭头拖动只保留草稿，释放时由会话验证并一次提交。
use lineto_doc::{ArrowEndpoint, ElementId, ElementKind, ElementStore};
use lineto_geom::Point;

#[derive(Debug)]
pub(super) struct BodyDraft {
    pub id: ElementId,
    /// 本手势的操作编号，随草稿跨帧保留。
    pub op: u64,
    original: (ArrowEndpoint, ArrowEndpoint),
    visible: (Point, Point),
    press: Point,
    pub endpoints: Option<(ArrowEndpoint, ArrowEndpoint)>,
}

impl BodyDraft {
    pub fn new(elements: &ElementStore, id: ElementId, press: Point) -> Option<Self> {
        let ElementKind::Arrow { start, end, .. } = elements.get(id)?.kind else {
            return None;
        };
        let route = elements.arrow_route_for(id, start, end)?;
        Some(Self {
            id,
            op: 0,
            original: (start, end),
            visible: (*route.first()?, *route.last()?),
            press,
            endpoints: None,
        })
    }

    pub fn update(&mut self, elements: &ElementStore, pointer: Point) {
        let dx = pointer.x - self.press.x;
        let dy = pointer.y - self.press.y;
        let offset = |p: Point| Point::new(p.x + dx, p.y + dy);
        let moved = (offset(self.visible.0), offset(self.visible.1));
        let (start, end) = (ArrowEndpoint::Free(moved.0), ArrowEndpoint::Free(moved.1));
        self.endpoints = (moved != self.visible
            && self.is_current(elements)
            && elements.arrow_route_for(self.id, start, end).is_some())
        .then_some((start, end));
    }

    fn is_current(&self, elements: &ElementStore) -> bool {
        matches!(elements.get(self.id).map(|e| &e.kind),
            Some(ElementKind::Arrow { start, end, .. }) if (*start, *end) == self.original)
    }
}

#[derive(Debug)]
pub(super) struct EndpointDraft {
    pub id: ElementId,
    /// 本手势的操作编号，随草稿跨帧保留。
    pub op: u64,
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
