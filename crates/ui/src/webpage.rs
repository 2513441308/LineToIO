use egui::Rect;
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

/// 卡片四边使用相同的细边。缩到极小时也保留可用的屏幕区域。
pub(crate) fn body(rect: Rect) -> Rect {
    let bezel = (rect.width().min(rect.height()) * 0.2).clamp(0.0, 5.0);
    rect.shrink(bezel)
}

/// 原生网页让出手柄的整个命中区，并在顶部留出拖动条。
pub(crate) fn live_body(rect: Rect) -> Rect {
    let inset = crate::canvas::resize::HANDLE_HIT_RADIUS + 2.0;
    let top = (rect.height() * 0.45).clamp(inset, 24.0);
    rect.shrink(inset).with_min_y(rect.top() + top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_fills_the_card_with_an_even_thin_bezel() {
        for (width, height) in [(400.0, 300.0), (90.0, 40.0), (100.0, 2.0), (2.0, 100.0)] {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let screen = body(rect);
            let bezel = screen.left() - rect.left();
            assert!(screen.is_positive() && rect.contains_rect(screen));
            assert!(bezel > 0.0 && bezel <= 5.0);
            for side in [
                screen.top(),
                width - screen.right(),
                height - screen.bottom(),
            ] {
                assert!((side - bezel).abs() < 0.001);
            }
        }
    }
}
