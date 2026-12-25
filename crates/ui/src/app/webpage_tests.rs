use super::*;
use lineto_doc::{ElementId, ElementKind, WebpageSource};
use lineto_engine::{Command, CommandOutcome};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const URL: &str = "http://example.com/";

#[test]
fn shape_property_titles_rename_each_variant_and_save() -> TestResult {
    let ctx = egui::Context::default();
    let mut app = setup(&ctx);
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
        workspace_click(&ctx, &mut app, position);
        let name = format!("流程{}", kind.spec().label);
        let mut input = app_key(egui::Modifiers::COMMAND, egui::Key::A);
        input.push(egui::Event::Text(name.clone()));
        workspace_frame(&ctx, &mut app, input).drop_without_applying_deltas();
        let save = workspace_label(&ctx, &mut app, "保存名称");
        workspace_click(&ctx, &mut app, save);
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

const DROP_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 18, 22, 241, 77, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 192, 4, 0, 0, 20, 0, 1,
    125, 254, 30, 238, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn canvas_drop_places_files_image_urls_and_webpages_at_release_point() -> TestResult {
    let ctx = egui::Context::default();
    let mut app = setup(&ctx);
    let (sender, receiver) = std::sync::mpsc::channel();
    app.set_canvas_drop_receiver(receiver, |url| match url {
        "https://example.com/image.png" => Ok(DROP_PNG.to_vec()),
        _ => Err("无法读取测试图片".into()),
    });
    let position = egui::pos2(700.0, 450.0);
    let origin = app.canvas.webpage.viewport.ok_or("缺少画布")?.min;
    let point = position - origin;
    let (x, y) = app.canvas.to_doc(f64::from(point.x), f64::from(point.y));
    let file = app_temp_save_path("canvas-drop").with_extension("png");
    std::fs::write(&file, DROP_PNG)?;
    for (content, fallback_url, image) in [
        (DropContent::File(file.clone()), None, true),
        (
            DropContent::ImageUrl("https://example.com/image.png".into()),
            Some(URL.into()),
            true,
        ),
        (DropContent::Webpage(URL.into()), None, false),
        (
            DropContent::ImageUrl("https://example.com/missing.png".into()),
            Some(URL.into()),
            false,
        ),
    ] {
        sender.send(CanvasDrop {
            position,
            content,
            fallback_url,
        })?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while app.session.doc().is_empty() && std::time::Instant::now() < deadline {
            workspace_frame(
                &ctx,
                &mut app,
                vec![egui::Event::PointerMoved(egui::pos2(800.0, 520.0))],
            )
            .drop_without_applying_deltas();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let [id] = app.session.selection().ids() else {
            return Err("拖入后应选中一个对象".into());
        };
        let element = app
            .session
            .doc()
            .elements()
            .get(*id)
            .ok_or("缺少拖入对象")?;
        let bounds = element.bounds();
        assert_eq!(bounds.center(), lineto_geom::Point::new(x, y));
        if image {
            assert!(
                matches!(&element.kind, ElementKind::Image { data, .. } if data.size() == [3, 2])
            );
            assert!((bounds.width() / bounds.height() - 1.5).abs() < 0.001);
        } else {
            assert!(matches!(&element.kind, ElementKind::Webpage {
                source: WebpageSource::Url { url, direct: false }, ..
            } if url == URL));
            assert!(app.canvas.webpage_previews(&app.session, &ctx).is_empty());
        }
        app.session.undo();
        assert!(app.session.doc().is_empty());
    }
    std::fs::remove_file(file)?;
    sender.send(CanvasDrop {
        position: app.canvas.controls.menu.center(),
        content: DropContent::Webpage(URL.into()),
        fallback_url: None,
    })?;
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    assert!(app.session.doc().is_empty());
    Ok(())
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn webpage_and_tool_properties_follow_saved_position_settings() -> TestResult {
    use lineto_io::settings::BrushPanelPosition::{Bottom, Right};

    let path = app_temp_save_path("property-position").with_extension("toml");
    let (editor, preferences) = SettingsEditor::load(Some(path.clone()));
    let mut app = LineToIoApp::with_settings(editor, preferences);
    let ctx = egui::Context::default();
    let select_webpage = |app: &mut LineToIoApp| {
        app.toolbar.active = Tool::Select;
        app.session.execute(Command::AddWebpage {
            bounds: lineto_geom::Rect::new(500.0, 300.0, 800.0, 500.0),
            source: WebpageSource::Url {
                url: URL.into(),
                direct: false,
            },
        });
    };
    let check_dock = |ctx: &egui::Context, app: &mut LineToIoApp, dock| {
        for _ in 0..3 {
            workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
        }
        let controls = &app.canvas.controls;
        let panel = controls.panel;
        let space = controls.property_space(ctx.content_rect(), app.theme.spacing.md);
        assert!(panel.is_positive());
        assert_eq!(app.style_editor.panel_dock, Some(dock));
        let distance = if dock == Right {
            panel.right() - space.right()
        } else {
            panel.bottom() - space.bottom()
        };
        assert!(distance.abs() < 2.0, "{dock:?}: {panel:?} vs {space:?}");
    };
    select_webpage(&mut app);
    for (position, label) in [(Right, "右侧"), (Bottom, "底部")] {
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        let header = ctx
            .read_response(egui::Id::new("webpage_properties").with("move"))
            .ok_or("缺少网页属性标题")?;
        let center = app
            .canvas
            .controls
            .property_space(ctx.content_rect(), app.theme.spacing.md)
            .center();
        drag(&ctx, &mut app, header.rect.center(), center);
        assert_eq!(app.style_editor.panel_dock, None, "应先拖离停靠边缘");

        workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
        click_label(&ctx, &mut app, "设置");
        click_label(&ctx, &mut app, label);
        click_label(&ctx, &mut app, "保存设置");
        assert!(!app.dialogs.is_open(), "保存设置后应回到画布");
        check_dock(&ctx, &mut app, position);

        let (editor, saved) = SettingsEditor::load(Some(path.clone()));
        assert_eq!(saved.canvas.brush_panel_position, position);
        let mut reopened = LineToIoApp::with_settings(editor, saved);
        let reopened_ctx = egui::Context::default();
        reopened.toolbar.active = Tool::Place(ShapeKind::Rect);
        check_dock(&reopened_ctx, &mut reopened, position);
        select_webpage(&mut reopened);
        check_dock(&reopened_ctx, &mut reopened, position);
    }
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn whole_property_cards_stay_visible_through_drag_and_docking() -> TestResult {
    fn paints_card(shape: &egui::Shape, actual: egui::Rect) -> bool {
        match shape {
            egui::Shape::Vec(children) => children.iter().any(|s| paints_card(s, actual)),
            egui::Shape::Rect(r) => {
                // Area 淡入时背景还没有完全不透明。
                r.fill.a() > 0
                    && r.fill
                        == crate::ui_style::frame()
                            .fill
                            .gamma_multiply(r.fill.a() as f32 / 255.0)
                    && (r.rect.min - actual.min).length() < 1.5
                    && (r.rect.max - actual.max).length() < 1.5
            }
            _ => false,
        }
    }
    use egui::{pos2, vec2};
    for size in [vec2(1100.0, 720.0), vec2(640.0, 400.0)] {
        for (tool, panel, title) in [
            (Tool::Select, "object_properties", "画框-1"),
            (Tool::Select, "webpage_properties", "网页卡片"),
            (
                Tool::Place(ShapeKind::Rect),
                "object_properties",
                "新建矩形",
            ),
            (Tool::Connect, "object_properties", "新建箭头"),
            (Tool::Text, "object_properties", "新建文字"),
            (Tool::Pen, "brush_properties", "画笔"),
            (Tool::Eraser, "eraser_properties", "橡皮擦"),
        ] {
            let ctx = egui::Context::default();
            let mut app = LineToIoApp::new();
            let bounds = lineto_geom::Rect::new(388.0, 160.0, 738.0, 507.0);
            if tool == Tool::Select {
                app.session.execute(if panel == "webpage_properties" {
                    Command::AddWebpage {
                        bounds,
                        source: WebpageSource::Url {
                            url: URL.into(),
                            direct: false,
                        },
                    }
                } else {
                    Command::AddFrame { bounds }
                });
            }
            app.toolbar.active = tool;
            let frame =
                |app: &mut LineToIoApp, events| workspace_frame_at_size(&ctx, app, size, events);
            for _ in 0..4 {
                frame(&mut app, vec![]).drop_without_applying_deltas();
            }
            let header = egui::Id::new(panel).with("move");
            let version = app.session.doc_version();
            for end in [
                pos2(120.0, 30.0),
                pos2(size.x - 5.0, size.y * 0.5),
                pos2(5.0, size.y * 0.5),
                pos2(size.x * 0.5, size.y - 12.0),
            ] {
                let start = ctx
                    .read_response(header)
                    .ok_or("缺少属性标题")?
                    .rect
                    .center();
                let before = app.canvas.controls.panel;
                frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(start),
                        app_pointer_button(start, true),
                    ],
                )
                .drop_without_applying_deltas();
                for (step, events) in [
                    vec![egui::Event::PointerMoved(end)],
                    vec![egui::Event::PointerMoved(end)],
                    vec![app_pointer_button(end, false)],
                    vec![],
                ]
                .into_iter()
                .enumerate()
                {
                    let out = frame(&mut app, events);
                    let controls = app.canvas.controls;
                    let space = controls.property_space(ctx.content_rect(), app.theme.spacing.md);
                    let actual = ctx
                        .data(|data| {
                            let audit = data.get_temp::<crate::ui_diagnostics::LayoutAudit>(
                                egui::Id::new("ui_layout_audit"),
                            )?;
                            audit
                                .nodes()
                                .iter()
                                .find(|n| n.id == "property_panel")
                                .map(|n| n.actual)
                        })
                        .ok_or("卡片消失")?;
                    assert!(
                        space.expand(0.5).contains_rect(actual),
                        "{title} {size:?} → {end:?} 第 {step} 帧：卡片 {actual:?} 超出 {space:?}"
                    );
                    assert!(
                        out.shapes.iter().any(|s| paints_card(&s.shape, actual)
                            && s.clip_rect.expand(0.5).contains_rect(actual)),
                        "{title} {size:?} → {end:?} 第 {step} 帧：卡片外框绘制不完整"
                    );
                    if step < 2 {
                        assert!(app.style_editor.panel_dock.is_none());
                        assert!(
                            (actual.size() - before.size()).length() < 1.5,
                            "{title} 拖动时尺寸变化"
                        );
                    }
                    assert!(
                        out.shapes.iter().any(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == title => s
                                .clip_rect
                                .expand(0.5)
                                .contains_rect(t.galley.rect.translate(t.pos.to_vec2())),
                            _ => false,
                        }),
                        "{title} 标题被截断"
                    );
                    out.drop_without_applying_deltas();
                }
                if end.y == size.y - 12.0 {
                    assert_eq!(
                        app.style_editor.panel_dock,
                        Some(lineto_io::settings::BrushPanelPosition::Bottom)
                    );
                }
                assert_eq!(app.session.doc_version(), version);
            }
        }
    }
    Ok(())
}

#[test]
fn webpage_properties_stays_visible_when_dragged_into_the_top_left_corner() -> TestResult {
    let ctx = egui::Context::default();
    let mut app = setup(&ctx);
    let (id, _) = place_url_card(&ctx, &mut app)?;
    app.session.selection_mut().set(vec![id]);
    let screen = egui::vec2(640.0, 400.0);
    let mut frame = |events| workspace_frame_at_size(&ctx, &mut app, screen, events);
    for _ in 0..3 {
        frame(vec![]).drop_without_applying_deltas();
    }
    let title = egui::Id::new("webpage_properties").with("move");
    let initial = ctx.read_response(title).ok_or("找不到面板标题栏")?.rect;
    let start = initial.center();
    let edge = egui::pos2(2.0, 2.0);
    frame(vec![
        egui::Event::PointerMoved(start),
        app_pointer_button(start, true),
    ])
    .drop_without_applying_deltas();
    for events in [
        vec![egui::Event::PointerMoved(edge)],
        vec![app_pointer_button(edge, false)],
        vec![],
    ] {
        let output = frame(events);
        for label in ["网页卡片", "细长"] {
            let visible = output.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => shape
                    .clip_rect
                    .expand(0.5)
                    .contains_rect(text.galley.rect.translate(text.pos.to_vec2())),
                _ => false,
            });
            assert!(visible, "拖到左上角后应能完整显示 {label}");
        }
        output.drop_without_applying_deltas();
    }
    let gap = app.theme.spacing.md;
    let space = app.canvas.controls.property_space(ctx.content_rect(), gap);
    let margin = 12.0 + crate::ui_style::frame().stroke.width;
    assert!((initial.left() - space.left() - margin).abs() < 1.0);
    assert!((initial.top() - space.top() - margin).abs() < 1.0);
    Ok(())
}

