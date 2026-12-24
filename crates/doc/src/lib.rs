//! 图文档数据库。
//!
//! [`Document`] 保存形状、箭头和元信息。实体集合使用 copy-on-write 存储，
//! 克隆整个文档很便宜，所以撤销直接保存文档快照，不需要逐操作逆变换。
//!
//! 本 crate 不认识 egui，也不认识任何渲染库；渲染由 `lineto-render` 读取本类型完成。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

mod arrow;
mod arrow_route;
mod document;
mod element;
mod id;
mod raster;
mod store;
mod stroke;
mod structure;

pub use document::{Document, DocumentGrid, DocumentSettings, DocumentSettingsError};
pub use element::{
    ArrowEndpoint, ArrowHead, BrushFill, BrushKind, BrushStyle, Element, ElementKind, FontFamily,
    FontWeight, MAX_STROKE_POINTS, ShapeKind, ShapeSpec, StrokeStyle, Style, TextAlign, TextRun,
    TextStyle, VerticalAlign, valid_stroke_points,
};
pub use id::{ElementId, IdGen};
pub use raster::{MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS, RasterImage, valid_image_bounds};

/// Accept canonical, credential-free HTTPS addresses for webpage cards.
pub fn webpage_url(input: &str) -> Option<url::Url> {
    let input = input.trim();
    if input.len() > 2048
        || input
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let (scheme, _) = input.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let url = url::Url::parse(input).ok()?;
    (url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().len() <= 2048)
        .then_some(url)
}
pub use store::ElementStore;
pub use stroke::{stroke_closed, stroke_samples};
pub use structure::{DocumentLayer, LayerId, ParentRelation};

mod outline;
pub use outline::{
    OutlineProximity, PolygonOutline, ShapeOutline, boundary_point, outline_proximity,
};
