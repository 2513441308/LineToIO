use super::{Action, HISTORY, Tool, ToolKeys};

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
