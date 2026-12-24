//! 渲染层。
//!
//! 把 `lineto-doc` 的元素转换成抽象的显示列表（`Display`），由具体后端消费。
//! 本 crate 不依赖 egui，也不依赖任何 GPU API；egui 后端在 `lineto-ui` 里把
//! 显示列表画到 `egui::Painter` 上，将来加 SVG 后端或离屏渲染也不需要改这里。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

#[cfg(feature = "export")]
pub mod export;

mod display;
mod geometry;
pub use geometry::{ShapeGeometry, arrow_dash, arrow_head, arrow_stroke_width, shape_geometry};

pub use display::{ArrowDisplay, DashPattern, Display, DisplayItem, FillRule, ShapeDisplay, build};

mod stroke;
mod svg;
pub use display::{Scene, SceneGeometry};
pub use stroke::{BrushTrace, stroke_samples};

mod text;
pub use text::{ResolvedTextSpan, resolve_text_spans};

#[cfg(feature = "independent-text")]
pub mod text_layout;
