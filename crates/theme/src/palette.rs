//! 调色板。
//!
//! 色值取自 Excalidraw `packages/excalidraw/css/theme.scss`（MIT License）。
//! 命名保留其语义（brand / surface / on-surface / gray 阶梯），便于和参考项目对照。

/// 语义化调色板。颜色为 RGBA8，与 `lineto-doc::Style` 直接对应。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// 画布背景。
    pub background: [u8; 4],
    /// 最低层表面（画布上的卡片）。
    pub surface_lowest: [u8; 4],
    /// 低层表面。
    pub surface_low: [u8; 4],
    /// 中层表面。
    pub surface_mid: [u8; 4],
    /// 高层表面（按钮悬停）。
    pub surface_high: [u8; 4],
    /// 卡片、工具栏底色。
    pub island: [u8; 4],
    /// 正文文字。
    pub on_surface: [u8; 4],
    /// 弱化文字。
    pub text_muted: [u8; 4],
    /// 品牌主色。
    pub brand: [u8; 4],
    /// 品牌悬停态。
    pub brand_hover: [u8; 4],
    /// 品牌按下态。
    pub brand_active: [u8; 4],
    /// 品牌浅色背景。
    pub brand_light: [u8; 4],
    /// 选中高亮。
    pub selection: [u8; 4],
    /// 边框。
    pub border: [u8; 4],
    /// 网格细线。
    pub grid: [u8; 4],
    /// 网格粗线（每 5 格）。
    pub grid_bold: [u8; 4],
    /// 危险操作。
    pub danger: [u8; 4],
}

/// 浅色主题色值。
pub struct Light;

impl Light {
    pub const PALETTE: Palette = Palette {
        background: [255, 255, 255, 255],
        surface_lowest: [255, 255, 255, 255],
        surface_low: [0xEC, 0xEC, 0xF4, 255],
        surface_mid: [0xF6, 0xF6, 0xF9, 255],
        surface_high: [0xF1, 0xF0, 0xFF, 255],
        island: [255, 255, 255, 255],
        on_surface: [0x1B, 0x1B, 0x1F, 255],
        text_muted: [0x64, 0x64, 0x6B, 255],
        brand: [0x69, 0x65, 0xDB, 255],
        brand_hover: [0x57, 0x53, 0xD0, 255],
        brand_active: [0x44, 0x40, 0xBF, 255],
        brand_light: [0xE3, 0xE2, 0xFE, 255],
        selection: [0x69, 0x65, 0xDB, 255],
        border: [0xD6, 0xD6, 0xD6, 255],
        grid: [0xE5, 0xE5, 0xE5, 255],
        grid_bold: [0xDD, 0xDD, 0xDD, 255],
        danger: [0xDB, 0x69, 0x65, 255],
    };
}

/// 深色主题色值。
pub struct Dark;

impl Dark {
    pub const PALETTE: Palette = Palette {
        background: [0x12, 0x12, 0x12, 255],
        surface_lowest: [0x12, 0x12, 0x12, 255],
        surface_low: [0x24, 0x23, 0x2C, 255],
        surface_mid: [0x18, 0x18, 0x1B, 255],
        surface_high: [0x2E, 0x2D, 0x39, 255],
        island: [0x24, 0x24, 0x24, 255],
        on_surface: [0xE3, 0xE3, 0xE8, 255],
        text_muted: [0x99, 0x99, 0x99, 255],
        brand: [0x7B, 0x77, 0xE8, 255],
        brand_hover: [0x8B, 0x87, 0xF0, 255],
        brand_active: [0xA5, 0xA1, 0xFF, 255],
        brand_light: [0x33, 0x31, 0x55, 255],
        selection: [0x7B, 0x77, 0xE8, 255],
        border: [0x3D, 0x3D, 0x3D, 255],
        grid: [0x2A, 0x2A, 0x30, 255],
        grid_bold: [0x3A, 0x3A, 0x42, 255],
        danger: [0xD6, 0x55, 0x50, 255],
    };
}

impl Palette {
    /// 元素默认填充色。
    pub fn element_fill(self) -> [u8; 4] {
        self.surface_lowest
    }

    /// 元素默认描边色。
    pub fn element_stroke(self) -> [u8; 4] {
        self.on_surface
    }
}
