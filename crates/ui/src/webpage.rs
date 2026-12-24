use egui::{Pos2, Rect, Vec2};
use lineto_doc::{ElementId, WebpageSource};
use std::collections::HashMap;

/// Geometry in egui points relative to the desktop window's content.
pub struct WebPreview<'a> {
    pub id: ElementId,
    pub source: &'a WebpageSource,
    pub bounds: Rect,
    pub clip: Rect,
    pub pixels_per_point: f32,
}

pub enum WebPreviewEvent {
    Loading,
    Loaded,
    Exit,
    Failed(String),
}

pub trait WebPreviewHost {
    fn update(
        &mut self,
        frame: &eframe::Frame,
        previews: &[WebPreview<'_>],
    ) -> Vec<(ElementId, WebPreviewEvent)>;

    /// 临时隐藏网页视图（菜单、弹窗或文字编辑遮挡），保留活动页面和加载状态。
    fn hide(&mut self) {}
}

#[derive(Debug, Default)]
pub(crate) struct WebpageState {
    pub placement: bool,
    pub placement_drag: Option<lineto_engine::PlacementGesture>,
    pub cards: HashMap<ElementId, CardStatus>,
    pub open_external: Option<String>,
    pub viewport: Option<Rect>,
}

// A blank card uses the existing static HTML format so it can be saved and reopened.
const EMPTY_HTML: &str = "<!-- lineto:empty-webpage -->";

pub(crate) fn empty_source() -> WebpageSource {
    WebpageSource::Html(EMPTY_HTML.into())
}

pub(crate) fn is_empty(source: &WebpageSource) -> bool {
    matches!(source, WebpageSource::Html(html) if html.as_ref() == EMPTY_HTML)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CardStatus {
    Loading,
    Loaded,
    Error(String),
}

impl WebpageState {
    pub fn is_open(&self, id: ElementId) -> bool {
        matches!(
            self.cards.get(&id),
            Some(CardStatus::Loading | CardStatus::Loaded)
        )
    }

    pub fn toggle(&mut self, id: ElementId) {
        if self.is_open(id) {
            self.cards.remove(&id);
        } else {
            self.cards.insert(id, CardStatus::Loading);
        }
    }
}

const HEADER_HEIGHT: f32 = 68.0;
const BUTTON_TOP: f32 = 32.0;
const BUTTON_HEIGHT: f32 = 28.0;
const MIN_BODY_HEIGHT: f32 = 20.0;
const FULL_BROWSER_BUTTON_WIDTH: f32 = 118.0;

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

pub(crate) fn buttons(rect: Rect, has_url: bool) -> (Rect, Option<Rect>) {
    let header = header_height(rect);
    let scale = (header / HEADER_HEIGHT).clamp(0.0, 1.0);
    let y = rect.top() + BUTTON_TOP * scale;
    let available = (rect.top() + header - y).max(0.0);
    let height = (BUTTON_HEIGHT * scale).min(available);
    let left = rect.left() + 10.0;
    let width = (rect.width() - 20.0).max(1.0);
    let browser_width = if has_url && width >= 218.0 {
        FULL_BROWSER_BUTTON_WIDTH
    } else if has_url && width >= 128.0 {
        54.0
    } else {
        0.0
    };
    let primary_width = if browser_width > 0.0 {
        width - browser_width - 8.0
    } else {
        width
    };
    let primary = Rect::from_min_size(
        Pos2::new(left, y),
        Vec2::new(primary_width.min(92.0), height),
    );
    let browser = (browser_width > 0.0).then(|| {
        Rect::from_min_size(
            Pos2::new(primary.right() + 8.0, y),
            Vec2::new(browser_width, height),
        )
    });
    (primary, browser)
}

pub(crate) fn browser_label(button: Rect) -> &'static str {
    if button.width() >= FULL_BROWSER_BUTTON_WIDTH {
        "在浏览器中打开"
    } else {
        "浏览器"
    }
}

pub(crate) fn body(rect: Rect) -> Rect {
    let bezel = (rect.width() * 0.04).clamp(1.0, 6.0);
    Rect::from_min_max(
        Pos2::new(rect.left() + bezel, rect.top() + header_height(rect)),
        Pos2::new(
            rect.right() - bezel,
            rect.bottom() - (rect.height() * 0.04).clamp(1.0, 6.0),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_keeps_header_and_body_inside_card() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let body = body(rect);
        let (primary, browser) = buttons(rect, true);
        assert_eq!(body.top(), 68.0);
        assert!(body.is_positive());
        assert!(rect.contains_rect(body));
        assert!(rect.contains_rect(primary));
        assert!(browser.is_some_and(|button| rect.contains_rect(button)));
        let narrow = rect.with_max_x(158.0);
        let (primary, browser) = buttons(narrow, true);
        assert!(browser.is_some_and(|button| {
            narrow.contains_rect(button)
                && button.left() > primary.right()
                && browser_label(button) == "浏览器"
        }));
    }

    #[test]
    fn small_card_keeps_body_and_buttons_inside() {
        for height in [2.0, 20.0, 32.0, 60.0, 88.0] {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, height));
            let body = body(rect);
            let (primary, browser) = buttons(rect, true);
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
