//! 主菜单和视图子菜单独立成卡；按内容测量，不固定空白区域。
use super::workspace_dialogs::Action;
use crate::{ui_icons::Icon, ui_style};

const FILES: &[(Action, Icon, &str)] = &[
    (Action::New, Icon::File, "新建画布"),
    (Action::Open, Icon::Open, "打开…"),
    (Action::Save, Icon::Save, "保存"),
    (Action::SaveAs, Icon::Save, "另存为…"),
    (Action::SaveBlock, Icon::Save, "保存为块…"),
    (Action::BlockLibrary, Icon::Open, "块库…"),
    #[cfg(windows)]
    (Action::Export, Icon::Image, "导出图像…"),
    (Action::InsertImage, Icon::Image, "插入图像…"),
    (
        Action::Tool(crate::toolbar::Tool::Frame),
        Icon::Frame,
        "画框工具",
    ),
    (
        Action::Tool(crate::toolbar::Tool::Fill),
        Icon::Fill,
        "区域填色",
    ),
    (Action::ImportMermaid, Icon::Flowchart, "导入 Mermaid…"),
    (Action::EmbedWebpage, Icon::Webpage, "放置网页"),
];

const VIEW: [(Icon, &str, Option<&str>); 3] = [
    (Icon::ZoomIn, "放大", None),
    (Icon::ZoomOut, "缩小", None),
    (Icon::Reset, "重置视图", None),
];
fn content_width(ctx: &egui::Context, entries: &[(Icon, &str, Option<&str>)]) -> f32 {
    let t = lineto_theme::Theme::light().typography;
    let body = ui_style::font(ctx, t.ui_size);
    let shortcut = ui_style::font(ctx, t.ui_small);
    let width = ctx.fonts_mut(|fonts| {
        entries
            .iter()
            .map(|(_, label, key)| {
                let measure = |fonts: &mut egui::epaint::text::FontsView<'_>,
                               text: &str,
                               font: egui::FontId| {
                    fonts
                        .layout_no_wrap(text.into(), font, egui::Color32::WHITE)
                        .size()
                        .x
                };
                52.0 + measure(fonts, label, body.clone())
                    + key.map_or(0.0, |k| 16.0 + measure(fonts, k, shortcut.clone()))
            })
            .fold(0.0, f32::max)
    });
    width.ceil().clamp(
        156.0,
        (ctx.content_rect().width() * 0.42).clamp(156.0, 280.0),
    )
}
fn rows(ui: &mut egui::Ui, width: f32, below: f32, show: impl FnOnce(&mut egui::Ui)) {
    ui.set_width(width);
    let max_height = below.max(ui_style::CONTROL_HEIGHT);
    // Popup areas start with a default height. Expand the available rect to the actual
    // remaining viewport height before ScrollArea clamps to its parent.
    ui.set_max_height(max_height);
    egui::ScrollArea::vertical()
        .max_height(max_height)
        .show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            show(ui);
        });
}
#[derive(Default)]
pub(super) struct MainMenu;
impl MainMenu {
    pub fn show(
        &mut self,
        response: &egui::Response,
        session: &lineto_engine::Session,
        editing: bool,
    ) -> Option<Action> {
        let mut action = None;
        let search = (Icon::Search, "命令查找", Action::Commands.shortcut_text());
        let view = (Icon::View, "视图", Some("›"));
        let help = (Icon::Help, "操作说明", None);
        let settings = (Icon::Settings, "设置", None);
        let root: Vec<_> = FILES
            .iter()
            .map(|(action, icon, label)| (*icon, *label, action.shortcut_text()))
            .chain([search, view, help, settings])
            .collect();
        let screen = response.ctx.content_rect();
        let menu_frame = ui_style::menu_frame();
        let gap = lineto_theme::Theme::light().spacing.md;
        let margin = menu_frame.total_margin();
        let remaining = screen.bottom() - response.rect.bottom() - gap - margin.top - margin.bottom;
        egui::Popup::menu(response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(menu_frame)
            .style(ui_style::main_menu_style)
            .gap(gap)
            .show(|ui| {
                rows(ui, content_width(ui.ctx(), &root), remaining, |ui| {
                    // 主菜单只有当前已实现的命令；标签与快捷键同源，不在两处各写一份。
                    for &(value, icon, label) in FILES {
                        let enabled = value.enabled(session, editing);
                        if ui_style::main_menu_item(ui, icon, label, value.shortcut_text(), enabled)
                            .clicked()
                        {
                            action = Some(value);
                        }
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    if ui_style::main_menu_item(ui, search.0, search.1, search.2, true).clicked() {
                        action = Some(Action::Commands);
                    }
                    let mut view = ui_style::main_menu_item(ui, view.0, view.1, view.2, true);
                    // 子菜单以该行的交互范围为锚点，向两侧补齐滚动区占用的间距。
                    view.interact_rect = view.interact_rect.expand2(egui::vec2(gap / 2.0, 0.0));
                    egui::containers::menu::SubMenu::new().show(ui, &view, |ui| {
                        rows(
                            ui,
                            content_width(ui.ctx(), &VIEW),
                            screen.height() - margin.top - margin.bottom,
                            |ui| {
                                for ((icon, label, key), value) in VIEW.into_iter().zip([
                                    Action::ZoomIn,
                                    Action::ZoomOut,
                                    Action::ResetView,
                                ]) {
                                    if ui_style::main_menu_item(ui, icon, label, key, !editing)
                                        .clicked()
                                    {
                                        action = Some(value);
                                        ui.close();
                                    }
                                }
                            },
                        );
                    });
                    if ui_style::main_menu_item(ui, help.0, help.1, help.2, true).clicked() {
                        action = Some(Action::Help);
                    }
                    if ui_style::main_menu_item(ui, settings.0, settings.1, settings.2, !editing)
                        .clicked()
                    {
                        action = Some(Action::Settings);
                    }
                });
                if action.is_some() {
                    ui.close();
                }
            });
        action
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{
        LineToIoApp,
        tests::{workspace_click, workspace_frame, workspace_label},
    };
    #[test]
    fn compact_menu_has_even_icon_rows_and_no_history_actions() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
        let mut out = workspace_frame(&ctx, &mut app, vec![]);
        out.textures_delta.clear();
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos)),
                _ => None,
            })
            .collect();
        assert!(
            !labels.iter().any(|(s, _)| s == "撤销" || s == "重做"),
            "历史应移到左下而非继续占主菜单"
        );
        let search_text = labels
            .iter()
            .find(|(s, _)| s == "命令查找")
            .map(|(_, p)| *p);
        assert!(search_text.is_some_and(|text|out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Circle(circle) if (circle.radius-4.5).abs()<0.01&&(circle.center.x-(text.x-21.5)).abs()<1.0))),"每行应有与名称对齐的真实图标，不能只有占位空白");
        out.drop_without_applying_deltas();
        let search = workspace_label(&ctx, &mut app, "命令查找");
        let view = workspace_label(&ctx, &mut app, "视图");
        let help = workspace_label(&ctx, &mut app, "操作说明");
        assert!((view.y - search.y - 32.0).abs() < 1.0);
        assert!((help.y - view.y - 32.0).abs() < 1.0);
        assert!((search.x - view.x).abs() < 40.0);
    }
    #[test]
    fn history_controls_are_bottom_left_and_follow_document_history() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        let undo = ctx.read_response(egui::Id::new("workspace_undo"));
        assert!(undo.is_some(), "左下必须有真实撤销按钮");
        assert!(
            undo.is_some_and(|r| !r.enabled() && r.rect.center().y > 650.0 && r.rect.max.x < 350.0)
        );
        app.session.execute(lineto_engine::Command::AddShape {
            kind: lineto_doc::ShapeKind::Rect,
            bounds: lineto_geom::Rect::new(350.0, 200.0, 500.0, 300.0),
            style: lineto_doc::Style::default(),
        });
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        let pos = ctx
            .read_response(egui::Id::new("workspace_undo"))
            .map(|r| r.rect.center())
            .unwrap_or(egui::pos2(-100.0, -100.0));
        workspace_click(&ctx, &mut app, pos);
        assert!(app.session.doc().is_empty());
        // read_response 在帧外可能读到上个输入 pass；先让新启用态进入下一次交互。
        for _ in 0..2 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        let redo = ctx.read_response(egui::Id::new("workspace_redo"));
        assert!(
            redo.as_ref().is_some_and(|r| r.enabled()),
            "can_redo={} editing={} modal={} response={:?}",
            app.session.history().can_redo(),
            app.canvas.text_editor.is_open(),
            app.dialogs.is_open(),
            redo.as_ref().map(|r| (r.enabled(), r.rect))
        );
        workspace_click(
            &ctx,
            &mut app,
            redo.map(|r| r.rect.center())
                .unwrap_or(egui::pos2(-100.0, -100.0)),
        );
        assert!(!app.session.doc().is_empty());
    }
    #[test]
    fn command_search_filters_and_executes_without_canvas_side_effects() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
        let p = workspace_label(&ctx, &mut app, "命令查找");
        workspace_click(&ctx, &mut app, p);
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![egui::Event::Text("放大".into())])
            .drop_without_applying_deltas();
        let mut out = workspace_frame(&ctx, &mut app, vec![]);
        out.textures_delta.clear();
        assert!(
            out.shapes
                .iter()
                .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="放大画布"))
        );
        assert!(
            !out.shapes
                .iter()
                .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="矩形工具"))
        );
        out.drop_without_applying_deltas();
        let before = app.canvas.zoom;
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        )
        .drop_without_applying_deltas();
        assert!(!app.dialogs.is_open(), "Enter 执行应关闭搜索模态");
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        assert!(app.canvas.zoom > before);
        assert!(app.session.doc().is_empty());
    }
    #[test]
    fn main_menu_cards_are_white_with_gold_ink_and_clear_gaps() {
        use crate::app::tests::painted_shapes;

        fn card(out: &egui::FullOutput, label: &str) -> Option<egui::Rect> {
            let shapes = painted_shapes(out);
            let text = shapes.iter().find_map(|shape| match shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t),
                _ => None,
            })?;
            let [r, g, b, _] = text.fallback_color.to_srgba_unmultiplied();
            assert!(
                r > g && g > b.saturating_add(50),
                "{label} 应使用金黄色，而非普通灰黑色"
            );
            shapes.iter().find_map(|shape| match shape {
                egui::Shape::Rect(r)
                    if r.rect.width() > 150.0
                        && r.corner_radius.nw == 12
                        && r.rect.contains(text.pos)
                        && r.fill.a() > 50 =>
                {
                    let [r8, g, b, _] = r.fill.to_srgba_unmultiplied();
                    assert!(
                        r8 >= 250 && g >= 250 && b >= 250,
                        "{label} 所在卡片必须是白底"
                    );
                    let [r8, g, b, a] = r.stroke.color.to_srgba_unmultiplied();
                    assert_eq!(r.stroke.width, 1.0);
                    assert!(
                        a > 50
                            && r8.abs_diff(g) <= 2
                            && r8.abs_diff(b) <= 2
                            && (195..=230).contains(&r8),
                        "白底卡片必须有浅灰细边框"
                    );
                    Some(r.rect)
                }
                _ => None,
            })
        }

        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
        let mut out = workspace_frame(&ctx, &mut app, vec![]);
        out.textures_delta.clear();
        let main = card(&out, "命令查找");
        assert!(
            main.is_some_and(|r| r.min.y >= 65.0),
            "菜单卡不能贴住按钮：{main:?}"
        );
        out.drop_without_applying_deltas();

        let view = workspace_label(&ctx, &mut app, "视图");
        workspace_click(&ctx, &mut app, view);
        let mut out = workspace_frame(&ctx, &mut app, vec![]);
        out.textures_delta.clear();
        let side = card(&out, "放大");
        assert!(
            main.zip(side)
                .is_some_and(|(main, child)| child.min.x - main.max.x >= 6.0),
            "子菜单也必须与主卡片分离：{main:?} / {side:?}"
        );
        out.drop_without_applying_deltas();
    }
}
