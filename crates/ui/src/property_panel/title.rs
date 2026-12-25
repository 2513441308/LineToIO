use super::*;

#[derive(Clone)]
struct TitleDraft {
    target: (u64, ElementId),
    name: String,
    focus: bool,
    composing: bool,
}

pub(crate) fn rename_edit_id() -> egui::Id {
    egui::Id::new("property_title_rename")
}

pub(crate) fn begin_title_rename(ctx: &egui::Context, target: (u64, ElementId), title: &str) {
    ctx.data_mut(|data| {
        data.insert_temp(
            rename_edit_id(),
            TitleDraft {
                target,
                name: title.to_owned(),
                focus: true,
                composing: false,
            },
        )
    });
    ctx.request_repaint();
}

pub(crate) fn cancel_other_title_rename(ctx: &egui::Context, target: Option<(u64, ElementId)>) {
    let stale = ctx
        .data(|data| data.get_temp::<TitleDraft>(rename_edit_id()))
        .is_some_and(|draft| Some(draft.target) != target);
    if stale {
        ctx.data_mut(|data| data.remove::<TitleDraft>(rename_edit_id()));
        ctx.memory_mut(|memory| memory.surrender_focus(rename_edit_id()));
    }
}

pub(crate) fn take_title_rename(ctx: &egui::Context) -> Option<(ElementId, String)> {
    ctx.data_mut(|data| {
        let id = rename_edit_id();
        let rename = data.get_temp::<(ElementId, String)>(id);
        data.remove::<(ElementId, String)>(id);
        rename
    })
}

fn edit_title(
    ui: &mut egui::Ui,
    rect: Rect,
    target: Option<(u64, ElementId)>,
    theme: &Theme,
) -> bool {
    let id = rename_edit_id();
    let Some(mut draft) = ui
        .ctx()
        .data(|data| data.get_temp::<TitleDraft>(id))
        .filter(|draft| Some(draft.target) == target)
    else {
        return false;
    };
    let composing = ui.input(|input| {
        let mut seen = draft.composing;
        for event in &input.events {
            match event {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    draft.composing = !text.is_empty();
                    seen |= draft.composing;
                }
                egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                    draft.composing = false;
                    seen = true;
                }
                _ => {}
            }
        }
        seen
    });
    if draft.focus {
        ui.memory_mut(|memory| memory.request_focus(id));
        draft.focus = false;
    }
    let focused = ui.memory(|memory| memory.has_focus(id));
    let cancel =
        focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let save = focused
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
        && !composing;
    let response = ui.place(
        rect,
        egui::TextEdit::singleline(&mut draft.name)
            .id(id)
            .font(ui_style::font(ui.ctx(), theme.typography.ui_large))
            .desired_width(rect.width())
            .char_limit(120)
            .return_key(None),
    );
    let save = save && !draft.name.trim().is_empty();
    if save || cancel || !response.has_focus() {
        ui.ctx().data_mut(|data| {
            data.remove::<TitleDraft>(id);
            if save {
                data.insert_temp(id, (draft.target.1, draft.name));
            }
        });
        response.surrender_focus();
        ui.ctx().request_repaint();
    } else {
        ui.ctx().data_mut(|data| data.insert_temp(id, draft));
    }
    true
}

pub(super) fn show_title(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    title: &str,
    rename: Option<(u64, ElementId)>,
    theme: &Theme,
) -> Option<egui::Response> {
    if edit_title(ui, rect, rename, theme) {
        return None;
    }
    let color = ui_style::color(theme.palette.on_surface);
    let galley = ui.painter().layout(
        title.to_owned(),
        ui_style::font(ui.ctx(), theme.typography.ui_large),
        color,
        f32::INFINITY,
    );
    let show_handle = rect.width() >= galley.size().x + 24.0;
    let clipped = rect.width() < galley.size().x;
    let title_rect = if show_handle {
        rect.with_max_x(rect.right() - 24.0)
    } else {
        rect
    };
    ui.painter().with_clip_rect(title_rect).galley(
        title_rect.left_center() - vec2(0.0, galley.size().y / 2.0),
        galley,
        color,
    );
    if show_handle {
        let handle = rect.right_center() - vec2(8.0, 0.0);
        let stroke = egui::Stroke::new(1.0, ui_style::color(theme.palette.text_muted));
        for y in [-2.0, 2.0] {
            ui.painter()
                .hline(handle.x - 5.0..=handle.x + 5.0, handle.y + y, stroke);
        }
    }
    Some(title_interaction(ui, rect, id, title, clipped, rename))
}

fn title_interaction(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    title: &str,
    clipped: bool,
    rename: Option<(u64, ElementId)>,
) -> egui::Response {
    let mut response = ui.interact(
        rect,
        id,
        if rename.is_some() {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::drag()
        },
    );
    if let Some(target) = rename {
        if response.double_clicked() {
            begin_title_rename(ui.ctx(), target, title);
        }
        response = response.on_hover_text(format!("{title}\n双击重命名，按住可拖动卡片"));
    } else if clipped {
        response = response.on_hover_text(title);
    }
    let cursor = if response.dragged() {
        CursorIcon::Grabbing
    } else if rename.is_some() {
        CursorIcon::PointingHand
    } else {
        CursorIcon::Grab
    };
    response.on_hover_and_drag_cursor(cursor)
}
