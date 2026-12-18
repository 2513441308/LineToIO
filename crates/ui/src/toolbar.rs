//! 顶部工具栏与左侧形状面板。

use lineto_doc::ShapeKind;

/// 当前的工具模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    /// 选择与移动。
    #[default]
    Select,
    /// 放置形状，携带形状种类。
    Place(ShapeKind),
    /// 独立文字与形状文字编辑。
    Text,
    /// 拉连线。
    Connect,
}

/// 工具栏状态。
#[derive(Debug, Default)]
pub struct Toolbar {
    pub active: Tool,
}

impl Toolbar {
    pub fn new() -> Self {
        Toolbar {
            active: Tool::Select,
        }
    }

    pub fn is_select(&self) -> bool {
        matches!(self.active, Tool::Select)
    }
}
