//! 顶部工具栏与左侧形状面板。

use lineto_doc::ShapeKind;
use lineto_io::settings::ToolKeys;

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
    Pen,
    Eraser,
}

impl Tool {
    pub(crate) fn shortcut(self, keys: &ToolKeys) -> Option<egui::Key> {
        let key = match self {
            Self::Select => keys.select,
            Self::Place(ShapeKind::Rect | ShapeKind::RoundedRect | ShapeKind::Terminator) => {
                keys.rectangle
            }
            Self::Place(ShapeKind::Circle | ShapeKind::Ellipse) => keys.circle,
            Self::Place(ShapeKind::Diamond) => keys.polygon,
            Self::Connect => keys.arrow,
            Self::Text => keys.text,
            Self::Pen => keys.ink_keys()[0],
            Self::Eraser => keys.ink_keys()[1],
        };
        egui::Key::from_name(key.encode_utf8(&mut [0; 4]))
    }

    pub(crate) fn shortcut_text(self, keys: &ToolKeys) -> Option<&'static str> {
        self.shortcut(keys).map(egui::Key::name)
    }

    /// 工具的稳定标识，用于日志的 `tool` 字段。
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "select",
            Tool::Place(ShapeKind::Rect) => "place_rect",
            Tool::Place(ShapeKind::RoundedRect) => "place_rounded_rect",
            Tool::Place(ShapeKind::Terminator) => "place_terminator",
            Tool::Place(ShapeKind::Diamond) => "place_diamond",
            Tool::Place(ShapeKind::Circle) => "place_circle",
            Tool::Place(ShapeKind::Ellipse) => "place_ellipse",
            Tool::Text => "text",
            Tool::Connect => "connect",
            Tool::Pen => "pen",
            Tool::Eraser => "eraser",
        }
    }
}

/// 形状的中文名，工具栏、菜单和属性面板共用同一份映射。
pub(crate) fn shape_label(kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Rect => "矩形",
        ShapeKind::RoundedRect => "圆角矩形",
        ShapeKind::Terminator => "起止框",
        ShapeKind::Diamond => "菱形",
        ShapeKind::Circle => "圆形",
        ShapeKind::Ellipse => "椭圆",
    }
}

/// 形状工具的分组：一个槽位代表一类，右键展开选具体变体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeGroup {
    /// 矩形类：直角、圆角、起止框。
    Rect,
    /// 圆形类。
    Circle,
    /// 多边形类。
    Polygon,
}

impl ShapeGroup {
    /// 工具栏从左到右的顺序。
    pub const ALL: [ShapeGroup; 3] = [Self::Rect, Self::Circle, Self::Polygon];

    pub fn members(self) -> &'static [ShapeKind] {
        match self {
            Self::Rect => &[
                ShapeKind::Rect,
                ShapeKind::RoundedRect,
                ShapeKind::Terminator,
            ],
            Self::Circle => &[ShapeKind::Circle, ShapeKind::Ellipse],
            Self::Polygon => &[ShapeKind::Diamond],
        }
    }

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Rect => 0,
            Self::Circle => 1,
            Self::Polygon => 2,
        }
    }
}

/// 工具栏状态。
#[derive(Debug, Default)]
pub struct Toolbar {
    pub active: Tool,
    /// 箭头工具最近一次在右键菜单中选择的头型。
    pub arrow_head: lineto_doc::ArrowHead,
    /// 箭头工具最近一次在右键菜单中选择的线型。
    pub arrow_stroke: lineto_doc::StrokeStyle,
}

impl Toolbar {
    pub fn new() -> Self {
        Toolbar {
            active: Tool::Select,
            arrow_head: lineto_doc::ArrowHead::End,
            arrow_stroke: lineto_doc::StrokeStyle::Solid,
        }
    }

    pub fn is_select(&self) -> bool {
        matches!(self.active, Tool::Select)
    }
}

/// 各形状组当前记住的变体；只服务工具栏展示，不进文档。
#[derive(Debug)]
pub(crate) struct ShapeVariants([ShapeKind; 3]);

impl Default for ShapeVariants {
    fn default() -> Self {
        Self([ShapeKind::Rect, ShapeKind::Ellipse, ShapeKind::Diamond])
    }
}

impl ShapeVariants {
    pub(crate) fn tools(&self) -> [Tool; 8] {
        let [rect, circle, polygon] = ShapeGroup::ALL.map(|group| Tool::Place(self.get(group)));
        [
            Tool::Select,
            rect,
            circle,
            polygon,
            Tool::Connect,
            Tool::Text,
            Tool::Pen,
            Tool::Eraser,
        ]
    }

    pub fn get(&self, group: ShapeGroup) -> ShapeKind {
        self.0[group.index()]
    }

    pub fn set(&mut self, group: ShapeGroup, kind: ShapeKind) {
        self.0[group.index()] = kind;
    }
}

/// 每类工具独立的新建默认样式，不把箭头参数扩散到文字或已有对象。
#[derive(Debug, Default)]
pub(crate) struct ToolStyles {
    shapes: [lineto_doc::Style; 6],
    arrow: lineto_doc::Style,
    text: lineto_doc::Style,
    pen: lineto_doc::Style,
}
impl ToolStyles {
    pub fn from_preferences(prefs: &lineto_io::settings::Preferences) -> Self {
        Self {
            shapes: std::array::from_fn(|_| prefs.shape_style()),
            arrow: prefs.arrow_style(),
            text: prefs.text_style(),
            pen: lineto_doc::Style::default(),
        }
    }

    pub fn apply_preferences(
        &mut self,
        previous: &lineto_io::settings::Preferences,
        next: &lineto_io::settings::Preferences,
    ) {
        if previous.shape_style() != next.shape_style() {
            self.shapes = std::array::from_fn(|_| next.shape_style());
        }
        if previous.arrow_style() != next.arrow_style() {
            self.arrow = next.arrow_style();
        }
        if previous.text_style() != next.text_style() {
            self.text = next.text_style();
        }
    }

    fn shape_index(kind: ShapeKind) -> usize {
        match kind {
            ShapeKind::Rect => 0,
            ShapeKind::RoundedRect => 1,
            ShapeKind::Diamond => 2,
            ShapeKind::Circle => 3,
            ShapeKind::Ellipse => 4,
            ShapeKind::Terminator => 5,
        }
    }
    pub fn get(&self, tool: Tool) -> lineto_doc::Style {
        match tool {
            Tool::Place(kind) => self.shapes[Self::shape_index(kind)].clone(),
            Tool::Connect => self.arrow.clone(),
            Tool::Text => self.text.clone(),
            Tool::Pen => self.pen.clone(),
            Tool::Select | Tool::Eraser => lineto_doc::Style::default(),
        }
    }
    pub fn set(&mut self, tool: Tool, style: lineto_doc::Style) {
        match tool {
            Tool::Place(kind) => self.shapes[Self::shape_index(kind)] = style,
            Tool::Connect => self.arrow = style,
            Tool::Text => self.text = style,
            Tool::Pen => self.pen = style,
            Tool::Select | Tool::Eraser => {}
        }
    }
}
