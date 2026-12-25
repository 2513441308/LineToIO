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
    SmartPen,
    Eraser,
    Frame,
    Fill,
    Vertices,
}

impl Tool {
    pub(crate) fn shortcut(self, keys: &ToolKeys) -> Option<egui::Key> {
        let key = match self {
            Self::Select => keys.select,
            Self::Place(kind) => match shape_tool(kind).group {
                ShapeGroup::Rect => keys.rectangle,
                ShapeGroup::Circle => keys.circle,
                ShapeGroup::Polygon => keys.polygon,
            },
            Self::Connect => keys.arrow,
            Self::Text => keys.text,
            Self::Pen | Self::SmartPen => keys.ink_keys()[0],
            Self::Eraser => keys.ink_keys()[1],
            Self::Frame | Self::Fill | Self::Vertices => return None,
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
            Tool::Place(kind) => shape_tool(kind).id,
            Tool::Text => "text",
            Tool::Connect => "connect",
            Tool::Pen => "pen",
            Tool::SmartPen => "smart_pen",
            Tool::Eraser => "eraser",
            Tool::Frame => "frame",
            Tool::Fill => "fill",
            Tool::Vertices => "vertices",
        }
    }

    pub(crate) fn pen_label(self) -> &'static str {
        if self == Self::SmartPen {
            "智能画笔"
        } else {
            "普通画笔"
        }
    }
}

/// 形状的中文名，工具栏、菜单和属性面板共用同一份映射。
pub(crate) fn shape_label(kind: ShapeKind) -> &'static str {
    kind.spec().label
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

pub(crate) struct ShapeTool {
    pub group: ShapeGroup,
    pub id: &'static str,
    pub keywords: &'static str,
    pub icon_size: [f32; 2],
}

/// 工具展示信息。顺序沿用右键菜单，搜索顺序独立沿用设置中的形状顺序。
macro_rules! shape_tools {
    ($($kind:ident => ($group:ident, $id:literal, $keywords:literal, $size:expr)),+ $(,)?) => {
        const MENU_ORDER: &[ShapeKind] = &[$(ShapeKind::$kind),+];
        pub(crate) fn shape_tool(kind: ShapeKind) -> ShapeTool {
            match kind {
                $(ShapeKind::$kind => ShapeTool { group: ShapeGroup::$group, id: $id, keywords: $keywords, icon_size: $size }),+
            }
        }
    };
}

shape_tools! {
    Rect => (Rect, "place_rect", "rectangle", [21.0, 19.0]),
    RoundedRect => (Rect, "place_rounded_rect", "rounded", [22.0, 20.0]),
    Terminator => (Rect, "place_terminator", "terminator capsule", [25.0, 18.0]),
    Circle => (Circle, "place_circle", "circle round", [20.0, 20.0]),
    Ellipse => (Circle, "place_ellipse", "ellipse", [21.0, 19.0]),
    Diamond => (Polygon, "place_diamond", "diamond", [23.0, 22.0]),
}

impl ShapeGroup {
    pub const ALL: [ShapeGroup; 3] = [Self::Rect, Self::Circle, Self::Polygon];

    pub fn members(self) -> impl Iterator<Item = ShapeKind> {
        MENU_ORDER
            .iter()
            .copied()
            .filter(move |kind| shape_tool(*kind).group == self)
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
    pub(crate) fn tools(&self, pen: Tool) -> [Tool; 8] {
        let [rect, circle, polygon] = ShapeGroup::ALL.map(|group| Tool::Place(self.get(group)));
        [
            Tool::Select,
            rect,
            circle,
            polygon,
            Tool::Connect,
            Tool::Text,
            pen,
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
    shapes: [lineto_doc::Style; ShapeKind::ALL.len()],
    arrow: lineto_doc::Style,
    text: lineto_doc::Style,
    pen: lineto_doc::Style,
    fill: lineto_doc::Style,
}
impl ToolStyles {
    pub fn shape_styles(&self) -> &lineto_engine::SmartPenStyles {
        &self.shapes
    }

    pub fn from_preferences(prefs: &lineto_io::settings::Preferences) -> Self {
        Self {
            shapes: std::array::from_fn(|_| prefs.shape_style()),
            arrow: prefs.arrow_style(),
            text: prefs.text_style(),
            pen: lineto_doc::Style::default(),
            fill: lineto_doc::Style {
                fill: [94, 115, 224, 210],
                ..lineto_doc::Style::default()
            },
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
        kind as usize
    }
    pub fn get(&self, tool: Tool) -> lineto_doc::Style {
        match tool {
            Tool::Place(kind) => self.shapes[Self::shape_index(kind)].clone(),
            Tool::Connect => self.arrow.clone(),
            Tool::Text => self.text.clone(),
            Tool::Pen => self.pen.clone(),
            Tool::Fill => self.fill.clone(),
            Tool::Select | Tool::SmartPen | Tool::Eraser | Tool::Frame | Tool::Vertices => {
                lineto_doc::Style::default()
            }
        }
    }
    pub fn set(&mut self, tool: Tool, style: lineto_doc::Style) {
        match tool {
            Tool::Place(kind) => self.shapes[Self::shape_index(kind)] = style,
            Tool::Connect => self.arrow = style,
            Tool::Text => self.text = style,
            Tool::Pen => self.pen = style,
            Tool::Fill => self.fill = style,
            Tool::Select | Tool::SmartPen | Tool::Eraser | Tool::Frame | Tool::Vertices => {}
        }
    }
}