#[test]
fn webpage_properties_snap_uses_the_pointer_and_paints_a_clear_drop_outline() -> TestResult {
    use egui::{Event, pos2, vec2};
    use lineto_io::settings::BrushPanelPosition::{Bottom, Left, Right};

    for dock in [Right, Left, Bottom] {
        let ctx = egui::Context::default();
        let mut app = setup(&ctx);
        let (id, _) = place_url_card(&ctx, &mut app)?;
        app.session.selection_mut().set(vec![id]);
        let header = || {
            ctx.read_response(egui::Id::new("webpage_properties").with("move"))
                .map(|response| response.rect.center())
                .ok_or("找不到网页属性卡片的标题栏")
        };
        let preview = |output: egui::FullOutput, panel: egui::Rect| {
            let brand = crate::ui_style::color(lineto_theme::Theme::light().palette.brand);
            let mut target = None;
            for shape in &output.shapes {
                if let egui::Shape::Rect(rect) = &shape.shape {
                    assert_ne!(rect.fill, brand.gamma_multiply(0.09), "吸附预览盖住了控件");
                    if rect.stroke == egui::Stroke::new(2.0, brand) {
                        assert_eq!(rect.fill, egui::Color32::TRANSPARENT);
                        assert!(!shape.clip_rect.intersect(panel.shrink(12.0)).is_positive());
                        assert!(target.is_none() || target == Some(rect.rect));
                        target = Some(rect.rect);
                    }
                }
            }
            output.drop_without_applying_deltas();
            target
        };
        let output = workspace_frame(&ctx, &mut app, vec![]);
        assert!(preview(output, app.canvas.controls.panel).is_none());
        let start = header()?;
        drag(&ctx, &mut app, start, pos2(390.0, 160.0));
        let output = workspace_frame(&ctx, &mut app, vec![]);
        let panel = app.canvas.controls.panel;
        assert!(preview(output, panel).is_none());
        let screen = ctx.content_rect();
        let space = app
            .canvas
            .controls
            .property_space(ctx.content_rect(), app.theme.spacing.md);
        let start = header()?;
        let offset = start - panel.min;
        let (crossed, outside) = match dock {
            Left => (
                pos2(screen.left() + 12.0, space.top() + 88.0),
                vec2(-1.0, 0.0),
            ),
            Right => (
                pos2(screen.right() - 12.0, space.top() + 91.0),
                vec2(1.0, 0.0),
            ),
            Bottom => (
                pos2(space.left() + 410.0, screen.bottom() - 12.0),
                vec2(0.0, 1.0),
            ),
        };
        let along = vec2(outside.y, outside.x) * 27.0;
        let near = crossed - outside * 40.0;
        let mut frame = |pos, pressed| {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(app_pointer_button(pos, pressed));
            }
            let output = workspace_frame(&ctx, &mut app, events);
            let target = preview(output, app.canvas.controls.panel);
            (target, app.canvas.controls.panel)
        };
        assert!(frame(start, Some(true)).0.is_none());
        assert!(
            frame(crossed, None).0.is_some(),
            "{dock:?}：指针已经进入贴边区"
        );
        assert!(
            frame(near, None).0.is_none(),
            "{dock:?}：指针已离开，卡片还贴边也应隐藏预览"
        );
        let (target, moving) = frame(crossed + along, None);
        let target = target.ok_or("再次越过边缘应有落点")?;
        let expected = crossed + along - offset;
        assert!(
            match dock {
                Left =>
                    (target.left() - space.left()).abs() < 1.0
                        && (target.top() - expected.y).abs() < 1.0,
                Right =>
                    (target.right() - space.right()).abs() < 1.0
                        && (target.top() - expected.y).abs() < 1.0,
                Bottom =>
                    (target.bottom() - space.bottom()).abs() < 1.0
                        && (target.left() - expected.x).abs() < 1.0,
            },
            "{dock:?}：落点 {target:?} 应沿边对齐 {expected:?}"
        );
        assert!(space.expand(0.5).contains_rect(moving));
        let release = crossed + along * 1.3;
        let (released_preview, landed) = frame(release, Some(false));
        assert!(released_preview.is_none());
        let (_, settled) = frame(release, None);
        for rect in [landed, settled] {
            assert!(
                (rect.min - target.min).length() < 1.0 && (rect.max - target.max).length() < 1.0,
                "{dock:?}：落点 {rect:?} 应和预览 {target:?} 一致"
            );
        }
        let start = header()?;
        assert!(frame(start, Some(true)).0.is_none());
        assert!(frame(start + along, None).0.is_none(), "{dock:?}：沿边平移");
        let away = start + along - outside * 44.0;
        assert!(frame(away, None).0.is_none());
        let (released_preview, floating) = frame(away, Some(false));
        assert!(released_preview.is_none());
        assert!((floating.min - (settled.min + (away - start))).length() < 1.0);
    }
    Ok(())
}

