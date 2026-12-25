use super::{Action, HISTORY, Tool, ToolKeys};
use lineto_engine::Session;

#[derive(Clone, Copy)]
pub(super) struct Shortcut {
    pub(super) key: egui::Key,
    pub(super) modifiers: egui::Modifiers,
    pub(super) text: &'static str,
}

impl Action {
    fn shortcut(self) -> Option<Shortcut> {
        use egui::{Key, Modifiers};
        let (key, modifiers, text) = match self {
            Self::New => (Key::N, Modifiers::COMMAND, "Ctrl+N"),
            Self::Open => (Key::O, Modifiers::COMMAND, "Ctrl+O"),
            Self::Save => (Key::S, Modifiers::COMMAND, "Ctrl+S"),
            Self::SaveAs => (
                Key::S,
                Modifiers::COMMAND.plus(Modifiers::SHIFT),
                "Ctrl+Shift+S",
            ),
            Self::Undo | Self::Redo => {
                return HISTORY
                    .iter()
                    .find(|item| item.entry.action == self)
                    .map(|item| item.shortcut);
            }
            Self::Group => (Key::G, Modifiers::COMMAND, "Ctrl+G"),
            Self::Ungroup => (
                Key::G,
                Modifiers::COMMAND.plus(Modifiers::SHIFT),
                "Ctrl+Shift+G",
            ),
            Self::Delete => (Key::Delete, Modifiers::NONE, "Delete"),
            Self::Commands => (Key::K, Modifiers::COMMAND, "Ctrl+K"),
            _ => return None,
        };
        Some(Shortcut {
            key,
            modifiers,
            text,
        })
    }

    pub fn shortcut_text(self) -> Option<&'static str> {
        self.shortcut().map(|shortcut| shortcut.text)
    }

    pub(super) fn display_shortcut(self, keys: &ToolKeys, tools: &[Tool]) -> Option<&'static str> {
        match self {
            Self::Tool(tool) if tools.contains(&tool) => tool.shortcut_text(keys),
            _ => self.shortcut_text(),
        }
    }

    pub fn shortcut_pressed(self, input: &egui::InputState) -> bool {
        self.shortcut().is_some_and(|shortcut| {
            if shortcut.modifiers.command
                && (!input.modifiers.command
                    || (matches!(
                        self,
                        Self::Save
                            | Self::SaveAs
                            | Self::Undo
                            | Self::Redo
                            | Self::Group
                            | Self::Ungroup
                    ) && input.modifiers.shift != shortcut.modifiers.shift))
            {
                return false;
            }
            input.key_pressed(shortcut.key)
                || (self == Self::Delete && input.key_pressed(egui::Key::Backspace))
        })
    }

    pub fn consume_shortcut(self, input: &mut egui::InputState) -> bool {
        self.shortcut()
            .is_some_and(|shortcut| input.consume_key(shortcut.modifiers, shortcut.key))
    }
}

impl Action {
    pub fn enabled(self, session: &Session, editing: bool) -> bool {
        match self {
            Self::Commands | Self::Help => true,
            Self::Tool(Tool::Vertices) => {
                !editing
                    && matches!(session.selection().ids(), [id] if session.doc().elements().editable_outline(*id).is_some())
            }
            Self::Undo => !editing && session.history().can_undo(),
            Self::Redo => !editing && session.history().can_redo(),
            Self::Delete => {
                !editing
                    && session
                        .selection()
                        .ids()
                        .iter()
                        .any(|id| session.doc().can_delete(*id))
            }
            Self::Group => {
                !editing
                    && session
                        .doc()
                        .elements()
                        .can_group(session.selection().ids())
            }
            Self::Ungroup => {
                !editing
                    && session
                        .doc()
                        .elements()
                        .can_ungroup(session.selection().ids())
            }
            Self::ToggleLock => !editing && Self::lock_targets(session).next().is_some(),
            Self::SaveBlock => !editing && !session.selection().ids().is_empty(),
            Self::InsertImage | Self::Export => cfg!(windows) && !editing,
            Self::RenameObject => !editing && rename_target(session).is_some(),
            // 文件操作可随时执行；原位编辑器打开时先完成/取消更符合预期。
            _ => !editing,
        }
    }

    pub fn lock_targets(session: &Session) -> impl Iterator<Item = &lineto_doc::Element> {
        let elements = session.doc().elements();
        session.selection().ids().iter().filter_map(|&id| {
            elements
                .get(id)
                .filter(|element| elements.is_visible(element) && !elements.has_inherited_lock(id))
        })
    }
}

