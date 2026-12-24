//! Shared font registration and fallback chains.
use super::*;

impl FontLoader {
    pub(super) fn register(&mut self, key: String, data: egui::FontData) {
        self.loaded_bytes += data.font.len();
        self.export_epoch = self.export_epoch.wrapping_add(1);
        self.definitions
            .font_data
            .insert(key.clone(), Arc::new(data));
        let mut chain = self.definitions.families[&egui::FontFamily::Proportional].clone();
        if !chain.contains(&key) {
            chain.insert(0, key.clone());
        }
        // For Latin bold faces, use the bundled bold for any missing CJK glyphs once ready.
        let cjk_bold = face_key(BASE, true);
        if key.starts_with("lineto:bold:")
            && key != cjk_bold
            && self.definitions.font_data.contains_key(&cjk_bold)
        {
            chain.insert(1, cjk_bold.clone());
        }
        if key == cjk_bold {
            for (family, chain) in &mut self.definitions.families {
                if matches!(family, egui::FontFamily::Name(name) if name.starts_with("lineto:bold:"))
                {
                    chain.insert(1, key.clone());
                }
            }
        }
        self.definitions
            .families
            .insert(egui::FontFamily::Name(key.into()), chain);
    }
}
