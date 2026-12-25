//! 工具优先于旧选择；只有选择工具将属性绑定到现有对象。
use crate::toolbar::Tool;
use lineto_doc::{ElementId, ElementKind, ShapeKind};
use lineto_engine::Session;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PropertyKind {
    Shape,
    Arrow,
    Text,
    Stroke,
    Eraser,
    Fill,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum PropertyContext {
    #[default]
    None,
    NewShape(ShapeKind),
    NewArrow,
    NewText,
    NewStroke,
    NewFill,
    Eraser,
    Object(ElementId, PropertyKind),
}
impl PropertyContext {
    pub fn resolve(tool: Tool, session: &Session) -> Self {
        match tool {
            Tool::Place(kind) => Self::NewShape(kind),
            Tool::Connect => Self::NewArrow,
            Tool::Text => Self::NewText,
            Tool::Pen => Self::NewStroke,
            Tool::Fill => Self::NewFill,
            Tool::SmartPen | Tool::Frame | Tool::Vertices => Self::None,
            Tool::Eraser => Self::Eraser,
            Tool::Select => session
                .selection()
                .ids()
                .first()
                .and_then(|id| session.doc().elements().get(*id))
                .filter(|e| !e.locked)
                .map_or(Self::None, |e| {
                    Self::Object(
                        e.id,
                        match e.kind {
                            ElementKind::Shape { .. } => PropertyKind::Shape,
                            ElementKind::Arrow { .. } => PropertyKind::Arrow,
                            ElementKind::Text { .. } => PropertyKind::Text,
                            ElementKind::Stroke { .. } => PropertyKind::Stroke,
                            ElementKind::Image { .. }
                            | ElementKind::Frame { .. }
                            | ElementKind::Webpage { .. } => {
                                return Self::None;
                            }
                        },
                    )
                }),
        }
    }
    pub fn target(self) -> Option<ElementId> {
        if let Self::Object(id, _) = self {
            Some(id)
        } else {
            None
        }
    }
    pub fn kind(self) -> Option<PropertyKind> {
        match self {
            Self::None => None,
            Self::NewShape(_) => Some(PropertyKind::Shape),
            Self::NewArrow => Some(PropertyKind::Arrow),
            Self::NewText => Some(PropertyKind::Text),
            Self::NewStroke => Some(PropertyKind::Stroke),
            Self::NewFill => Some(PropertyKind::Fill),
            Self::Eraser => Some(PropertyKind::Eraser),
            Self::Object(_, kind) => Some(kind),
        }
    }
    pub fn title(self) -> String {
        match self {
            Self::None => "未选择对象".into(),
            Self::NewShape(kind) => format!("新建{}", crate::toolbar::shape_label(kind)),
            Self::NewArrow => "新建箭头".into(),
            Self::NewText => "新建文字".into(),
            Self::NewStroke => "画笔".into(),
            Self::NewFill => "区域填色".into(),
            Self::Eraser => "橡皮擦".into(),
            Self::Object(id, kind) => format!(
                "{} #{}",
                match kind {
                    PropertyKind::Shape => "图形",
                    PropertyKind::Arrow => "箭头",
                    PropertyKind::Text => "文字",
                    PropertyKind::Stroke => "笔迹",
                    PropertyKind::Eraser => "橡皮擦",
                    PropertyKind::Fill => "填色",
                },
                id.0
            ),
        }
    }
}
