//! 设置页持有草稿。应用只接收通过校验并写入磁盘的设置。
use crate::{toolbar::shape_label, ui_style};
use lineto_doc::ShapeKind;
use lineto_io::settings::{
    CORNER_RANGE, FONT_RANGE, GRID_RANGE, HeadType, LineType, Preferences, SHAPE_KINDS, SIZE_RANGE,
    SNAP_RANGE, STROKE_RANGE, SettingsFile, ZOOM_RANGE,
};
use std::path::PathBuf;

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Canvas,
    Shapes,
    Arrows,
    Text,
}

#[derive(Default)]
pub(super) struct SettingsEditor {
    file: Option<SettingsFile>,
    draft: Preferences,
    updated: Option<Preferences>,
    page: Page,
    load_error: Option<String>,
    feedback: Option<Result<&'static str, String>>,
    font_name: String,
    common_fonts: String,
    customize_fonts: bool,
    reset_invalid: bool,
}

impl SettingsEditor {
    pub fn load(path: Option<PathBuf>) -> (Self, Preferences) {
        let mut editor = Self {
            file: path.map(SettingsFile::open),
            ..Self::default()
        };
        let settings = editor.read().unwrap_or_default();
        (editor, settings)
    }

    pub fn begin(&mut self, preferences: &Preferences) {
        self.replace_draft(preferences.clone());
        self.feedback = None;
        self.reset_invalid = false;
    }

    fn replace_draft(&mut self, preferences: Preferences) {
        self.font_name = preferences.text.font.clone().unwrap_or_default();
        self.customize_fonts = preferences.system_fonts.is_some();
        self.common_fonts = preferences
            .system_fonts
            .as_deref()
            .unwrap_or_default()
            .join("\n");
        self.draft = preferences;
    }

