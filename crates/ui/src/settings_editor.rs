//! 设置页持有草稿。应用只接收通过校验并写入磁盘的设置。
use crate::{toolbar::shape_label, ui_style};
use lineto_doc::ShapeKind;
use lineto_io::settings::{
    BrushPanelPosition, CORNER_RANGE, FONT_RANGE, GRID_RANGE, HeadType, HorizontalTextAlign,
    LineType, MAX_SHORTCUTS, PASTE_OFFSET_RANGE, Preferences, SHAPE_KINDS, SHAPE_SIZE_RANGE,
    SNAP_RANGE, STROKE_RANGE, SettingsFile, ShortcutPresets, TEXT_SIZE_RANGE, ToolKeys,
    VerticalTextAlign, ZOOM_RANGE,
};
use lineto_theme::Theme;
use std::path::PathBuf;

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Canvas,
    Shapes,
    Arrows,
    Text,
    ToolKeys,
    Shortcuts,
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
    tool_key_fields: [String; 8],
}

impl SettingsEditor {
    pub fn load(path: Option<PathBuf>) -> (Self, Preferences) {
        let mut editor = Self {
            file: path.map(SettingsFile::open),
            ..Self::default()
        };
        let settings = editor.read(false).unwrap_or_default();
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
        self.tool_key_fields = preferences.tool_keys.keys().map(|key| key.to_string());
        self.draft = preferences;
    }

