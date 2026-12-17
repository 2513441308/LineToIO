//! 设计令牌。
//!
//! 只放纯数据：颜色、字号、间距、圆角、阴影。不依赖 egui，也不依赖任何渲染后端，
//! 因此 `lineto-ui`、将来的 SVG 导出和 Web 端可以共用同一套值。
//!
//! 色值取自 Excalidraw 的 `packages/excalidraw/css/theme.scss`（MIT），
//! 命名沿用其语义，便于对照参考项目。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

mod palette;
mod typography;

pub use palette::{Dark, Light, Palette};
pub use typography::{FontWeight, Typography};

/// 圆角半径，单位为逻辑像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius {
    /// 小圆角：按钮、输入框内部。
    pub sm: f32,
    /// 中圆角：面板、工具条。
    pub md: f32,
    /// 大圆角：胶囊、对话框。
    pub lg: f32,
}

impl Default for Radius {
    fn default() -> Self {
        Radius {
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
        }
    }
}

/// 间距，单位为逻辑像素，基于 4px 网格。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0,
        }
    }
}

/// 线宽，单位为文档坐标。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeWidth {
    /// 细线，用于网格。
    pub hairline: f32,
    /// 默认描边。
    pub regular: f32,
    /// 粗线。
    pub bold: f32,
}

impl Default for StrokeWidth {
    fn default() -> Self {
        StrokeWidth {
            hairline: 0.5,
            regular: 2.0,
            bold: 4.0,
        }
    }
}

/// 阴影预设。不透明度与偏移对齐 Excalidraw 的 `--shadow-island`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub blur: f32,
    pub spread: f32,
    pub alpha: u8,
}

impl Shadow {
    /// 浮层面板（工具栏、缩放条）。
    pub const ISLAND: Shadow = Shadow {
        blur: 1.0,
        spread: 0.0,
        alpha: 44,
    };
}

/// 完整主题：调色板 + 字体 + 间距 + 圆角 + 线宽 + 阴影。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub palette: Palette,
    pub typography: Typography,
    pub radius: Radius,
    pub spacing: Spacing,
    pub stroke: StrokeWidth,
    pub shadow: Shadow,
}

impl Theme {
    /// 浅色主题，默认。
    pub const fn light() -> Self {
        Theme {
            palette: Light::PALETTE,
            typography: Typography::default_ui(),
            radius: Radius {
                sm: 4.0,
                md: 8.0,
                lg: 12.0,
            },
            spacing: Spacing {
                xs: 4.0,
                sm: 8.0,
                md: 12.0,
                lg: 16.0,
                xl: 24.0,
            },
            stroke: StrokeWidth {
                hairline: 0.5,
                regular: 2.0,
                bold: 4.0,
            },
            shadow: Shadow::ISLAND,
        }
    }

    /// 深色主题。色值同时取自 Excalidraw 的暗色变量。
    pub const fn dark() -> Self {
        Theme {
            palette: Dark::PALETTE,
            ..Theme::light()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_differ_in_background() {
        assert_ne!(
            Theme::light().palette.background,
            Theme::dark().palette.background
        );
    }

    #[test]
    fn spacing_follows_four_pixel_grid() {
        let s = Spacing::default();
        for v in [s.xs, s.sm, s.md, s.lg, s.xl] {
            assert_eq!(v % 4.0, 0.0, "{v} 不是 4 的倍数");
        }
    }
}
