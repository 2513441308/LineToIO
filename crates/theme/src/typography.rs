//! 字体阶梯。
//!
//! 界面字体参考 Excalidraw：优先 `Assistant`，回退到系统 UI 字体。
//! Windows 中文回退由 UI 选择单份可用系统字体，模型不关心字体文件。
//! 画布元素字体单独一组，默认用系统 UI 字体，保留后续接入手绘字体的位置。

/// 字重。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Regular,
    Medium,
    Bold,
}

impl FontWeight {
    pub fn as_u16(self) -> u16 {
        match self {
            FontWeight::Regular => 400,
            FontWeight::Medium => 500,
            FontWeight::Bold => 700,
        }
    }
}

/// 字体阶梯。尺寸单位为逻辑像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typography {
    /// 界面正文字号。
    pub ui_size: f32,
    /// 界面小号字（提示、缩放百分比）。
    pub ui_small: f32,
    /// 界面大号字（标题）。
    pub ui_large: f32,
    /// 画布元素默认字号。
    pub canvas_size: f32,
    /// 界面字重。
    pub ui_weight: FontWeight,
    /// 行高倍数。
    pub line_height: f32,
}

impl Typography {
    pub const fn default_ui() -> Self {
        Typography {
            ui_size: 15.0,
            ui_small: 13.0,
            ui_large: 17.0,
            canvas_size: 16.0,
            ui_weight: FontWeight::Regular,
            line_height: 1.4,
        }
    }
}

impl Default for Typography {
    fn default() -> Self {
        Typography::default_ui()
    }
}
