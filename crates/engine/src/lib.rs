//! 编辑引擎。
//!
//! 参照 CADCraft：每个用户可见动作都是一条命令，带稳定 id。命令既可以带参数
//! 程序化执行（供测试、脚本、将来的 MCP），也可以由交互流程分步驱动。
//! 所有对文档的修改都经 [`Session`]，撤销在这里集中处理。
//!
//! 本 crate 不认识 egui；`lineto-ui` 只负责把输入翻译成命令。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

mod arrow_edit;
mod changes;
mod command;
mod connect;
mod gesture;
mod history;
mod hit;
mod ink;
mod marquee;
pub mod mermaid;
mod placement;
mod query_index;
mod resize;
mod session;
mod shape_drag;
mod smart_pen;
mod snap;

pub use arrow_edit::{ArrowEditGesture, ArrowEditTarget, ArrowEndpointMode, arrow_endpoint_at};
pub use changes::{ChangeSet, SessionId};
pub use command::Command;
pub use connect::{ConnectionGesture, ConnectionPreview, shared_arrow_start};
pub use history::History;
pub use hit::{
    HitTolerance, MarqueeMode, ShapeHitMode, elements_in_marquee, elements_in_marquee_with_mode,
    hit_test, hit_test_with_shape_mode, strokes_in_sweep,
};
pub use ink::{EraserGesture, PenGesture};
pub use marquee::MarqueeGesture;
pub use placement::{PlacementGesture, PlacementKind};
pub use query_index::QueryIndex;
pub use resize::ResizeGesture;
pub use session::{CommandOutcome, DocumentFragment, SaveSnapshot, SaveStamp, Selection, Session};
pub use shape_drag::ShapeDragGesture;
pub use smart_pen::{SmartPenCandidate, SmartPenGesture, SmartPenStyles};
pub use snap::snap_shape_at;
