//! 只读系统字体，不分发或下载字体。
use std::{path::PathBuf, sync::Arc};
pub(super) fn install(ctx: &egui::Context) -> Result<PathBuf, String> {
    let root = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows"));
    for name in ["simhei.ttf", "msyh.ttc", "simsun.ttc"] {
        let path = root.join("Fonts").join(name);
        if let Ok(bytes) = std::fs::read(&path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "system_cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("system_cjk".into());
            }
            ctx.set_fonts(fonts);
            return Ok(path);
        }
    }
    Err(format!(
        "未能读取 {} 下的中文字体；中文可能显示为空框",
        root.join("Fonts").display()
    ))
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn system_font_provides_actual_chinese_glyphs() {
        let ctx = egui::Context::default();
        assert!(super::install(&ctx).is_ok());
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert!(
                ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(14.0), "中文图形文字"))
            );
        })
        .drop_without_applying_deltas();
    }
}