    pub fn take_update(&mut self) -> Option<Preferences> {
        self.updated.take()
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    fn read(&mut self, reload: bool) -> Option<Preferences> {
        let result = self.file.as_mut().map_or_else(
            || Err("无法找到系统用户配置目录。".to_owned()),
            |file| if reload { file.reload() } else { file.load() },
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
                    result = if reload { "kept_current" } else { "defaults" },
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
        let mut keys = ToolKeys::default();
        keys.set_keys(self.tool_key_fields.each_ref().map(|field| {
            let mut chars = field.trim().chars();
            chars
                .next()
                .filter(|_| chars.next().is_none())
                .map_or(' ', |key| key.to_ascii_uppercase())
        }));
        if let Err(error) = keys.validate() {
            self.feedback = Some(Err(error));
            self.page = Page::ToolKeys;
            return false;
        }
        self.draft.tool_keys = keys;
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

    fn file_actions(&mut self, ui: &mut egui::Ui, width: f32) {
        let size = egui::vec2(width, ui_style::CONTROL_HEIGHT);
        if ui_style::button(ui, "恢复默认值", false, size).clicked() {
            self.replace_draft(Preferences::default());
            self.reset_invalid = true;
            self.feedback = Some(Ok("已填入默认值，保存后生效。"));
        }
        if ui_style::button(ui, "从文件重新加载", false, size).clicked() {
            self.feedback = None;
            if let Some(settings) = self.read(true) {
                self.replace_draft(settings.clone());
                self.updated = Some(settings);
                self.reset_invalid = false;
                self.feedback = Some(Ok("已从配置文件重新加载。"));
            }
        }
        if ui_style::button(ui, "打开配置文件", false, size).clicked() {
            self.feedback = self
                .file
                .as_ref()
                .map_or_else(
                    || Err("无法找到系统用户配置目录。".to_owned()),
                    |file| open_config(file.path()),
                )
                .err()
                .map(Err);
        }
    }

    fn editor_actions(&mut self, ui: &mut egui::Ui) -> bool {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let save = ui
                .add_enabled_ui(self.file.is_some(), |ui| form_button(ui, "保存设置", true))
                .inner;
            let cancel = form_button(ui, "取消", false);
            cancel || (save && self.save())
        })
        .inner
    }

    /// 返回 true 时关闭模态。加载和保存的结果通过 take_update 交给应用。
    pub fn show(&mut self, ui: &mut egui::Ui, height: f32) -> bool {
        let theme = Theme::light();
        ui.spacing_mut().item_spacing = egui::vec2(theme.spacing.sm, theme.spacing.sm);
        ui.label(egui::RichText::new("设置").heading().strong());
        ui.add_space(theme.spacing.xs);
        ui.separator();
        let normal = ui_style::color(theme.palette.text_muted);
        let error = ui.visuals().error_fg_color;
        let notice = match self.feedback.as_ref() {
            Some(Ok(message)) => Some((*message, normal)),
            Some(Err(message)) => Some((message.as_str(), error)),
            None => self.load_error.as_deref().map(|message| (message, error)),
        }
        .map(|(message, color)| (message.to_owned(), color));
        let used = ui.cursor().top() - ui.min_rect().top();
        let gap = ui.spacing().item_spacing.x;
        let files_width = form_button_width(ui, "从文件重新加载");
        let settings_width = form_button_width(ui, "保存设置") + form_button_width(ui, "取消");
        let split_footer = ui.available_width() < files_width * 3.0 + settings_width + 4.0 * gap;
        let mut footer = ui_style::CONTROL_HEIGHT + theme.spacing.sm * 3.0;
        if split_footer {
            footer += ui_style::CONTROL_HEIGHT + theme.spacing.sm;
        }
        let body_height = (height - used - footer).max(ui_style::CONTROL_HEIGHT);
        let (body, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), body_height),
            egui::Sense::hover(),
        );
        let nav_width = (body.width() * 0.24).clamp(88.0, 132.0);
        let navigation = body.with_max_x(body.left() + nav_width);
        let divider_x = navigation.right() + gap;
        ui.painter().vline(
            divider_x,
            body.y_range(),
            egui::Stroke::new(1.0, ui_style::color(theme.palette.border)),
        );
        let child_at = |ui: &mut egui::Ui, id, rect| {
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
            child.set_clip_rect(child.clip_rect().intersect(rect));
            child
        };
        self.navigation(&mut child_at(ui, "navigation", navigation), body_height);
        self.show_page(
            &mut child_at(ui, "page", body.with_min_x(divider_x + gap)),
            body_height,
            notice,
        );
        ui.separator();
        let files_width = files_width.min(ui_style::column_width(ui, 3));
        if split_footer {
            ui.horizontal(|ui| self.file_actions(ui, files_width));
            return ui.horizontal(|ui| self.editor_actions(ui)).inner;
        }
        ui.horizontal(|ui| {
            self.file_actions(ui, files_width);
            self.editor_actions(ui)
        })
        .inner
    }

    fn navigation(&mut self, ui: &mut egui::Ui, height: f32) {
        let theme = Theme::light();
        egui::ScrollArea::vertical()
            .id_salt("settings_navigation")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme.spacing.xs;
                for (page, name) in [
                    (Page::Canvas, "画布"),
                    (Page::Shapes, "图形"),
                    (Page::Arrows, "箭头"),
                    (Page::Text, "文字与字体"),
                    (Page::ToolKeys, "快捷键"),
                    (Page::Shortcuts, "快捷预设"),
                ] {
                    let size = egui::vec2(ui.available_width(), ui_style::CONTROL_HEIGHT);
                    if ui_style::button(ui, name, self.page == page, size).clicked() {
                        self.page = page;
                    }
                }
            });
    }

    fn show_page(
        &mut self,
        ui: &mut egui::Ui,
        body_height: f32,
        notice: Option<(String, egui::Color32)>,
    ) {
        let theme = Theme::light();
        let width = (ui.available_width() - ui_style::scroll_bar_width(ui.ctx())).max(1.0);
        egui::ScrollArea::vertical()
            .id_salt(("settings_body", self.page as u8))
            .max_height(body_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(width);
                if let Some((message, color)) = notice {
                    ui.add(
                        egui::Label::new(egui::RichText::new(message).small().color(color)).wrap(),
                    );
                    ui.add_space(theme.spacing.xs);
                }
                match self.page {
                    Page::Canvas => {
                        ui_style::section(ui, "画布交互");
                        let canvas = &mut self.draft.canvas;
                        choices(
                            ui,
                            "画笔和橡皮擦卡片位置",
                            &mut canvas.brush_panel_position,
                            [
                                (BrushPanelPosition::Left, "左侧"),
                                (BrushPanelPosition::Right, "右侧"),
                                (BrushPanelPosition::Bottom, "底部"),
                            ],
                        );
                        choices(
                            ui,
                            "网格显示",
                            &mut canvas.show_grid,
                            [(true, "显示"), (false, "隐藏")],
                        );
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
                        number(
                            ui,
                            "粘贴偏移",
                            &mut canvas.paste_offset,
                            PASTE_OFFSET_RANGE,
                            1.0,
                        );
                    }
                    Page::Shapes => {
                        ui_style::section(ui, "外观");
                        let shapes = &mut self.draft.shapes;
                        color(ui, "填充", &mut shapes.fill);
                        color(ui, "描边颜色", &mut shapes.stroke);
                        number(ui, "描边粗细", &mut shapes.stroke_width, STROKE_RANGE, 0.1);
                        number(ui, "圆角半径", &mut shapes.corner_radius, CORNER_RANGE, 1.0);
                        ui.add_space(theme.spacing.xs);
                        ui_style::section(ui, "点击创建时的尺寸");
                        for kind in SHAPE_KINDS {
                            let size = shapes.sizes.size_mut(kind);
                            dimensions(
                                ui,
                                shape_label(kind),
                                size,
                                SHAPE_SIZE_RANGE,
                                kind == ShapeKind::Circle,
                            );
                        }
                    }
                    Page::Arrows => {
                        ui_style::section(ui, "外观");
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
                        ui_style::section(ui, "新建文字");
                        let text = &mut self.draft.text;
                        color(ui, "文字颜色", &mut text.color);
                        number(ui, "参考字号", &mut text.font_size, FONT_RANGE, 1.0);
                        dimensions(ui, "文字框", &mut text.size, TEXT_SIZE_RANGE, false);
                        choices(
                            ui,
                            "水平对齐",
                            &mut text.horizontal,
                            [
                                (HorizontalTextAlign::Left, "左"),
                                (HorizontalTextAlign::Center, "居中"),
                                (HorizontalTextAlign::Right, "右"),
                            ],
                        );
                        choices(
                            ui,
                            "垂直对齐",
                            &mut text.vertical,
                            [
                                (VerticalTextAlign::Top, "上"),
                                (VerticalTextAlign::Center, "居中"),
                                (VerticalTextAlign::Bottom, "下"),
                            ],
                        );
                        row(ui, "默认字体家族", |ui| {
                            ui.add_sized(
                                [ui.available_width(), ui_style::CONTROL_HEIGHT],
                                egui::TextEdit::singleline(&mut self.font_name)
                                    .hint_text("使用内置字体"),
                            );
                        });
                        ui.add_space(theme.spacing.xs);
                        ui_style::section(ui, "字体列表");
                        ui.checkbox(&mut self.customize_fonts, "自定义常用系统字体");
                        if self.customize_fonts {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.common_fonts)
                                    .desired_rows(3)
                                    .desired_width(ui.available_width())
                                    .hint_text("每行一个已安装的字体家族，最多五个"),
                            );
                        }
                    }
                    Page::ToolKeys => {
                        ui_style::section(ui, "工具切换");
                        ui.label(egui::RichText::new("每个工具使用不同的单个字母或数字。").small());
                        for (label, key) in [
                            "选择",
                            "矩形",
                            "圆形",
                            "多边形",
                            "箭头",
                            "文字",
                            "画笔",
                            "橡皮",
                        ]
                        .into_iter()
                        .zip(&mut self.tool_key_fields)
                        {
                            row(ui, label, |ui| {
                                ui.add_sized(
                                    [ui_style::column_width(ui, 2), ui_style::CONTROL_HEIGHT],
                                    egui::TextEdit::singleline(key)
                                        .id(egui::Id::new(("settings_tool_key", label)))
                                        .horizontal_align(egui::Align::Center),
                                );
                            });
                        }
                    }
                    Page::Shortcuts => {
                        let presets = &mut self.draft.shortcuts;
                        preset_list(
                            ui,
                            "快捷字号",
                            &mut presets.font_sizes,
                            24.0,
                            |ui, value| {
                                ui.add_sized(
                                    [96.0, ui_style::CONTROL_HEIGHT],
                                    egui::DragValue::new(value).range(FONT_RANGE),
                                );
                            },
                        );
                        preset_list(
                            ui,
                            "快捷线宽",
                            &mut presets.stroke_widths,
                            1.5,
                            |ui, value| {
                                ui.add_sized(
                                    [96.0, ui_style::CONTROL_HEIGHT],
                                    egui::DragValue::new(value).range(STROKE_RANGE).speed(0.1),
                                );
                            },
                        );
                        preset_list(
                            ui,
                            "快捷色板",
                            &mut presets.colors,
                            [40, 40, 40, 255],
                            |ui, value| {
                                crate::color_picker::swatch(
                                    ui,
                                    "快捷色板",
                                    value,
                                    ui_style::CONTROL_HEIGHT,
                                );
                            },
                        );
                        if form_button(ui, "重置快捷预设", false) {
                            *presets = ShortcutPresets::default();
                        }
                    }
                }
            });
    }
}

