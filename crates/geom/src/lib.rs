//! 几何基础。
//!
//! 纯 f64 数学：点、向量、线段、矩形、圆、交点。不依赖渲染，不依赖 UI。
//! 坐标统一使用画布坐标系（y 向下），与 `lineto-doc` 的元素坐标一致。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

mod enclosure;
mod path;
mod point;
mod polygon;
mod recognition;
mod rect;
mod segment;
mod transform;

pub use enclosure::{MAX_ENCLOSURE_SEGMENTS, enclosing_face};
pub use path::{Path, PathCommand, PathError};
pub use point::{Point, Vec2};
pub use polygon::{polygon_contains, polygon_edges, valid_polygon};
pub use recognition::{MAX_STROKE_POINTS, OutlineFit, OutlineKind, recognize_outline};
pub use rect::Rect;
pub use segment::{Segment, SegmentIntersection};
pub use transform::Transform;