pub(super) fn rename_target(session: &Session) -> Option<&lineto_doc::Element> {
    let [id] = session.selection().ids() else {
        return None;
    };
    let elements = session.doc().elements();
    elements.get(*id).filter(|e| {
        elements.is_visible(e)
            && !elements.is_locked(*id)
            && matches!(
                e.kind,
                lineto_doc::ElementKind::Frame { .. } | lineto_doc::ElementKind::Shape { .. }
            )
    })
}

pub(super) fn show_help(ui: &mut egui::Ui, tool_keys: &ToolKeys) -> bool {
    use crate::{ui_icons::Icon, ui_style};
    use lineto_doc::ShapeKind;

    let mut close = false;
    ui.horizontal(|ui| {
        ui.heading("操作说明");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = ui_style::icon_button(ui, "workspace_dialog_close", Icon::Close, "关闭", true)
                .clicked();
        });
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .show(ui, |ui| {
            for (icon, label, key) in [
                (
                    Icon::Save,
                    "保存文件",
                    Action::Save.shortcut_text().unwrap_or(""),
                ),
                (
                    Icon::Select,
                    "选择与移动",
                    Tool::Select.shortcut_text(tool_keys).unwrap_or(""),
                ),
                (
                    Icon::Shape(ShapeKind::Rect),
                    "矩形工具",
                    Tool::Place(ShapeKind::Rect)
                        .shortcut_text(tool_keys)
                        .unwrap_or(""),
                ),
                (
                    Icon::Shape(ShapeKind::Ellipse),
                    "圆形工具",
                    Tool::Place(ShapeKind::Ellipse)
                        .shortcut_text(tool_keys)
                        .unwrap_or(""),
                ),
                (
                    Icon::Shape(ShapeKind::Diamond),
                    "多边形工具",
                    Tool::Place(ShapeKind::Diamond)
                        .shortcut_text(tool_keys)
                        .unwrap_or(""),
                ),
                (
                    Icon::Arrow,
                    "箭头",
                    Tool::Connect.shortcut_text(tool_keys).unwrap_or(""),
                ),
                (
                    Icon::Text,
                    "原位文字",
                    Tool::Text.shortcut_text(tool_keys).unwrap_or(""),
                ),
                (
                    Icon::Pen,
                    "画笔",
                    Tool::Pen.shortcut_text(tool_keys).unwrap_or(""),
                ),
                (
                    Icon::Eraser,
                    "橡皮",
                    Tool::Eraser.shortcut_text(tool_keys).unwrap_or(""),
                ),
                (Icon::Font, "完成文字", "Ctrl+Enter"),
                (Icon::Close, "取消草稿", "Escape"),
                (Icon::View, "平移画布", "中键 / 空格拖动"),
                (Icon::ZoomIn, "缩放画布", "滚轮"),
                HISTORY[0].help_row(),
                HISTORY[1].help_row(),
                (
                    Icon::Search,
                    "命令查找",
                    Action::Commands.shortcut_text().unwrap_or(""),
                ),
            ] {
                ui_style::shortcut_row(ui, icon, label, key);
            }
        });
    close
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{LineToIoApp, tests::workspace_frame};

    #[test]
    fn help_shows_save_shortcut_without_warning_after_saving()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.session.execute(lineto_engine::Command::AddShape {
            kind: lineto_doc::ShapeKind::Rect,
            bounds: lineto_geom::Rect::new(300.0, 200.0, 400.0, 300.0),
            style: Default::default(),
        });
        assert!(app.session.has_unsaved_changes());
        let path =
            std::env::temp_dir().join(format!("lineto-saved-help-{}.lto", std::process::id()));
        assert!(app.save_with_picker(&ctx, false, |_, _| Some(path.clone())));
        assert!(!app.session.has_unsaved_changes());
        assert_eq!(lineto_io::open(&path)?.elements().len(), 1);

        app.execute_action(&ctx, Action::Help);
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        assert!(app.dialogs.is_open());
        let output = workspace_frame(&ctx, &mut app, vec![]);
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.text())
                } else {
                    None
                }
            })
            .collect();
        assert!(labels.contains(&"操作说明"));
        assert!(labels.contains(&"保存文件") && labels.contains(&"Ctrl+S"));
        assert!(
            !labels
                .iter()
                .any(|text| text.contains("绘图尚未保存到文件"))
        );
        output.drop_without_applying_deltas();
        std::fs::remove_file(path)?;
        Ok(())
    }
}