fn row(ui: &mut egui::Ui, label: &str, contents: impl FnOnce(&mut egui::Ui)) {
    let label_width = ui.available_width() * 0.38;
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized(
                [label_width, ui_style::CONTROL_HEIGHT],
                egui::Label::new(label).halign(egui::Align::Min).truncate(),
            );
            contents(ui);
        });
    });
}

fn number<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    speed: f64,
) {
    row(ui, label, |ui| {
        ui.add_sized(
            [ui_style::column_width(ui, 2), ui_style::CONTROL_HEIGHT],
            egui::DragValue::new(value).range(range).speed(speed),
        );
    });
}

fn dimensions(
    ui: &mut egui::Ui,
    label: &str,
    size: &mut [f64; 2],
    range: std::ops::RangeInclusive<f64>,
    square: bool,
) {
    row(ui, label, |ui| {
        let field = [ui_style::column_width(ui, 2), ui_style::CONTROL_HEIGHT];
        if square {
            if ui
                .add_sized(
                    field,
                    egui::DragValue::new(&mut size[0])
                        .range(range.clone())
                        .prefix("直径 "),
                )
                .changed()
            {
                size[1] = size[0];
            }
        } else {
            ui.add_sized(
                field,
                egui::DragValue::new(&mut size[0])
                    .range(range.clone())
                    .prefix("宽 "),
            );
            ui.add_sized(
                field,
                egui::DragValue::new(&mut size[1])
                    .range(range)
                    .prefix("高 "),
            );
        }
    });
}

