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

pub use document::Document;
pub use element::{
    ArrowEndpoint, ArrowHead, BrushFill, BrushKind, BrushStyle, Element, ElementKind, FontFamily,
    FontWeight, MAX_STROKE_POINTS, ShapeKind, ShapeSpec, StrokeStyle, Style, TextAlign, TextRun,
    TextStyle, VerticalAlign, valid_stroke_points,
};
pub use id::{ElementId, IdGen};
pub use raster::{MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS, RasterImage, valid_image_bounds};
pub use store::ElementStore;

mod outline;
pub use outline::{
    OutlineProximity, PolygonOutline, ShapeOutline, boundary_point, outline_proximity,
};