#[test]
fn webpage_card_paints_centered_power_and_signal_noise_for_failed_loads() -> TestResult {
    use crate::webpage::CardStatus;

    let ctx = egui::Context::default();
    let mut app = setup(&ctx);
    let (id, center) = place_url_card(&ctx, &mut app)?;
    app.session.selection_mut().set(vec![id]);
    let output = workspace_frame(&ctx, &mut app, vec![]);
    assert!(output.shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::LineSegment { points, .. } => {
            points[1].distance(center) < 0.5 && points[0].distance(center) > 10.0
        }
        _ => false,
    }));
    output.drop_without_applying_deltas();

    for error in ["HTTP 404", "HTTP 502", "连接失败，请检查网络"] {
        app.canvas
            .webpage
            .cards
            .insert(id, CardStatus::Error(error.into()));
        let output = workspace_frame(&ctx, &mut app, vec![]);
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => {
                rect.fill_texture_id() != egui::TextureId::default()
                    && rect.rect.center().distance(center) < 0.5
                    && rect.rect.width() > 300.0
            }
            _ => false,
        }));
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                text.galley.text() == error
                    && (text.pos + text.galley.size() / 2.0).distance(center) < 0.5
            }
            _ => false,
        }));
        output.drop_without_applying_deltas();
        assert!(app.canvas.webpage_previews(&app.session, &ctx).is_empty());
    }
    click_label(&ctx, &mut app, "开启预览");
    assert_eq!(
        app.canvas.webpage.cards.get(&id),
        Some(&CardStatus::Loading)
    );
    assert_eq!(app.canvas.webpage_previews(&app.session, &ctx).len(), 1);
    Ok(())
}

