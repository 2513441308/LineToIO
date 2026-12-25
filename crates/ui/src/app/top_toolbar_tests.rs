use super::super::tests::{
    app_key, app_temp_save_path, painted_shapes, workspace_click, workspace_frame, workspace_label,
};
use super::*;

#[test]
fn tool_entries_cancel_pending_image_before_the_next_canvas_click() -> Result<(), String> {
    use lineto_doc::{ElementKind, ShapeKind};
    let image = lineto_io::raster::from_bytes(include_bytes!("../../../../assets/icon.png"))?;
    let rectangle = Tool::Place(ShapeKind::Rect);
    let rounded = Tool::Place(ShapeKind::RoundedRect);
    for (button, variant, key, expected) in [
        (Some(Tool::Select), None, None, Tool::Select),
        (Some(rectangle), None, None, rectangle),
        (Some(Tool::Connect), None, None, Tool::Connect),
        (Some(Tool::Text), None, None, Tool::Text),
        (Some(Tool::Pen), None, None, Tool::Pen),
        (Some(Tool::Eraser), None, None, Tool::Eraser),
        (Some(rectangle), Some("圆角矩形"), None, rounded),
        (Some(Tool::Connect), Some("双头箭头"), None, Tool::Connect),
        (Some(Tool::Pen), Some("智能画笔"), None, Tool::SmartPen),
        (None, None, Some(Tool::Select), Tool::Select),
        (None, None, Some(rectangle), rectangle),
        (None, Some("圆角矩形工具"), None, rounded),
    ] {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.ensure_fonts(&ctx);
        for _ in 0..4 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        app.canvas.begin_image_placement(image.clone());
        if let Some(tool) = button {
            let shortcut = tool
                .shortcut_text(&app.preferences.tool_keys)
                .ok_or("缺少快捷键")?;
            let point = workspace_label(&ctx, &mut app, shortcut) - vec2(10.0, 10.0);
            if let Some(label) = variant {
                for pressed in [true, false] {
                    workspace_frame(
                        &ctx,
                        &mut app,
                        vec![
                            egui::Event::PointerMoved(point),
                            egui::Event::PointerButton {
                                pos: point,
                                button: egui::PointerButton::Secondary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    )
                    .drop_without_applying_deltas();
                }
                let row = workspace_label(&ctx, &mut app, label);
                workspace_click(&ctx, &mut app, row);
            } else {
                workspace_click(&ctx, &mut app, point);
            }
        } else if let Some(tool) = key {
            let key = tool
                .shortcut(&app.preferences.tool_keys)
                .ok_or("缺少快捷键")?;
            let events = super::super::tests::app_key(egui::Modifiers::NONE, key);
            workspace_frame(&ctx, &mut app, events).drop_without_applying_deltas();
        } else if let Some(label) = variant {
            app.execute_action(&ctx, Action::Commands);
            for _ in 0..3 {
                workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
            }
            workspace_frame(&ctx, &mut app, vec![egui::Event::Text("圆角矩形".into())])
                .drop_without_applying_deltas();
            let row = workspace_label(&ctx, &mut app, label);
            workspace_click(&ctx, &mut app, row);
        }
        assert_eq!(
            app.toolbar.active, expected,
            "{button:?} {variant:?} {key:?}"
        );
        if variant == Some("双头箭头") {
            assert_eq!(
                app.tool_styles.get(Tool::Connect).arrow_head,
                lineto_doc::ArrowHead::Both
            );
        }
        workspace_click(&ctx, &mut app, pos2(720.0, 450.0));
        assert!(
            !app.session
                .doc()
                .elements()
                .iter()
                .any(|e| matches!(e.kind, ElementKind::Image { .. })),
            "{button:?} {variant:?} {key:?} 仍插入了图片"
        );
    }
    Ok(())
}

#[test]
fn toolbar_settings_save_reorder_hide_and_move_tools_across_the_hub()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::app::SettingsEditor;
    use lineto_io::settings::ToolbarLayout;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("toolbar-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("settings.toml");
    std::fs::write(&path, "[canvas]\ngrid_spacing = 32\n")?;
    let open = || {
        let (editor, settings) = SettingsEditor::load(Some(path.clone()));
        LineToIoApp::with_settings(editor, settings)
    };
    let ctx = egui::Context::default();
    let mut app = open();
    assert_eq!(app.preferences.toolbar, ToolbarLayout::default());
    app.ensure_fonts(&ctx);
    app.execute_action(&ctx, Action::Settings);
    let click = |app: &mut LineToIoApp, label| {
        let pos = workspace_label(&ctx, app, label);
        workspace_click(&ctx, app, pos);
    };
    let row_action = |app: &mut LineToIoApp, name, button| -> Result<(), String> {
        let row_y = workspace_label(&ctx, app, name).y;
        let output = workspace_frame(&ctx, app, vec![]);
        let point = output.shapes.iter().find_map(|item| {
            let egui::Shape::Text(text) = &item.shape else {
                return None;
            };
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            (text.galley.text() == button
                && (rect.center().y - row_y).abs() < 6.0
                && item.clip_rect.contains_rect(rect))
            .then_some(rect.center())
        });
        output.drop_without_applying_deltas();
        workspace_click(
            &ctx,
            app,
            point.ok_or_else(|| format!("未找到 {name} 的 {button}"))?,
        );
        Ok(())
    };
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    click(&mut app, "工具栏");
    click(&mut app, "未显示");
    row_action(&mut app, "区域填色", "加到左侧")?;
    click(&mut app, "左侧");
    row_action(&mut app, "区域填色", "前移")?;
    row_action(&mut app, "锁定／解锁", "隐藏")?;
    click(&mut app, "右侧");
    row_action(&mut app, "橡皮", "移到左侧")?;
    assert_eq!(app.preferences.toolbar, ToolbarLayout::default());
    click(&mut app, "保存设置");
    use ToolbarItem::*;
    let saved = ToolbarLayout {
        left: vec![Select, Rectangle, Circle, Fill, Polygon, Eraser],
        right: vec![Arrow, Text, Pen],
    };
    assert_eq!(app.preferences.toolbar, saved);
    let mut reopened = open();
    assert_eq!(reopened.preferences.toolbar, saved);
    assert_eq!(reopened.preferences.canvas.grid_spacing, 32.0);
    let ctx = egui::Context::default();
    reopened.ensure_fonts(&ctx);
    reopened.execute_action(&ctx, Action::Settings);
    for _ in 0..3 {
        workspace_frame(&ctx, &mut reopened, vec![]).drop_without_applying_deltas();
    }
    let click = |app: &mut LineToIoApp, label| {
        let pos = workspace_label(&ctx, app, label);
        workspace_click(&ctx, app, pos);
    };
    click(&mut reopened, "工具栏");
    click(&mut reopened, "恢复工具栏默认");
    click(&mut reopened, "保存设置");
    assert_eq!(open().preferences.toolbar, ToolbarLayout::default());
    assert_eq!(open().preferences.canvas.grid_spacing, 32.0);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn toolbar_renders_saved_tools_and_supports_hub_only_layout() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.preferences.toolbar.left = vec![ToolbarItem::Fill];
    app.preferences.toolbar.right.clear();
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let controls = app.canvas.controls;
    let fill = pos2(
        controls.tools_hub.left() - HUB_GAP - TOOL_BUTTON_SIZE / 2.0,
        controls.tools_hub.center().y,
    );
    workspace_click(&ctx, &mut app, fill);
    assert_eq!(app.toolbar.active, Tool::Fill);
    app.preferences.toolbar.left.clear();
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    assert_eq!(app.canvas.controls.tools, Rect::NOTHING);
    assert_eq!(
        app.canvas.controls.tools_hub.size(),
        Vec2::splat(HUB_DIAMETER)
    );
}

#[test]
fn toolbar_hub_stays_round_and_centered_when_retracting_and_reopening() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 400.0));
    let mut time = 0.0;
    let mut frame = |app: &mut LineToIoApp, events| {
        time += 1.0 / 60.0;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |_| {
                app.top_toolbar(&ctx, screen);
            },
        );
        let bounds = ctx
            .data(|data| data.get_temp::<Rect>(egui::Id::new("top_tools_rect")))
            .unwrap_or(Rect::NOTHING);
        if time > 0.04 {
            let painted = painted_shapes(&out);
            let hub = painted
                .iter()
                .find_map(|s| match s {
                    egui::Shape::Rect(r) if r.corner_radius.nw >= 39 && r.stroke.width == 1.0 => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .unwrap_or(Rect::NOTHING);
            assert_eq!(
                hub.center(),
                egui::pos2(screen.center().x, bounds.center().y)
            );
            assert!(hub.width() >= 78.0 && hub.size().x == hub.size().y);
            let rails = painted
                .into_iter()
                .filter(|s| {
                    matches!(s,
                egui::Shape::Rect(r) if r.stroke.width == 1.0 && r.fill == Color32::WHITE
                    && r.rect.height() >= 48.0 && r.rect.height() <= 50.0)
                })
                .count();
            assert!(rails <= 1, "两翼共用一条栏身");
            if bounds.width() > 80.0 {
                assert_eq!(rails, 1);
            }
        }
        let gear = painted_shapes(&out).iter().any(|shape| {
            matches!(shape, egui::Shape::Circle(r) if r.radius == 31.0 && r.stroke.width == 1.5)
        });
        out.drop_without_applying_deltas();
        (bounds, gear)
    };
    let mut expanded = Rect::NOTHING;
    (0..3).for_each(|_| expanded = frame(&mut app, vec![]).0);
    assert!(expanded.width() > 400.0 && screen.contains_rect(expanded));
    let center = egui::pos2(screen.center().x, expanded.center().y);
    let out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |_| {
            app.top_toolbar(&ctx, screen);
        },
    );
    assert!(
        painted_shapes(&out).iter().any(|shape| {
            matches!(shape, egui::Shape::LineSegment { points: [left, right], .. }
            if (right.x - left.x - 21.0).abs() < 0.1
            && (left.y - center.y).abs() < 0.1
            && (left.x.midpoint(right.x) - center.x - 64.0).abs() < 0.1)
        }),
        "箭头应紧接圆球右侧，不能有额外的空槽"
    );
    out.drop_without_applying_deltas();
    let hit = center - egui::vec2(0.0, 32.0);
    let click = |pressed| {
        vec![
            egui::Event::PointerMoved(hit),
            egui::Event::PointerButton {
                pos: hit,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    frame(&mut app, click(true));
    frame(&mut app, click(false));
    assert!(!app.toolbar_expanded);
    let (moving, gear) = (0..6).fold((expanded, false), |_, _| frame(&mut app, vec![]));
    assert!(moving.width() < expanded.width() && moving.width() > 80.0);
    assert!(gear, "收起时应画出转动的齿轮");
    let mut collapsed = moving;
    (0..30).for_each(|_| collapsed = frame(&mut app, vec![]).0);
    assert!(!frame(&mut app, vec![]).1);
    assert_eq!(collapsed.size(), egui::Vec2::splat(80.0));
    assert_eq!(collapsed.center(), center);
    assert!(!collapsed.contains(egui::pos2(expanded.left() + 25.0, center.y)));
    frame(&mut app, click(true));
    frame(&mut app, click(false));
    assert!(app.toolbar_expanded);
    let mut reopened = collapsed;
    assert!(
        (0..6).any(|_| frame(&mut app, vec![]).1),
        "展开时应画出齿轮"
    );
    (0..35).for_each(|_| reopened = frame(&mut app, vec![]).0);
    assert_eq!(reopened, expanded);
}

#[test]
fn toolbar_new_tools_fit_or_scroll_independently_and_stay_clickable() -> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let extra = ToolSlot::Button(Tool::Frame, ToolbarIcon::Menu, "测试工具");
    let base_left = wing_slots(&app.preferences.toolbar.left);
    let base_right = wing_slots(&app.preferences.toolbar.right);
    let mut left = base_left.clone();
    let mut right = base_right.clone();
    left.push(extra);
    right.push(extra);
    let mut time = 0.0;
    let mut frame = |app: &mut LineToIoApp, width, slots, events| {
        time += 1.0 / 30.0;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 400.0));
        let (mut rail, mut hub, mut menu) = (Rect::NOTHING, Rect::NOTHING, Rect::NOTHING);
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |_| {
                menu = app.menu_button(&ctx, screen);
                (rail, hub) = app.top_toolbar_with_tools(&ctx, screen, menu, slots);
            },
        );
        assert_eq!(hub.center().x, screen.center().x);
        if rail.is_positive() {
            assert!(screen.contains_rect(rail) && rail.left() > menu.right());
        }
        let mut extras = [None; 2];
        let mut arrow = None;
        for item in &output.shapes {
            if let egui::Shape::LineSegment { points: [a, b], .. } = &item.shape {
                let point = a.lerp(*b, 0.5);
                if !item.clip_rect.contains(point)
                    || (point.y - hub.center().y).abs() > 0.1
                    || hub.contains(point)
                    || menu.contains(point)
                {
                    continue;
                }
                let length = b.x - a.x;
                if (length - 16.0).abs() < 0.1 {
                    extras[usize::from(point.x > hub.center().x)] = Some(point);
                }
                if (length - 21.0).abs() < 0.1 {
                    arrow = Some(point);
                }
            }
        }
        output.drop_without_applying_deltas();
        (rail, hub, extras, arrow)
    };
    let tools = [left.as_slice(), right.as_slice()];
    let (base, ..) = frame(&mut app, 1100.0, [&base_left, &base_right], vec![]);
    let (wide, _, wide_icons, _) = frame(&mut app, 1100.0, tools, vec![]);
    assert_eq!(base.left() - wide.left(), TOOL_BUTTON_SIZE + TOOL_GAP);
    assert_eq!(wide.right() - base.right(), TOOL_BUTTON_SIZE + TOOL_GAP);
    assert!(wide_icons.iter().all(Option::is_some));
    assert_eq!(frame(&mut app, 1100.0, tools, vec![]).2, wide_icons);

    // 640 是桌面最小宽度。进一步缩小测试区域，覆盖两侧同时溢出的情况。
    let at_minimum = frame(&mut app, 640.0, tools, vec![]);
    for _ in 0..40 {
        frame(&mut app, 640.0, tools, vec![]);
    }
    let at_minimum_later = frame(&mut app, 640.0, tools, vec![]);
    assert!(at_minimum.2[0].is_none() && at_minimum_later.2[0].is_some());
    assert!(at_minimum.2[1].is_some());
    assert_eq!(at_minimum.2[1], at_minimum_later.2[1]);

    frame(&mut app, 1100.0, tools, vec![]);
    for _ in 0..54 {
        frame(&mut app, 480.0, tools, vec![]);
    }
    let (_, hub, before, _) = frame(&mut app, 480.0, tools, vec![]);
    let (_, _, after, arrow) = frame(&mut app, 480.0, tools, vec![]);
    for (before, after) in before.into_iter().zip(after) {
        let (before, after) = before.zip(after).ok_or("滚动时新增工具应进入可视区")?;
        assert!(after.x > before.x, "溢出的工具从左向右移动");
    }
    let pointer = |pos, button, pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let primary = egui::PointerButton::Primary;
    let secondary = egui::PointerButton::Secondary;
    let arrow = arrow.ok_or("滚动中的箭头应位于可视区")?;
    let (_, _, paused, _) = frame(
        &mut app,
        480.0,
        tools,
        vec![egui::Event::PointerMoved(arrow)],
    );
    let (_, _, next, _) = frame(&mut app, 480.0, tools, vec![]);
    assert_eq!(paused[1], next[1], "悬停中的右翼暂停");
    let (before, after) = paused[0].zip(next[0]).ok_or("左翼的新增工具应仍在可视区")?;
    assert!(after.x > before.x, "左翼继续移动");
    for pressed in [true, false] {
        frame(&mut app, 480.0, tools, pointer(arrow, secondary, pressed));
    }
    assert!(
        egui::Popup::is_any_open(&ctx),
        "滚动中的箭头仍可打开右键菜单"
    );
    let open = frame(&mut app, 480.0, tools, vec![egui::Event::PointerGone]);
    assert_eq!(open.2[1], paused[1], "移入弹出菜单时工具保持位置");
    egui::Popup::close_all(&ctx);

    let hit = hub.center() - vec2(0.0, 32.0);
    for pressed in [true, false] {
        frame(&mut app, 480.0, tools, pointer(hit, primary, pressed));
    }
    for _ in 0..15 {
        frame(&mut app, 480.0, tools, vec![]);
    }
    assert!(!app.toolbar_expanded);
    assert_eq!(frame(&mut app, 480.0, tools, vec![]).0, Rect::NOTHING);
    for pressed in [true, false] {
        frame(&mut app, 480.0, tools, pointer(hit, primary, pressed));
    }
    for _ in 0..15 {
        frame(&mut app, 480.0, tools, vec![]);
    }
    assert!(app.toolbar_expanded);
    let tool_pos = frame(&mut app, 480.0, tools, vec![]).2[1].ok_or("展开后应能找到新增工具")?;
    for pressed in [true, false] {
        frame(&mut app, 480.0, tools, pointer(tool_pos, primary, pressed));
    }
    assert_eq!(app.toolbar.active, Tool::Frame);
    assert_eq!(frame(&mut app, 1100.0, tools, vec![]).2, wide_icons);
    Ok(())
}