fn color(ui: &mut egui::Ui, label: &str, value: &mut [u8; 4]) {
    row(ui, label, |ui| {
        crate::color_picker::swatch(ui, label, value, ui_style::CONTROL_HEIGHT);
    });
}

fn choices<T: Copy + PartialEq, const N: usize>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    entries: [(T, &str); N],
) {
    row(ui, label, |ui| {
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

fn preset_list<T>(
    ui: &mut egui::Ui,
    title: &str,
    values: &mut Vec<T>,
    initial: T,
    mut field: impl FnMut(&mut egui::Ui, &mut T),
) {
    let count = values.len();
    let mut remove = None;
    let mut move_to = None;
    ui.push_id(title, |ui| {
        ui.horizontal(|ui| {
            ui_style::section(ui, title);
            ui.add_enabled_ui(count < MAX_SHORTCUTS, |ui| {
                if form_button(ui, "添加", false) {
                    values.push(initial);
                }
            });
        });
        for (index, value) in values.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    field(ui, value);
                    ui.add_enabled_ui(index > 0, |ui| {
                        if form_button(ui, "上移", false) {
                            move_to = Some((index, index - 1));
                        }
                    });
                    ui.add_enabled_ui(index + 1 < count, |ui| {
                        if form_button(ui, "下移", false) {
                            move_to = Some((index, index + 1));
                        }
                    });
                    if form_button(ui, "移除", false) {
                        remove = Some(index);
                    }
                });
            });
        }
    });
    if let Some(index) = remove {
        values.remove(index);
    } else if let Some((from, to)) = move_to {
        values.swap(from, to);
    }
    ui.add_space(Theme::light().spacing.sm);
}

fn form_button_width(ui: &egui::Ui, label: &str) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    galley.size().x + 2.0 * ui.spacing().button_padding.x
}

fn form_button(ui: &mut egui::Ui, label: &str, primary: bool) -> bool {
    let width = form_button_width(ui, label);
    ui_style::button(
        ui,
        label,
        primary,
        egui::vec2(width, ui_style::CONTROL_HEIGHT),
    )
    .clicked()
}

fn open_config(path: &std::path::Path) -> Result<(), String> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err("配置路径不是普通文件。".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("配置文件不存在。请先保存设置，再打开配置文件。".into());
        }
        Err(error) => return Err(format!("无法访问配置文件：{error}")),
    }
    #[cfg(target_os = "windows")]
    let mut editor = std::process::Command::new("notepad.exe");
    #[cfg(target_os = "macos")]
    let mut editor = {
        let mut command = std::process::Command::new("open");
        command.arg("-t");
        command
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut editor = std::process::Command::new("xdg-open");
    editor
        .arg(path)
        .spawn()
        .map_err(|error| format!("无法打开配置文件：{error}"))?;
    Ok(())
}