fn paste(ctx: &egui::Context, app: &mut LineToIoApp, value: &str) {
    workspace_frame(
        ctx,
        app,
        vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Paste(value.into()),
        ],
    )
    .drop_without_applying_deltas();
}

fn click_label(ctx: &egui::Context, app: &mut LineToIoApp, text: &str) {
    let pos = workspace_label(ctx, app, text);
    workspace_click(ctx, app, pos);
}

fn drag(ctx: &egui::Context, app: &mut LineToIoApp, start: egui::Pos2, end: egui::Pos2) {
    for events in [
        vec![
            egui::Event::PointerMoved(start),
            app_pointer_button(start, true),
        ],
        vec![egui::Event::PointerMoved(end)],
        vec![app_pointer_button(end, false)],
    ] {
        workspace_frame(ctx, app, events).drop_without_applying_deltas();
    }
}

fn setup(ctx: &egui::Context) -> LineToIoApp {
    let mut app = LineToIoApp::new();
    for _ in 0..3 {
        workspace_frame(ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    app
}

fn place_url_card(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
) -> TestResult<(ElementId, egui::Pos2)> {
    let before = app.session.doc_version();
    workspace_click(ctx, app, egui::pos2(34.0, 34.0));
    click_label(ctx, app, "放置网页");
    assert!(!app.dialogs.is_open() && app.canvas.webpage.placement);
    let start = egui::pos2(700.0, 500.0);
    workspace_click(ctx, app, start);
    assert_eq!(app.session.doc_version(), before);
    drag(
        ctx,
        app,
        start - egui::vec2(200.0, 150.0),
        start + egui::vec2(200.0, 150.0),
    );
    assert!(!app.canvas.webpage.placement);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    let placed = app.session.doc_version();
    click_label(ctx, app, "https://example.com");
    assert!(app.canvas.controls.panel.right() < start.x);
    paste(ctx, app, "file:///local.html");
    workspace_label(ctx, app, "请输入有效的 HTTP 或 HTTPS 地址");
    click_label(ctx, app, "应用");
    assert_eq!(app.session.doc_version(), placed);
    click_label(ctx, app, "取消");
    assert!(!app.dialogs.is_open());
    assert_eq!(app.session.doc_version(), placed);
    click_label(ctx, app, "https://example.com");
    paste(ctx, app, "http://example.com");
    click_label(ctx, app, "应用");
    let [element] = app.session.doc().elements().iter().collect::<Vec<_>>()[..] else {
        return Err("应放置一张网页卡片".into());
    };
    let id = element.id;
    let initial_bounds = element.bounds();
    assert_eq!(
        (initial_bounds.width(), initial_bounds.height()),
        (400.0, 300.0)
    );
    assert!(
        matches!(&element.kind, ElementKind::Webpage { source: WebpageSource::Url { url: saved, direct: false }, .. } if saved == URL)
    );
    assert!(
        app.canvas
            .webpage_previews(&app.session, ctx)
            .into_iter()
            .next()
            .is_none()
    );
    app.session.undo();
    assert!(
        matches!(&app.session.doc().elements().get(id).ok_or("空卡片应保留")?.kind,
        ElementKind::Webpage { source, .. } if crate::webpage::is_empty(source))
    );
    app.session.undo();
    assert!(app.session.doc().is_empty());
    app.session.redo();
    app.session.redo();

    Ok((id, start))
}

#[test]
fn webpage_card_placement_activation_and_reopen() -> TestResult {
    let context = egui::Context::default();
    let ctx = &context;
    let mut workspace = setup(ctx);
    let app = &mut workspace;
    let (id, start) = place_url_card(ctx, app)?;
    let initial_bounds = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("卡片丢失")?
        .bounds();
    workspace_click(ctx, app, start);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    click_label(ctx, app, "开启预览");
    let preview = app
        .canvas
        .webpage_previews(&app.session, ctx)
        .into_iter()
        .next()
        .ok_or("未请求网页预览")?;
    assert_eq!(preview.source.label(), URL);
    assert!(preview.clip.is_positive() && preview.bounds.contains_rect(preview.clip));
    let above = lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: initial_bounds,
        style: lineto_doc::Style::default(),
    };
    assert!(matches!(
        app.session.execute(above),
        lineto_engine::CommandOutcome::Applied { .. }
    ));
    let occluded = app
        .canvas
        .webpage_previews(&app.session, ctx)
        .into_iter()
        .next()
        .ok_or("上层对象不应清除活动网页状态")?;
    assert!(!occluded.clip.is_positive(), "上层对象遮挡区域应被裁掉");
    app.session.undo();
    let restored = app
        .canvas
        .webpage_previews(&app.session, ctx)
        .into_iter()
        .next()
        .ok_or("撤销上层对象后应恢复预览")?;
    assert!(restored.clip.is_positive());
    app.session.selection_mut().set(vec![id]);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    click_label(ctx, app, "关闭预览");
    assert!(
        app.canvas
            .webpage_previews(&app.session, ctx)
            .into_iter()
            .next()
            .is_none()
    );
    click_label(ctx, app, "开启预览");
    workspace_click(ctx, app, egui::pos2(34.0, 34.0));
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    workspace_frame(
        ctx,
        app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    )
    .drop_without_applying_deltas();
    assert!(
        app.canvas
            .webpage_previews(&app.session, ctx)
            .into_iter()
            .next()
            .is_some(),
        "按 Esc 只关闭弹出菜单时不应退出活动网页"
    );
    workspace_frame(
        ctx,
        app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    )
    .drop_without_applying_deltas();
    assert!(
        app.canvas
            .webpage_previews(&app.session, ctx)
            .into_iter()
            .next()
            .is_none()
    );

    app.session.selection_mut().set(vec![id]);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    let browser = workspace_label(ctx, app, "用浏览器打开");
    workspace_frame(
        ctx,
        app,
        vec![
            egui::Event::PointerMoved(browser),
            app_pointer_button(browser, true),
        ],
    )
    .drop_without_applying_deltas();
    let output = workspace_frame(ctx, app, vec![app_pointer_button(browser, false)]);
    assert!(output.platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(open) if open.url == URL)
    }));
    output.drop_without_applying_deltas();
    assert!(
        app.canvas
            .webpage_previews(&app.session, ctx)
            .into_iter()
            .next()
            .is_none()
    );

    let delta = egui::vec2(40.0, 20.0);
    let bezel = start + egui::vec2(60.0, -148.0);
    drag(ctx, app, bezel, bezel + delta);
    let moved = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("网页卡片丢失")?
        .bounds();
    assert_eq!(
        (moved.min_x, moved.min_y),
        (
            initial_bounds.min_x + f64::from(delta.x),
            initial_bounds.min_y + f64::from(delta.y)
        )
    );
    let corner =
        start + delta - egui::vec2(moved.width() as f32 / 2.0, moved.height() as f32 / 2.0);
    drag(ctx, app, corner, corner - egui::vec2(32.0, 28.0));
    let bounds = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("网页卡片丢失")?
        .bounds();
    assert!(bounds.width() > initial_bounds.width() && bounds.height() > initial_bounds.height());

    let path = app_temp_save_path("webpage-round-trip");
    lineto_io::save(&path, app.session.doc())?;
    app.session.mark_saved();
    click_label(ctx, app, "开启预览");
    app.open_with_picker(ctx, || Some(path.clone()));
    std::fs::remove_file(path)?;
    assert!(
        app.canvas
            .webpage_previews(&app.session, ctx)
            .into_iter()
            .next()
            .is_none()
    );
    let reopened = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("重开后缺少网页卡片")?;
    assert_eq!(reopened.bounds(), bounds);
    assert!(
        matches!(&reopened.kind, ElementKind::Webpage { source: WebpageSource::Url { url: saved, direct: false }, .. } if saved == URL)
    );
    app.session.selection_mut().set(vec![id]);
    workspace_label(ctx, app, "开启预览");

    Ok(())
}

