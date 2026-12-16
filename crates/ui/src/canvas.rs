//! 画布视图：视口变换、缩放平移、输入到命令的翻译。

use lineto_engine::Session;

/// 画布的可视状态与交互入口。
#[derive(Debug, Default)]
pub struct CanvasView {
    /// 视口左上角对应的文档坐标。
    pub offset_x: f64,
    pub offset_y: f64,
    /// 缩放倍数，1.0 为 100%。
    pub zoom: f64,
}

impl CanvasView {
    pub fn new() -> Self {
        CanvasView {
            offset_x: 0.0,
            offset_y: 0.0,
            zoom: 1.0,
        }
    }

    /// 文档坐标 → 屏幕坐标。
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.offset_x) * self.zoom,
            (y - self.offset_y) * self.zoom,
        )
    }

    /// 屏幕坐标 → 文档坐标。
    pub fn to_doc(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.zoom + self.offset_x, y / self.zoom + self.offset_y)
    }

    /// 以光标为中心缩放，避免内容在缩放时漂移。
    pub fn zoom_at(&mut self, screen_x: f64, screen_y: f64, factor: f64) {
        let (doc_x, doc_y) = self.to_doc(screen_x, screen_y);
        self.zoom = (self.zoom * factor).clamp(0.1, 10.0);
        self.offset_x = doc_x - screen_x / self.zoom;
        self.offset_y = doc_y - screen_y / self.zoom;
    }

    /// 一帧的输入处理与绘制入口。实现待接入 egui。
    pub fn show(&mut self, _session: &mut Session) {}
}
