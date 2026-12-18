//! 命令定义。

use lineto_doc::{ElementId, ShapeKind, Style};
use lineto_geom::Rect;

/// 一条可执行、可记录的命令。
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// 在指定包围盒内新建形状。
    AddShape {
        kind: ShapeKind,
        bounds: Rect,
        style: Style,
    },
    /// 新建独立文字，非空确认后才写入。
    AddText {
        bounds: Rect,
        text: String,
        style: Style,
    },
    /// 提交形状尺寸（拖动预览不写入文档）。
    Resize { id: ElementId, bounds: Rect },
    /// 修改指定元素的完整样式。
    SetStyle { id: ElementId, style: Style },
    /// 修改形状文字。
    SetText { id: ElementId, text: String },
    /// 连接两个形状。
    Connect {
        from: ElementId,
        to: ElementId,
        style: Style,
    },
    /// 删除元素（连带引用它的箭头）。
    Delete { ids: Vec<ElementId> },
    /// 把元素整体平移。
    Translate {
        ids: Vec<ElementId>,
        dx: f64,
        dy: f64,
    },
}
