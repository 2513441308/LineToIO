use super::LineToIoApp;
use lineto_engine::Session;

pub type SessionBridge = Box<dyn FnMut(&mut Session, bool)>;

impl LineToIoApp {
    pub fn set_session_bridge(&mut self, bridge: SessionBridge) {
        self.session_bridge = Some(bridge);
    }

    pub(super) fn tick_session_bridge(&mut self, ctx: &egui::Context) {
        let document_modal = self.document_modal_open();
        if let Some(bridge) = &mut self.session_bridge {
            let busy = self.dialogs.is_open()
                || document_modal
                || self.style_editor.preview().is_some()
                || self.style_editor.tool_draft().is_some()
                || self.canvas.text_editor.is_open()
                || self.canvas.has_smart_pen_draft()
                || ctx.input(|i| i.pointer.any_down());
            bridge(&mut self.session, busy);
        }
    }
}