#[test]
fn webpage_card_html_import_and_independent_power() -> TestResult {
    let context = egui::Context::default();
    let ctx = &context;
    let mut workspace = setup(ctx);
    let app = &mut workspace;
    let (id, _) = place_url_card(ctx, app)?;
    let markup = "<style>h1{color:tomato}</style><h1>静态预览</h1>";
    let html = WebpageSource::Html(markup.into());
    app.execute_action(ctx, Action::EmbedWebpage);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    drag(
        ctx,
        app,
        egui::pos2(940.0, 515.0),
        egui::pos2(1090.0, 700.0),
    );
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    click_label(ctx, app, "静态 HTML");
    #[cfg(windows)]
    {
        let path = app_temp_save_path("webpage-import").with_extension("html");
        std::fs::write(&path, markup)?;
        app.webpage_properties.set_next_import(path.clone());
        click_label(ctx, app, "导入 HTML 文件");
        std::fs::remove_file(path)?;
    }
    #[cfg(not(windows))]
    {
        click_label(ctx, app, "<h1>页面标题</h1>");
        paste(ctx, app, markup);
    }
    click_label(ctx, app, "应用");
    let second = app
        .session
        .doc()
        .elements()
        .iter()
        .find(|element| element.id != id)
        .ok_or("静态 HTML 卡片未放置")?;
    assert!(matches!(&second.kind, ElementKind::Webpage { source, .. } if *source == html));
    let second_id = second.id;
    for card in [id, second_id] {
        app.session.selection_mut().set(vec![card]);
        workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
        click_label(ctx, app, "开启预览");
        assert!(app.canvas.webpage.is_open(card));
    }
    assert_eq!(app.canvas.webpage_previews(&app.session, ctx).len(), 2);
    app.session.selection_mut().set(vec![id]);
    workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
    click_label(ctx, app, "关闭预览");
    let previews = app.canvas.webpage_previews(&app.session, ctx);
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0].id, second_id);
    app.canvas
        .webpage
        .cards
        .insert(id, crate::webpage::CardStatus::Error("网页无法加载".into()));
    workspace_label(ctx, app, "网页无法加载");
    workspace_label(ctx, app, "用浏览器打开");

    let direct = WebpageSource::Url {
        url: "http://localhost:8000/".into(),
        direct: true,
    };
    let edited = app.session.execute(Command::SetWebpageSource {
        id,
        source: direct.clone(),
    });
    assert!(matches!(edited, CommandOutcome::Applied { .. }));
    app.session.undo();
    let first = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("撤销后缺少网页卡片")?;
    assert!(
        matches!(&first.kind, ElementKind::Webpage { source: WebpageSource::Url { url: saved, direct: false }, .. } if saved == URL)
    );
    app.session.redo();
    let encoded = lineto_io::json::to_string(app.session.doc())?;
    let decoded = lineto_io::json::from_str(&encoded)?;
    for (card, expected) in [(id, direct), (second_id, html)] {
        let saved = decoded.elements().get(card).ok_or("保存后缺少网页卡片")?;
        assert!(matches!(&saved.kind, ElementKind::Webpage { source, .. } if *source == expected));
    }
    app.session.selection_mut().set(vec![second_id]);
    let screen = egui::vec2(640.0, 400.0);
    workspace_frame_at_size(ctx, app, screen, vec![]).drop_without_applying_deltas();
    let wide = workspace_frame_at_size(ctx, app, screen, vec![]);
    let switch = wide
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "细长" => {
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .ok_or("找不到细长模式切换")?;
    wide.drop_without_applying_deltas();
    for pressed in [true, false] {
        workspace_frame_at_size(
            ctx,
            app,
            screen,
            vec![
                egui::Event::PointerMoved(switch),
                app_pointer_button(switch, pressed),
            ],
        )
        .drop_without_applying_deltas();
    }
    workspace_frame_at_size(ctx, app, screen, vec![]).drop_without_applying_deltas();
    let output = workspace_frame_at_size(ctx, app, screen, vec![]);
    let controls = app.canvas.controls;
    assert!(controls.panel.is_positive());
    assert!(controls.panel.top() > controls.tools_hub.bottom());
    assert!(controls.panel.bottom() < controls.zoom.top());
    let label_bounds = |label: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
    };
    let url_label = label_bounds("网址").ok_or("细版缺少网址入口")?;
    let html_label = label_bounds("静态 HTML").ok_or("细版缺少 HTML 入口")?;
    assert!(controls.panel.contains_rect(url_label) && controls.panel.contains_rect(html_label));
    assert!(url_label.bottom() < html_label.top());
    output.drop_without_applying_deltas();
    Ok(())
}
