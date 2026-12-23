use egui::{Pos2, Rect, Vec2};
use lineto_doc::ElementId;

/// Geometry in egui points relative to the desktop window's content.
pub struct WebPreview<'a> {
    pub id: ElementId,
    pub url: &'a str,
    pub bounds: Rect,
    pub clip: Rect,
    pub pixels_per_point: f32,
}

pub enum WebPreviewEvent {
    Loading,
    Loaded,
    Hidden,
    Exit,
    Failed(String),
}

pub trait WebPreviewHost {
    fn update(&mut self, frame: &eframe::Frame, preview: Option<WebPreview<'_>>)
    -> WebPreviewEvent;

    /// 临时隐藏网页视图（菜单、弹窗或文字编辑遮挡），保留活动页面和加载状态。
    fn hide(&mut self) {}
}

#[derive(Debug, Default)]
pub(crate) struct WebpageState {
    pub placement: Option<String>,
    pub active: Option<ElementId>,
    pub loading: bool,
    pub error: Option<(ElementId, String)>,
    pub open_external: Option<String>,
    pub viewport: Option<Rect>,
}

const HEADER_HEIGHT: f32 = 68.0;
const BUTTON_TOP: f32 = 32.0;
const BUTTON_HEIGHT: f32 = 28.0;
const MIN_BODY_HEIGHT: f32 = 20.0;

/// 卡片缩小时按比例压缩头部，优先给网页主体保留空间；默认尺寸保持原布局。
pub(crate) fn header_height(rect: Rect) -> f32 {
    let height = rect.height();
    if height >= HEADER_HEIGHT + MIN_BODY_HEIGHT {
        HEADER_HEIGHT
    } else if height <= 1.0 {
        height.max(0.0)
    } else {
        (height - MIN_BODY_HEIGHT)
            .max(height * 0.5)
            .clamp(0.0, (height - 1.5).max(0.0))
    }
}

pub(crate) fn buttons(rect: Rect, active: bool) -> (Rect, Option<Rect>) {
    let header = header_height(rect);
    let scale = (header / HEADER_HEIGHT).clamp(0.0, 1.0);
    let y = rect.top() + BUTTON_TOP * scale;
    let available = (rect.top() + header - y).max(0.0);
    let height = (BUTTON_HEIGHT * scale).min(available);
    let left = rect.left() + 10.0;
    let width = (rect.width() - 20.0).max(1.0);
    let primary = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width.min(92.0), height));
    let browser = (!active && width >= 218.0).then(|| {
        Rect::from_min_size(
            Pos2::new(primary.right() + 8.0, y),
            Vec2::new(118.0, height),
        )
    });
    (primary, browser)
}

pub(crate) fn body(rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + header_height(rect)),
        rect.max - Vec2::splat(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_keeps_header_and_body_inside_card() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let body = body(rect);
        let (primary, browser) = buttons(rect, false);
        assert_eq!(body.top(), 68.0);
        assert!(body.is_positive());
        assert!(rect.contains_rect(body));
        assert!(rect.contains_rect(primary));
        assert!(browser.is_some_and(|button| rect.contains_rect(button)));
    }

    #[test]
    fn small_card_keeps_body_and_buttons_inside() {
        for height in [2.0, 20.0, 32.0, 60.0, 88.0] {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, height));
            let body = body(rect);
            let (primary, browser) = buttons(rect, false);
            assert!(body.min.y < body.max.y, "高度 {height} 的网页主体应为正");
            assert!(rect.contains_rect(body), "高度 {height} 的网页主体不应越界");
            assert!(
                rect.contains_rect(primary),
                "高度 {height} 的主按钮不应越界"
            );
            assert!(browser.is_none());
        }
        let tall = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 32.0));
        assert!(body(tall).top() < 32.0);
        assert!(primary_bottom(tall) <= tall.bottom());
    }

    fn primary_bottom(rect: Rect) -> f32 {
        buttons(rect, false).0.bottom()
    }
}
