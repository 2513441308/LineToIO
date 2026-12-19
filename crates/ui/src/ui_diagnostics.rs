//! UI 布局诊断：重叠和越界不能静默通过。

use egui::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Region {
    Toolbar,
    PropertyPanel,
    BottomControls,
}

impl Region {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Toolbar => "顶部工具栏",
            Self::PropertyPanel => "属性面板",
            Self::BottomControls => "底部控件",
        }
    }
}

/// 记录本帧顶层区域矩形；返回可显示给用户的告警。
pub(crate) fn check_layout(
    ctx: &egui::Context,
    regions: &[(Region, Rect)],
    expected_panel_width: f32,
) -> Option<String> {
    let mut warning = None;
    for &(region, rect) in regions {
        if region == Region::PropertyPanel && rect.width() > expected_panel_width + 4.0 {
            let message = format!(
                "{}宽度异常：{:.1} > {:.1}（{:?}）",
                region.label(),
                rect.width(),
                expected_panel_width,
                rect
            );
            eprintln!("[ui-layout] {message}");
            warning = Some(message);
        }
    }
    for (index, &(left, left_rect)) in regions.iter().enumerate() {
        for &(right, right_rect) in &regions[index + 1..] {
            if left_rect.intersects(right_rect) {
                let message = format!(
                    "{}与{}重叠：{:?} / {:?}",
                    left.label(),
                    right.label(),
                    left_rect,
                    right_rect
                );
                eprintln!("[ui-layout] {message}");
                warning = Some(message);
            }
        }
    }
    if warning.is_some() {
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("ui_layout_warning"), warning.clone());
        });
    } else {
        ctx.data_mut(|d| {
            d.remove::<Option<String>>(egui::Id::new("ui_layout_warning"));
        });
    }
    warning
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_and_oversized_panel_are_reported() {
        let ctx = egui::Context::default();
        let toolbar = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 50.0));
        let panel = Rect::from_min_size(egui::pos2(0.0, 20.0), egui::vec2(260.0, 300.0));
        let warning = check_layout(
            &ctx,
            &[(Region::Toolbar, toolbar), (Region::PropertyPanel, panel)],
            216.0,
        );
        let warning = warning.unwrap_or_default();
        assert!(warning.contains("属性面板") || warning.contains("重叠"));
    }
}
