//! egui 前端。
//!
//! 本 crate 是唯一认识 egui 的 crate。其余 crate 只暴露数据和命令；
//! 换掉前端（例如将来做 Web 端）时，只需要替换这里。
//!
//! 目前为骨架：egui 依赖在接入界面时加入。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

mod canvas;
mod toolbar;

pub use canvas::CanvasView;
pub use toolbar::Toolbar;
