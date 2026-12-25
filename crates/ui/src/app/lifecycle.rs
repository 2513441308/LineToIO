use super::*;

impl eframe::App for LineToIoApp {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_storage(ctx);
        self.tick_session_bridge(ctx);
        if !self.close_confirmed && ctx.input(|i| i.viewport().close_requested()) {
            let op = lineto_log::next_op();
            if self.disk.writing()
                || self.disk.needs_cleanup()
                || self.session.has_unsaved_changes()
                || self.canvas.text_editor.is_open()
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.request_document_change(ctx, op, DocumentChange::Close);
                ctx.request_repaint();
            } else {
                self.close_confirmed = true;
                self.log_document_change(
                    DocumentChange::Close.event(),
                    op,
                    "requested",
                    "close_requested",
                );
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.ensure_fonts(ui.ctx());
        self.tint_titlebar(frame);
        self.show_contents(ui);
        self.update_web_preview(ui.ctx(), frame);
    }
}