#[test]
fn shape_property_titles_rename_each_variant_and_save() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::ShapeKind;
    use lineto_engine::Command;
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let mut names = Vec::new();
    for &kind in ShapeKind::ALL {
        app.session.execute(Command::AddShape {
            kind,
            bounds: lineto_geom::Rect::new(440.0, 250.0, 560.0, 360.0),
            style: lineto_doc::Style::default(),
        });
        let id = app.session.selection().ids()[0];
        let title = format!("{}-1", kind.spec().label);
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        let position = workspace_label(&ctx, &mut app, &title);
        let name = format!("流程{}", kind.spec().label);
        if names.is_empty() {
            edit_property_title(&ctx, &mut app, position, "不会保存", egui::Key::Escape);
            workspace_label(&ctx, &mut app, &title);
        }
        edit_property_title(&ctx, &mut app, position, &name, egui::Key::Enter);
        assert_eq!(app.session.selection().ids(), [id]);
        workspace_label(&ctx, &mut app, &name);
        names.push((id, name));
    }
    let (id, name) = names.last().ok_or("没有可重命名的形状")?;
    app.session.undo();
    assert_ne!(
        app.session.doc().elements().get(*id).map(|e| &e.name),
        Some(name)
    );
    app.session.redo();
    let path = app_temp_save_path("shape-names");
    lineto_io::save(&path, app.session.doc())?;
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(path)?;
    for (id, name) in names {
        assert_eq!(
            reopened.elements().get(id).map(|e| e.name.as_str()),
            Some(name.as_str())
        );
    }
    Ok(())
}

pub(in crate::app) fn edit_property_title(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    pos: egui::Pos2,
    name: &str,
    finish: egui::Key,
) {
    for _ in 0..40 {
        workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    }
    let edit = crate::style_editor::rename_edit_id();
    workspace_click(ctx, app, pos);
    assert!(!ctx.memory(|m| m.has_focus(edit)) && !app.dialogs.is_open());
    workspace_click(ctx, app, pos);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    assert!(ctx.memory(|m| m.has_focus(edit)) && !app.dialogs.is_open());
    assert!(
        ctx.read_response(edit)
            .is_some_and(|r| app.canvas.controls.panel.contains_rect(r.rect))
    );
    let mut input = app_key(egui::Modifiers::COMMAND, egui::Key::A);
    input.push(egui::Event::Text(name.into()));
    workspace_frame(ctx, app, input).drop_without_applying_deltas();
    workspace_frame(ctx, app, app_key(egui::Modifiers::NONE, finish))
        .drop_without_applying_deltas();
}
