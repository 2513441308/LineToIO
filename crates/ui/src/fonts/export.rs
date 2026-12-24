//! 按需求快照已就绪字面。
use super::*;

pub(crate) struct ExportFace {
    pub family: FontFamily,
    pub weight: FontWeight,
    pub data: Arc<egui::FontData>,
    pub bundled: bool,
}

impl FontLoader {
    pub(crate) fn export_epoch(&self) -> u64 {
        self.export_epoch
    }

    pub(crate) fn export_faces(&self, requests: &[(FontFamily, FontWeight)]) -> Vec<ExportFace> {
        // Only use ready resources for the requested text, plus the installed base fallback.
        // Alias entries carry the requested family but refer to the exact same loaded face.
        let mut faces = Vec::new();
        for (family, weight) in requests {
            let bold = *weight == FontWeight::Bold;
            let resolved = resolved_name(&self.aliases, family);
            let Some(&index) = self
                .index
                .get(&catalog::normalized(resolved))
                .or_else(|| self.index.get(&catalog::normalized(fallback(family))))
            else {
                continue;
            };
            let name = fallback(&self.entries[index].family);
            if let Some(data) = self.definitions.font_data.get(&face_key(name, bold)) {
                faces.push(ExportFace {
                    family: family.clone(),
                    weight: *weight,
                    data: data.clone(),
                    bundled: index < self.bundled_count,
                });
            }
        }
        faces
    }
}