    pub fn take_update(&mut self) -> Option<Preferences> {
        self.updated.take()
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    fn read(&mut self) -> Option<Preferences> {
        let result = self.file.as_mut().map_or_else(
            || Err("无法找到系统用户配置目录。".to_owned()),
            SettingsFile::load,
        );
        match result {
            Ok(settings) => {
                self.load_error = None;
                Some(settings)
            }
            Err(error) => {
                tracing::event!(
                    target: "ui",
                    tracing::Level::WARN,
                    event = "settings.apply_result",
                    result = "defaults",
                    reason = if self.file.is_some() {
                        "load_failed"
                    } else {
                        "no_user_directory"
                    }
                );
                self.load_error = Some(error);
                None
            }
        }
    }

    fn save(&mut self) -> bool {
        let font = self.font_name.trim();
        self.draft.text.font = (!font.is_empty()).then(|| font.to_owned());
        self.draft.system_fonts = self.customize_fonts.then(|| {
            self.common_fonts
                .lines()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        });
        let Some(file) = &mut self.file else {
            tracing::event!(
                target: "ui",
                tracing::Level::WARN,
                event = "settings.save_finished",
                result = "failed",
                reason = "no_user_directory"
            );
            return false;
        };
        match file.save(&self.draft, self.reset_invalid) {
            Ok(()) => {
                self.load_error = None;
                self.updated = Some(self.draft.clone());
                tracing::event!(
                    target: "ui",
                    tracing::Level::INFO,
                    event = "settings.save_finished",
                    result = "saved"
                );
                true
            }
            Err(error) => {
                tracing::event!(
                    target: "ui",
                    tracing::Level::WARN,
                    event = "settings.save_finished",
                    result = "failed",
                    reason = "write_or_validate_failed"
                );
                self.feedback = Some(Err(error));
                false
            }
        }
    }

    /// 返回 true 时关闭模态。加载和保存的结果通过 take_update 交给应用。
    pub fn show(&mut self, ui: &mut egui::Ui, body_height: f32) -> bool {
        ui.heading("设置");
        ui.horizontal(|ui| {
            let pages = [
                (Page::Canvas, "画布"),
                (Page::Shapes, "图形"),
                (Page::Arrows, "箭头"),
                (Page::Text, "文字与字体"),
            ];
            let width = ui_style::column_width(ui, pages.len());
            for (page, name) in pages {
                if ui_style::button(
                    ui,
                    name,
                    self.page == page,
                    egui::vec2(width, ui_style::CONTROL_HEIGHT),
                )
                .clicked()
                {
                    self.page = page;
                }
            }
        });
        let normal = ui.visuals().text_color();
        let error = ui.visuals().error_fg_color;
        let notice = match self.feedback.as_ref() {
            Some(Ok(message)) => Some((*message, normal)),
            Some(Err(message)) => Some((message.as_str(), error)),
            None => self.load_error.as_deref().map(|message| (message, error)),
        };
        if let Some((message, color)) = notice {
            ui.add(egui::Label::new(egui::RichText::new(message).color(color)).truncate())
                .on_hover_text(message);
        }
        egui::ScrollArea::vertical()
            .id_salt(("settings_body", self.page as u8))
            .max_height(body_height)
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                match self.page {
                    Page::Canvas => {
                        let canvas = &mut self.draft.canvas;
                        number(ui, "网格间距", &mut canvas.grid_spacing, GRID_RANGE, 1.0);
                        number(
                            ui,
                            "滚轮缩放速度（倍）",
                            &mut canvas.wheel_zoom_speed,
                            ZOOM_RANGE,
                            0.05,
                        );
                        number(
                            ui,
                            "吸附距离（0 为关闭）",
                            &mut canvas.snap_radius,
                            SNAP_RANGE,
                            1.0,
                        );
                    }
                    Page::Shapes => {
                        ui.small("点击新建时使用以下尺寸。");
                        let shapes = &mut self.draft.shapes;
                        color(ui, "填充", &mut shapes.fill);
                        color(ui, "描边颜色", &mut shapes.stroke);
                        number(ui, "描边粗细", &mut shapes.stroke_width, STROKE_RANGE, 0.1);
                        number(ui, "圆角半径", &mut shapes.corner_radius, CORNER_RANGE, 1.0);
                        for kind in SHAPE_KINDS {
                            let size = shapes.sizes.size_mut(kind);
                            dimensions(ui, shape_label(kind), size, kind == ShapeKind::Circle);
                        }
                    }
                    Page::Arrows => {
                        let arrows = &mut self.draft.arrows;
                        color(ui, "描边颜色", &mut arrows.stroke);
                        number(ui, "描边粗细", &mut arrows.stroke_width, STROKE_RANGE, 0.1);
                        choices(
                            ui,
                            "箭头头型",
                            &mut arrows.head,
                            [
                                (HeadType::None, "无头"),
                                (HeadType::End, "单头"),
                                (HeadType::Both, "双头"),
                            ],
                        );
                        choices(
                            ui,
                            "线型",
                            &mut arrows.line,
                            [
                                (LineType::Solid, "实线"),
                                (LineType::Dashed, "虚线"),
                                (LineType::Dotted, "点线"),
                            ],
                        );
                    }
                    Page::Text => {
                        let text = &mut self.draft.text;
                        color(ui, "文字颜色", &mut text.color);
                        number(ui, "字号", &mut text.font_size, FONT_RANGE, 1.0);
                        dimensions(ui, "文字框", &mut text.size, false);
                        ui.label("默认字体家族");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.font_name)
                                .hint_text("留空使用内置字体"),
                        );
                        ui.checkbox(&mut self.customize_fonts, "自定义常用系统字体");
                        if self.customize_fonts {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.common_fonts)
                                    .desired_rows(3)
                                    .hint_text("每行一个已安装的字体家族，最多五个"),
                            );
                        }
                    }
                }
                ui.separator();
                if let Some(file) = &self.file {
                    ui.small("配置文件");
                    ui.add(
                        egui::Label::new(file.path().display().to_string())
                            .selectable(true)
                            .wrap(),
                    );
                }
            });
        ui.separator();
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if form_button(ui, "恢复默认值", false) {
                self.replace_draft(Preferences::default());
                self.reset_invalid = true;
                self.feedback = Some(Ok(if self.load_error.is_some() {
                    "已填入默认值。保存后生效，损坏的原配置会保留备份。"
                } else {
                    "已填入默认值，保存后生效。"
                }));
            }
            if form_button(ui, "从文件重新加载", false) {
                self.feedback = None;
                self.reset_invalid = false;
                if let Some(settings) = self.read() {
                    self.replace_draft(settings.clone());
                    self.updated = Some(settings);
                }
            }
            if form_button(ui, "取消", false) {
                close = true;
            }
            if ui
                .add_enabled_ui(self.file.is_some(), |ui| form_button(ui, "保存设置", true))
                .inner
                && self.save()
            {
                close = true;
            }
        });
        close
    }
}

fn number<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    speed: f64,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(range).speed(speed));
    });
}

fn dimensions(ui: &mut egui::Ui, label: &str, size: &mut [f64; 2], square: bool) {
    ui.horizontal(|ui| {
        ui.label(label);
        if square {
            if ui
                .add(
                    egui::DragValue::new(&mut size[0])
                        .range(SIZE_RANGE)
                        .prefix("直径 "),
                )
                .changed()
            {
                size[1] = size[0];
            }
        } else {
            ui.add(
                egui::DragValue::new(&mut size[0])
                    .range(SIZE_RANGE)
                    .prefix("宽 "),
            );
            ui.add(
                egui::DragValue::new(&mut size[1])
                    .range(SIZE_RANGE)
                    .prefix("高 "),
            );
        }
    });
}

fn color(ui: &mut egui::Ui, label: &str, value: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(label);
        crate::color_picker::swatch(ui, label, value, ui_style::CONTROL_HEIGHT);
    });
}

fn choices<T: Copy + PartialEq, const N: usize>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    entries: [(T, &str); N],
) {
    ui.label(label);
    ui.horizontal(|ui| {
        let width = ui_style::column_width(ui, N);
        for (option, name) in entries {
            if ui_style::button(
                ui,
                name,
                *value == option,
                egui::vec2(width, ui_style::CONTROL_HEIGHT),
            )
            .clicked()
            {
                *value = option;
            }
        }
    });
}

fn form_button(ui: &mut egui::Ui, label: &str, primary: bool) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    let width = galley.size().x + 2.0 * ui.spacing().button_padding.x;
    ui_style::button(
        ui,
        label,
        primary,
        egui::vec2(width, ui_style::CONTROL_HEIGHT),
    )
    .clicked()
}
