use super::*;

#[test]
fn webpage_card_placement_activation_and_reopen() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ElementKind, WebpageSource};
    use lineto_engine::{Command, CommandOutcome};
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let paste = |app: &mut LineToIoApp, url: &str| {
        workspace_frame(
            &ctx,
            app,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Paste(url.into()),
            ],
        )
        .drop_without_applying_deltas();
    };
    let click_label = |app: &mut LineToIoApp, text| {
        let pos = workspace_label(&ctx, app, text);
        workspace_click(&ctx, app, pos);
    };
    let before = app.session.doc_version();
    workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
    click_label(&mut app, "嵌入网页…");
    paste(&mut app, "file:///local.html");
    workspace_label(&ctx, &mut app, "请输入有效的 HTTP 或 HTTPS 地址");
    click_label(&mut app, "放置网页");
    assert!(app.dialogs.is_open());
    click_label(&mut app, "取消");
    assert!(!app.dialogs.is_open());
    assert_eq!(app.session.doc_version(), before);

    app.execute_action(&ctx, Action::EmbedWebpage);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    paste(&mut app, "http://example.com");
    click_label(&mut app, "放置网页");
    assert_eq!(app.session.doc_version(), before);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    assert!(app.canvas.webpage.placement.is_some());
    let start = egui::pos2(700.0, 500.0);
    workspace_click(&ctx, &mut app, start);
    let [element] = app.session.doc().elements().iter().collect::<Vec<_>>()[..] else {
        return Err("应放置一张网页卡片".into());
    };
    let id = element.id;
    let initial_bounds = element.bounds();
    let url = "http://example.com/";
    assert!(
        matches!(&element.kind, ElementKind::Webpage { source: WebpageSource::Url { url: saved, direct: false }, .. } if saved == url)
    );
    assert!(
        app.canvas
            .webpage_previews(&app.session, &ctx)
            .into_iter()
            .next()
            .is_none()
    );
    app.session.undo();
    assert!(app.session.doc().is_empty());
    app.session.redo();

    click_label(&mut app, "开启卡片");
    let preview = app
        .canvas
        .webpage_previews(&app.session, &ctx)
        .into_iter()
        .next()
        .ok_or("未请求网页预览")?;
    assert_eq!(preview.source.label(), url);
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
        .webpage_previews(&app.session, &ctx)
        .into_iter()
        .next()
        .ok_or("上层对象不应清除活动网页状态")?;
    assert!(!occluded.clip.is_positive(), "上层对象遮挡区域应被裁掉");
    app.session.undo();
    let restored = app
        .canvas
        .webpage_previews(&app.session, &ctx)
        .into_iter()
        .next()
        .ok_or("撤销上层对象后应恢复预览")?;
    assert!(restored.clip.is_positive());
    click_label(&mut app, "关闭卡片");
    assert!(
        app.canvas
            .webpage_previews(&app.session, &ctx)
            .into_iter()
            .next()
            .is_none()
    );
    click_label(&mut app, "开启卡片");
    workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    )
    .drop_without_applying_deltas();
    assert!(
        app.canvas
            .webpage_previews(&app.session, &ctx)
            .into_iter()
            .next()
            .is_some(),
        "按 Esc 只关闭弹出菜单时不应退出活动网页"
    );
    workspace_frame(
        &ctx,
        &mut app,
        vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
    )
    .drop_without_applying_deltas();
    assert!(
        app.canvas
            .webpage_previews(&app.session, &ctx)
            .into_iter()
            .next()
            .is_none()
    );

    let browser = workspace_label(&ctx, &mut app, "在浏览器中打开");
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(browser),
            app_pointer_button(browser, true),
        ],
    )
    .drop_without_applying_deltas();
    let output = workspace_frame(&ctx, &mut app, vec![app_pointer_button(browser, false)]);
    assert!(output.platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(open) if open.url == url)
    }));
    output.drop_without_applying_deltas();
    assert!(
        app.canvas
            .webpage_previews(&app.session, &ctx)
            .into_iter()
            .next()
            .is_none()
    );

    let delta = egui::vec2(40.0, 20.0);
    let drag = |app: &mut LineToIoApp, start, end| {
        for events in [
            vec![
                egui::Event::PointerMoved(start),
                app_pointer_button(start, true),
            ],
            vec![egui::Event::PointerMoved(end)],
            vec![app_pointer_button(end, false)],
        ] {
            workspace_frame(&ctx, app, events).drop_without_applying_deltas();
        }
    };
    drag(&mut app, start, start + delta);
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
    drag(&mut app, corner, corner - egui::vec2(32.0, 28.0));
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
    click_label(&mut app, "开启卡片");
    app.open_with_picker(&ctx, || Some(path.clone()));
    std::fs::remove_file(path)?;
    assert!(
        app.canvas
            .webpage_previews(&app.session, &ctx)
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
        matches!(&reopened.kind, ElementKind::Webpage { source: WebpageSource::Url { url: saved, direct: false }, .. } if saved == url)
    );
    workspace_label(&ctx, &mut app, "开启卡片");

    let markup = "<style>h1{color:tomato}</style><h1>静态预览</h1>";
    let html = WebpageSource::Html(markup.into());
    let second_center = egui::pos2(1020.0, 655.0);
    app.execute_action(&ctx, Action::EmbedWebpage);
    click_label(&mut app, "静态 HTML");
    paste(&mut app, markup);
    click_label(&mut app, "放置网页");
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, second_center);
    let second = app
        .session
        .doc()
        .elements()
        .iter()
        .find(|element| element.id != id)
        .ok_or("静态 HTML 卡片未放置")?;
    assert!(matches!(&second.kind, ElementKind::Webpage { source, .. } if *source == html));
    let second_id = second.id;
    let power_button = |app: &LineToIoApp, id| -> Result<egui::Pos2, Box<dyn std::error::Error>> {
        let element = app.session.doc().elements().get(id).ok_or("卡片丢失")?;
        let bounds = element.bounds();
        let origin = app.canvas.webpage.viewport.ok_or("找不到画布视口")?.min;
        let (left, top) = app.canvas.to_screen(bounds.min_x, bounds.min_y);
        let (right, bottom) = app.canvas.to_screen(bounds.max_x, bounds.max_y);
        let rect = egui::Rect::from_min_max(
            origin + egui::vec2(left as f32, top as f32),
            origin + egui::vec2(right as f32, bottom as f32),
        );
        Ok(crate::webpage::buttons(rect, id != second_id).0.center())
    };
    for card in [id, second_id] {
        let button = power_button(&app, card)?;
        workspace_click(&ctx, &mut app, button);
        assert!(
            app.canvas.webpage.is_open(card),
            "卡片 {card:?} 的开关未触发：{button:?}"
        );
    }
    assert_eq!(app.canvas.webpage_previews(&app.session, &ctx).len(), 2);
    let button = power_button(&app, id)?;
    workspace_click(&ctx, &mut app, button);
    let previews = app.canvas.webpage_previews(&app.session, &ctx);
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0].id, second_id);
    app.canvas
        .webpage
        .cards
        .insert(id, crate::webpage::CardStatus::Error("网页无法加载".into()));
    workspace_label(&ctx, &mut app, "网页无法加载");
    workspace_label(&ctx, &mut app, "在浏览器中打开");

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
        matches!(&first.kind, ElementKind::Webpage { source: WebpageSource::Url { url: saved, direct: false }, .. } if saved == url)
    );
    app.session.redo();
    let encoded = lineto_io::json::to_string(app.session.doc())?;
    let decoded = lineto_io::json::from_str(&encoded)?;
    for (card, expected) in [(id, direct), (second_id, html)] {
        let saved = decoded.elements().get(card).ok_or("保存后缺少网页卡片")?;
        assert!(matches!(&saved.kind, ElementKind::Webpage { source, .. } if *source == expected));
    }
    Ok(())
}

#[test]
fn hiding_web_preview_keeps_active_page() {
    use lineto_doc::ElementId;
    use std::{cell::Cell, rc::Rc};

    struct HideHost(Rc<Cell<bool>>);
    impl crate::WebPreviewHost for HideHost {
        fn update(
            &mut self,
            _frame: &eframe::Frame,
            _previews: &[crate::WebPreview<'_>],
        ) -> Vec<(ElementId, crate::WebPreviewEvent)> {
            Vec::new()
        }
        fn hide(&mut self) {
            self.0.set(true);
        }
    }

    let mut app = LineToIoApp::new();
    let hidden = Rc::new(Cell::new(false));
    app.set_web_preview_host(HideHost(hidden.clone()));
    app.canvas.webpage.toggle(ElementId(1));
    app.hide_web_preview();
    assert!(hidden.get(), "遮挡时应通知宿主隐藏网页视图");
    assert!(
        app.canvas.webpage.is_open(ElementId(1)),
        "临时隐藏不应退出活动网页"
    );
}

#[test]
fn mermaid_import_creates_editable_graph_in_one_undo() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind, ShapeKind};
    use lineto_engine::Command;
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.load(lineto_doc::Document::new());
    let before = app.session.doc_version();
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
    let entry = workspace_label(&ctx, &mut app, "导入 Mermaid…");
    workspace_click(&ctx, &mut app, entry);
    let paste = |app: &mut LineToIoApp, source: &str| {
        workspace_frame(
            &ctx,
            app,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Paste(source.into()),
            ],
        )
        .drop_without_applying_deltas();
    };
    paste(&mut app, "sequenceDiagram\nA->>B: Hello");
    workspace_label(
        &ctx,
        &mut app,
        "第 1 行：需要 flowchart 或 graph 和布局方向",
    );
    paste(
        &mut app,
        "flowchart LR\nA{检查通过} --> B[继续]\nA --> C[退回",
    );
    workspace_label(&ctx, &mut app, "第 3 行：节点缺少闭合括号");
    assert_eq!(app.session.doc_version(), before);

    let source = "flowchart LR\nA{检查通过} --> B(继续)\nA --> C[退回]";
    paste(&mut app, source);
    workspace_label(&ctx, &mut app, "检查通过");
    assert_eq!(app.session.doc_version(), before);
    let cancel = workspace_label(&ctx, &mut app, "取消");
    workspace_click(&ctx, &mut app, cancel);
    assert!(!app.dialogs.is_open());
    assert_eq!(app.session.doc_version(), before);

    app.execute_action(&ctx, Action::ImportMermaid);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    paste(&mut app, source);
    let insert = workspace_label(&ctx, &mut app, "插入流程图");
    workspace_click(&ctx, &mut app, insert);
    assert_eq!(app.session.doc().elements().len(), 5);
    app.session.undo();
    assert!(app.session.doc().is_empty());
    app.session.redo();
    let graph = app.session.doc().elements();
    let decision = graph
        .iter()
        .find(|e| {
            matches!(&e.kind, ElementKind::Shape {
        kind: ShapeKind::Diamond, text, ..
    } if text == "检查通过")
        })
        .ok_or("缺少判断节点")?
        .id;
    let arrows: Vec<_> = graph
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Arrow {
                start: ArrowEndpoint::Bound(start),
                end: ArrowEndpoint::Bound(end),
                ..
            } if *start == decision => graph
                .arrow_route_for(
                    element.id,
                    ArrowEndpoint::Bound(*start),
                    ArrowEndpoint::Bound(*end),
                )
                .map(|route| (element.id, *end, route)),
            _ => None,
        })
        .collect();
    assert_eq!(arrows.len(), 2);
    app.session.execute(Command::SetText {
        id: decision,
        text: "审核通过".into(),
    });
    app.session.execute(Command::Translate {
        ids: vec![decision],
        dx: -40.0,
        dy: 18.0,
    });
    for (id, end, old_route) in arrows {
        let route = app.session.doc().elements().arrow_route_for(
            id,
            ArrowEndpoint::Bound(decision),
            ArrowEndpoint::Bound(end),
        );
        assert!(route.is_some_and(|route| route.first() != old_route.first()));
    }
    let path = app_temp_save_path("mermaid-round-trip");
    lineto_io::save(&path, app.session.doc())?;
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(path)?;
    assert!(
        app.session
            .doc()
            .elements()
            .iter()
            .eq(reopened.elements().iter())
    );
    Ok(())
}

#[test]
fn frame_tool_keeps_members_bindings_and_clipping_through_edits()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind, Style};
    use lineto_engine::Command;
    use lineto_geom::Rect as Bounds;
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.load(lineto_doc::Document::new());
    let mut shape = |x, y| {
        app.session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Bounds::new(x, y, x + 64.0, y + 64.0),
            style: Style::default(),
        });
        app.session.selection().ids()[0]
    };
    let a = shape(330.0, 290.0);
    let b = shape(490.0, 290.0);
    let outsider = shape(590.0, 395.0);
    app.session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(a),
        end: ArrowEndpoint::Bound(b),
        style: Style::default(),
    });
    let arrow = app.session.selection().ids()[0];
    let drag = |app: &mut LineToIoApp, start, end| {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(start), button(start, true)],
            vec![egui::Event::PointerMoved(end)],
            vec![button(end, false)],
        ] {
            workspace_frame(&ctx, app, events).drop_without_applying_deltas();
        }
    };
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
    let entry = workspace_label(&ctx, &mut app, "画框工具");
    workspace_click(&ctx, &mut app, entry);
    assert_eq!(app.toolbar.active, Tool::Frame);
    let frame_start = egui::pos2(290.0, 240.0);
    let frame_end = egui::pos2(630.0, 440.0);
    drag(&mut app, frame_start, frame_end);

    let frame = app.session.selection().ids()[0];
    let get = |app: &LineToIoApp, id| app.session.doc().elements().get(id).cloned();
    assert!(
        matches!(get(&app, frame).map(|e| e.kind), Some(ElementKind::Frame { members, .. }) if members == vec![a, b, arrow])
    );
    let name_pos = egui::pos2(420.0, 229.0);
    drag(&mut app, name_pos, name_pos + egui::vec2(35.0, 25.0));
    let moved = get(&app, a).ok_or("画框移动后缺少成员")?.bounds();
    assert_eq!(moved, Bounds::new(365.0, 315.0, 429.0, 379.0));
    assert_eq!(
        get(&app, outsider).map(|e| e.bounds()),
        Some(Bounds::new(590.0, 395.0, 654.0, 459.0))
    );

    app.execute_action(&ctx, Action::RenameFrame);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    let name_key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            name_key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text("审核流程".into()),
        ],
    )
    .drop_without_applying_deltas();
    let save_name = workspace_label(&ctx, &mut app, "保存名称");
    workspace_click(&ctx, &mut app, save_name);
    assert_eq!(get(&app, frame).map(|e| e.name), Some("审核流程".into()));
    for _ in 0..2 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }

    let owner = |app: &LineToIoApp, id| app.session.doc().elements().frame_of(id).map(|(id, _)| id);
    let move_it = |app: &mut LineToIoApp, id, dx, dy| {
        app.session.execute(Command::Translate {
            ids: vec![id],
            dx,
            dy,
        })
    };
    move_it(&mut app, outsider, -35.0, -20.0);
    assert_eq!(owner(&app, outsider), Some(frame));
    move_it(&mut app, outsider, 70.0, 0.0);
    assert_eq!(owner(&app, outsider), Some(frame));
    workspace_click(&ctx, &mut app, egui::pos2(678.0, 405.0));
    assert!(
        app.session.selection().ids().is_empty(),
        "框外裁切区域不能选中成员，实际选中 {:?}",
        app.session.selection().ids()
    );
    workspace_click(&ctx, &mut app, egui::pos2(650.0, 405.0));
    assert_eq!(app.session.selection().ids(), [outsider]);
    move_it(&mut app, outsider, 50.0, 0.0);
    assert_eq!(owner(&app, outsider), None);

    let path = app_temp_save_path("frame-round-trip");
    lineto_io::save(&path, app.session.doc())?;
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(path)?;
    assert_eq!(reopened.elements().get(frame), get(&app, frame).as_ref());
    assert_eq!(reopened.elements().get(a).map(|e| e.bounds()), Some(moved));
    assert!(
        matches!(reopened.elements().get(arrow).map(|e| &e.kind), Some(ElementKind::Arrow {
        start: ArrowEndpoint::Bound(start), end: ArrowEndpoint::Bound(end), ..
    }) if *start == a && *end == b)
    );
    let copied = app.session.copy_elements(&[frame]).ok_or("无法复制画框")?;
    assert_eq!(copied.len(), 4);
    app.session.execute(Command::Paste {
        elements: copied,
        dx: 380.0,
        dy: 0.0,
    });
    let copied_frame = app.session.selection().ids()[0];
    assert_ne!(copied_frame, frame);
    assert!(
        matches!(get(&app, copied_frame).map(|e| e.kind), Some(ElementKind::Frame { members, .. }) if members.len() == 3 && !members.contains(&a))
    );
    app.session.undo();
    app.session.execute(Command::Delete { ids: vec![frame] });
    assert_eq!(owner(&app, a), None);
    assert!(get(&app, a).is_some() && get(&app, arrow).is_some());
    app.session.undo();
    assert_eq!(owner(&app, a), Some(frame));
    Ok(())
}

#[test]
fn insert_image_places_one_object_and_reopens_without_source()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::ElementKind;
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let save = app_temp_save_path("insert-image");
    let source = save.with_extension("png");
    let moved_source = save.with_extension("moved");
    std::fs::write(&source, include_bytes!("../../../assets/icon.png"))?;
    let count = app.session.doc().elements().len();
    let before = app.session.doc_version();
    let point = egui::pos2(600.0, 360.0);
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }

    app.insert_image_from_path(&ctx, &source);
    let frame = workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(point)]);
    assert!(frame.shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default())
    }));
    frame.drop_without_applying_deltas();
    assert_eq!(app.session.doc_version(), before);
    workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    )
    .drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, point);
    assert_eq!(app.session.doc_version(), before);

    let corrupt = save.with_extension("bad.png");
    std::fs::write(&corrupt, b"\x89PNG\r\n\x1a\ntruncated")?;
    app.insert_image_from_path(&ctx, &corrupt);
    assert!(
        app.file_notice
            .as_ref()
            .is_some_and(|notice| notice.0.contains("无法解码"))
    );
    workspace_click(&ctx, &mut app, point);
    assert_eq!(app.session.doc_version(), before);
    std::fs::remove_file(corrupt)?;

    let oversized = save.with_extension("large.png");
    std::fs::File::create(&oversized)?.set_len(lineto_doc::MAX_IMAGE_BYTES as u64 + 1)?;
    app.insert_image_from_path(&ctx, &oversized);
    assert!(
        app.file_notice
            .as_ref()
            .is_some_and(|notice| notice.0.contains("16 MiB"))
    );
    workspace_click(&ctx, &mut app, point);
    assert_eq!(app.session.doc_version(), before);
    std::fs::remove_file(oversized)?;

    app.insert_image_from_path(&ctx, &source);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, point);
    assert_eq!(app.session.doc().elements().len(), count + 1);
    let id = app.session.selection().ids()[0];
    let element = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("缺少插入的图像")?
        .clone();
    let ElementKind::Image { bounds, data } = &element.kind else {
        return Err("插入对象不是图像".into());
    };
    assert!(lineto_doc::valid_image_bounds(*bounds, data));
    app.session.undo();
    assert_eq!(app.session.doc().elements().len(), count);
    app.session.redo();
    assert_eq!(app.session.doc().elements().get(id), Some(&element));

    let drag = |app: &mut LineToIoApp, start: egui::Pos2, end: egui::Pos2| {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(start), button(start, true)],
            vec![egui::Event::PointerMoved(end)],
            vec![button(end, false)],
        ] {
            workspace_frame(&ctx, app, events).drop_without_applying_deltas();
        }
    };
    let moved = point + egui::vec2(40.0, 20.0);
    drag(&mut app, point, moved);
    let moved_bounds = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("拖动后缺少图像")?
        .bounds();
    assert!((moved_bounds.center().x - bounds.center().x - 40.0).abs() < 0.001);
    assert!((moved_bounds.center().y - bounds.center().y - 20.0).abs() < 0.001);
    workspace_click(&ctx, &mut app, moved);
    let corner = moved
        + egui::vec2(
            moved_bounds.width() as f32 / 2.0,
            moved_bounds.height() as f32 / 2.0,
        );
    drag(&mut app, corner, corner + egui::vec2(50.0, 20.0));
    let resized = app
        .session
        .doc()
        .elements()
        .get(id)
        .ok_or("缩放后缺少图像")?
        .clone();
    assert!(resized.bounds().width() > moved_bounds.width());
    assert!(lineto_doc::valid_image_bounds(resized.bounds(), data));
    app.session.undo();
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(moved_bounds)
    );
    app.session.undo();
    assert_eq!(app.session.doc().elements().get(id), Some(&element));
    app.session.redo();
    app.session.redo();
    assert_eq!(app.session.doc().elements().get(id), Some(&resized));

    if moved_source.exists() {
        std::fs::remove_file(&moved_source)?;
    }
    std::fs::rename(&source, &moved_source)?;
    assert!(app.save_with_picker(&ctx, true, |_, _| Some(save.clone())));
    let reopened = lineto_io::open(&save)?;
    assert_eq!(reopened.elements().get(id), Some(&resized));
    std::fs::remove_file(moved_source)?;
    std::fs::remove_file(save)?;
    Ok(())
}

#[test]
fn diamond_without_window_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};
    let mut session = Session::new();
    session.execute(Command::AddShape {
        kind: ShapeKind::Diamond,
        bounds: Rect::new(360.0, 180.0, 560.0, 320.0),
        style: Style::default(),
    });
    let id = session.selection().ids()[0];
    session.execute(Command::SetStyle {
        id,
        style: Style {
            stroke_width: 3.0,
            ..Default::default()
        },
    });
    let start = ArrowEndpoint::Bound(id);
    let end = ArrowEndpoint::Free(Point::new(900.0, 250.0));
    session.execute(Command::AddArrow {
        start,
        end,
        style: Style::default(),
    });
    let arrow = session.selection().ids()[0];
    session.execute(Command::TranslateShapeAndSnap {
        shape_id: id,
        dx: 60.0,
        dy: 0.0,
        snap_threshold: 0.0,
    });
    session.undo();
    assert_eq!(
        session.doc().elements().get(id).ok_or("未恢复")?.bounds(),
        Rect::new(360.0, 180.0, 560.0, 320.0)
    );
    session.redo();
    let path = app_temp_save_path("headless-diamond");
    lineto_io::save(&path, session.doc())?;
    session.mark_saved();
    let doc = lineto_io::open(&path)?;
    std::fs::remove_file(path)?;
    session.load(doc);
    assert!(!session.has_unsaved_changes());
    assert!(!session.history().can_undo());
    let store = session.doc().elements();
    let shape = store.get(id).ok_or("重开缺少菱形")?;
    assert_eq!(shape.bounds(), Rect::new(420.0, 180.0, 620.0, 320.0));
    assert_eq!(shape.style.stroke_width, 3.0);
    assert!(
        matches!(store.get(arrow).map(|e|&e.kind),Some(ElementKind::Arrow{start:s,end:e,..}) if *s==start && *e==end)
    );
    assert_eq!(
        store.arrow_points(start, end).map(|p| p.0),
        Some(Point::new(620.0, 250.0))
    );
    Ok(())
}

#[test]
fn shape_catalog_keeps_search_presets_and_file_keys_unique() {
    let mut styles = ToolStyles::default();
    let mut ids = std::collections::HashSet::new();
    let mut keys = std::collections::HashSet::new();
    for (i, &kind) in ShapeKind::ALL.iter().enumerate() {
        let tool = Tool::Place(kind);
        assert!(ids.insert(tool.label()));
        assert!(keys.insert(kind.spec().file_key));
        assert_eq!(
            ShapeGroup::ALL
                .into_iter()
                .flat_map(ShapeGroup::members)
                .filter(|k| *k == kind)
                .count(),
            1
        );
        assert_eq!(
            workspace_dialogs::entries()
                .filter(|e| e.action == Action::Tool(tool))
                .count(),
            1
        );
        styles.set(
            tool,
            lineto_doc::Style {
                stroke_width: (i + 1) as f32,
                ..Default::default()
            },
        );
    }
    for (i, &kind) in ShapeKind::ALL.iter().enumerate() {
        assert_eq!(styles.get(Tool::Place(kind)).stroke_width, (i + 1) as f32);
        assert_eq!(
            lineto_io::settings::ShapeSizes::default().size(kind),
            <[f64; 2]>::from(kind.default_size())
        );
    }
}

#[test]
fn polygon_creation_edit_binding_history_and_reopen() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind};
    use lineto_engine::Command;
    use lineto_geom::Point;
    assert!(
        ShapeGroup::Polygon
            .members()
            .any(|k| k == ShapeKind::Diamond)
    );
    for kind in ShapeGroup::Polygon.members() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        let tool = Tool::Place(kind);
        let entry = workspace_dialogs::entries()
            .find(|e| e.action == Action::Tool(tool))
            .ok_or("找不到工具")?;
        app.execute_action(&ctx, entry.action);
        assert_eq!(app.shape_variants.get(ShapeGroup::Polygon), kind);
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        let a = egui::pos2(360.0, 180.0);
        let b = egui::pos2(560.0, 320.0);
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(a), app_pointer_button(a, true)],
        )
        .drop_without_applying_deltas();
        let mut preview = workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(b)]);
        preview.textures_delta.clear();
        assert!(app.session.doc().is_empty());
        assert!(painted_shapes(&preview).iter().any(|s| matches!(s,egui::Shape::Path(path) if path.points.contains(&egui::pos2(560.0,250.0)))));
        workspace_frame(&ctx, &mut app, vec![app_pointer_button(b, false)])
            .drop_without_applying_deltas();
        let id = app.session.selection().ids()[0];
        app.execute_action(&ctx, Action::Tool(Tool::Select));
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        }
        let coarse = workspace_label(&ctx, &mut app, "粗");
        workspace_click(&ctx, &mut app, coarse);
        assert_eq!(
            app.session
                .doc()
                .elements()
                .get(id)
                .ok_or("缺少形状")?
                .style
                .stroke_width,
            1.5
        );
        workspace_click(&ctx, &mut app, egui::pos2(820.0, 530.0));
        let start = ArrowEndpoint::Bound(id);
        let end = ArrowEndpoint::Free(Point::new(900.0, 250.0));
        app.session.execute(Command::AddArrow {
            start,
            end,
            style: Default::default(),
        });
        let arrow = app.session.selection().ids()[0];
        let tip = |doc: &lineto_doc::Document| doc.elements().arrow_points(start, end).map(|p| p.0);
        assert_eq!(tip(app.session.doc()), Some(Point::new(560.0, 250.0)));
        app.session.execute(Command::TranslateShapeAndSnap {
            shape_id: id,
            dx: 60.0,
            dy: 0.0,
            snap_threshold: 0.0,
        });
        let moved = Some(Point::new(620.0, 250.0));
        assert_eq!(tip(app.session.doc()), moved);
        app.execute_action(&ctx, Action::Undo);
        assert_eq!(tip(app.session.doc()), Some(Point::new(560.0, 250.0)));
        app.execute_action(&ctx, Action::Redo);
        assert_eq!(tip(app.session.doc()), moved);
        let path = app_temp_save_path(kind.spec().file_key);
        lineto_io::save(&path, app.session.doc())?;
        let doc = lineto_io::open(&path)?;
        std::fs::remove_file(path)?;
        let shape = doc.elements().get(id).ok_or("重开丢失形状")?;
        assert!(matches!(shape.kind, ElementKind::Shape{kind:k,..} if k==kind));
        assert_eq!(shape.style.stroke_width, 3.0);
        assert!(
            matches!(doc.elements().get(arrow).map(|e| &e.kind),Some(ElementKind::Arrow{start:s,end:e,..}) if *s==start && *e==end)
        );
        assert_eq!(tip(&doc), moved);
    }
    Ok(())
}

#[test]
fn toolbar_groups_shapes_into_three_vector_slots() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 720.0));
    for _ in 0..2 {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |_| app.top_toolbar(&ctx, screen),
        )
        .drop_without_applying_deltas();
    }
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |_| app.top_toolbar(&ctx, screen),
    );
    out.textures_delta.clear();
    assert!(
        out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Ellipse(e) if e.radius.x>e.radius.y && e.stroke.width>0.0)),
        "椭圆槽位默认应显示矢量椭圆"
    );
    assert!(
        out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Path(p) if p.points.len()==4)),
        "多边形槽位应有真实四点轮廓"
    );
    assert!(!out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Text(t) if ["□","▢","▱","◇","○"].contains(&t.galley.text()))));
    // 三个形状槽位：矩形只有默认的直角变体，不再把圆角/起止框各占一格。
    let icons: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Rect(r)
                if r.stroke.width == 1.5 && (20.0..=25.0).contains(&r.rect.width()) =>
            {
                Some(r)
            }
            _ => None,
        })
        .collect();
    assert_eq!(icons.len(), 1, "每组只占一个槽位，实际 {icons:?}");
    assert_eq!(icons[0].corner_radius.nw, 0, "矩形组默认显示直角矩形");
    out.drop_without_applying_deltas();
}
#[test]
fn real_toolbar_to_drag_create_select_and_resize_workflow() {
    // 每组一个槽位；矩形先展开样式菜单选择，再创建并验证完整链路。
    for kind in [ShapeKind::Rect, ShapeKind::Ellipse, ShapeKind::Diamond] {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        let run = |app: &mut LineToIoApp, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100.0, 720.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.show_contents(ui),
            )
        };
        for _ in 0..3 {
            run(&mut app, vec![]).drop_without_applying_deltas();
        }
        let mut out = run(&mut app, vec![]);
        out.textures_delta.clear();
        let mut centers = Vec::new();
        for clipped in &out.shapes {
            match &clipped.shape {
                egui::Shape::Rect(r)
                    if r.stroke.width == 1.5 && (20.0..=25.0).contains(&r.rect.width()) =>
                {
                    centers.push(r.rect.center())
                }
                egui::Shape::Ellipse(e) if e.stroke.width == 1.5 => centers.push(e.center),
                egui::Shape::Path(p) if p.points.len() == 4 && p.stroke.width == 1.5 => {
                    centers.push((p.points[0] + p.points[2].to_vec2()) / 2.0)
                }
                _ => {}
            }
        }
        centers.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(centers.len(), 3, "工具栏应只有三个形状槽位");
        let index = match kind {
            ShapeKind::Rect => 0,
            ShapeKind::Ellipse => 1,
            ShapeKind::Diamond => 2,
            _ => unreachable!(),
        };
        let icon = centers[index];
        out.drop_without_applying_deltas();
        let btn = |p, pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut app,
            vec![egui::Event::PointerMoved(icon), btn(icon, true)],
        )
        .drop_without_applying_deltas();
        run(&mut app, vec![btn(icon, false)]).drop_without_applying_deltas();
        if kind == ShapeKind::Rect {
            // 矩形槽位左键只选当前变体，不展开菜单。
            assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Rect));
        }
        assert_eq!(app.toolbar.active, Tool::Place(kind));
        assert!(app.session.doc().is_empty(), "点击工具栏不能落下图形");
        let (a, b) = (egui::pos2(300.0, 220.0), egui::pos2(540.0, 380.0));
        run(&mut app, vec![egui::Event::PointerMoved(a), btn(a, true)])
            .drop_without_applying_deltas();
        run(&mut app, vec![egui::Event::PointerMoved(b)]).drop_without_applying_deltas();
        run(&mut app, vec![btn(b, false)]).drop_without_applying_deltas();
        assert_eq!(app.toolbar.active, Tool::Place(kind));
        let id = app.session.selection().ids()[0];
        assert!(
            matches!(app.session.doc().elements().get(id).map(|e|&e.kind),Some(lineto_doc::ElementKind::Shape{kind:k,bounds,..}) if *k==kind && *bounds==lineto_geom::Rect::new(300.0,220.0,540.0,380.0))
        );
        app.execute_action(&ctx, Action::Tool(Tool::Select));
        run(&mut app, vec![]).drop_without_applying_deltas();
        let end = egui::pos2(600.0, 420.0);
        run(&mut app, vec![egui::Event::PointerMoved(b), btn(b, true)])
            .drop_without_applying_deltas();
        run(&mut app, vec![egui::Event::PointerMoved(end)]).drop_without_applying_deltas();
        run(&mut app, vec![btn(end, false)]).drop_without_applying_deltas();
        assert_eq!(
            app.session.doc().elements().get(id).map(|e| e.bounds()),
            Some(lineto_geom::Rect::new(300.0, 220.0, 600.0, 420.0))
        );
        app.session.undo();
        assert_eq!(
            app.session
                .doc()
                .elements()
                .get(id)
                .map(|e| e.bounds().max_x),
            Some(540.0)
        );
        app.session.undo();
        assert!(app.session.doc().is_empty());
    }
}
#[test]
fn real_inline_editor_selects_text_applies_properties_and_confirms_once() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Ellipse,
        bounds: lineto_geom::Rect::new(350.0, 180.0, 650.0, 380.0),
        style: lineto_doc::Style::default(),
    });
    let id = app.session.selection().ids()[0];
    app.session.execute(lineto_engine::Command::SetText {
        id,
        text: "original".into(),
    });
    let original = app.session.doc().elements().get(id).cloned();
    app.toolbar.active = Tool::Text;
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let pos = egui::pos2(500.0, 280.0);
    let btn = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    run(&mut app, vec![egui::Event::PointerMoved(pos), btn(true)]).drop_without_applying_deltas();
    run(&mut app, vec![btn(false)]).drop_without_applying_deltas();
    run(&mut app, vec![]).drop_without_applying_deltas();
    assert!(app.canvas.text_editor.is_open());
    let modifiers = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    run(
        &mut app,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
        ],
    )
    .drop_without_applying_deltas();
    run(
        &mut app,
        vec![
            egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            egui::Event::Text("中文居中\nEnglish".into()),
        ],
    )
    .drop_without_applying_deltas();
    if let Some((_, style)) = app.canvas.text_editor.properties_mut() {
        style.font_size = 24.0;
        style.text_color = [210, 55, 55, 255];
        style.font_family = lineto_doc::FontFamily::Song;
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    assert_eq!(
        app.session.doc().elements().get(id).cloned(),
        original,
        "输入及属性预览不应写文档"
    );
    assert!(!out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="文字编辑" || t.galley.text()=="original")));
    let center = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == "中文居中\nEnglish" => {
            Some(t.pos + t.galley.rect.center().to_vec2())
        }
        _ => None,
    });
    assert!(
        center.is_some_and(|p| (p - pos).length() < 1.0),
        "真实入口文字应在椭圆中央: {center:?}"
    );
    let done = egui::pos2(760.0, 520.0);
    out.drop_without_applying_deltas();
    for pressed in [true, false] {
        run(
            &mut app,
            vec![
                egui::Event::PointerMoved(done),
                egui::Event::PointerButton {
                    pos: done,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
    }
    assert!(!app.canvas.text_editor.is_open(), "空白点击坐标 {done:?}");
    assert!(
        matches!(app.session.doc().elements().get(id).map(|e|&e.kind),Some(lineto_doc::ElementKind::Shape{text,..}) if text=="中文居中\nEnglish")
    );
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.font_size),
        Some(24.0)
    );
    app.session.undo();
    assert_eq!(app.session.doc().elements().get(id).cloned(), original);
}
#[test]
fn toolbar_hub_keeps_one_frame_when_retracting_and_reopening() {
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
            |_| app.top_toolbar(&ctx, screen),
        );
        if time > 0.04 {
            let frames = painted_shapes(&out)
                .into_iter()
                .filter(|s| {
                    matches!(s,
                egui::Shape::Rect(r) if r.stroke.width == 1.0 && r.fill == Color32::WHITE
                    && r.rect.height() >= 48.0 && r.rect.height() <= 50.0)
                })
                .count();
            assert_eq!(frames, 1, "展开、动画和收起都只绘制一个连续外框");
        }
        out.drop_without_applying_deltas();
        ctx.data(|data| data.get_temp::<Rect>(egui::Id::new("top_tools_rect")))
            .unwrap_or(Rect::NOTHING)
    };
    let mut expanded = Rect::NOTHING;
    (0..3).for_each(|_| expanded = frame(&mut app, vec![]));
    assert!(expanded.width() > 400.0 && screen.contains_rect(expanded));
    let center = expanded.center();
    let click = |pressed| {
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    frame(&mut app, click(true));
    frame(&mut app, click(false));
    assert!(!app.toolbar_expanded);
    let moving = (0..12).fold(expanded, |_, _| frame(&mut app, vec![]));
    assert!(moving.width() < expanded.width() && moving.width() > 50.0);
    let mut collapsed = moving;
    (0..30).for_each(|_| collapsed = frame(&mut app, vec![]));
    assert_eq!(collapsed.size(), egui::Vec2::splat(50.0));
    assert_eq!(collapsed.center(), center);
    assert!(!collapsed.contains(egui::pos2(expanded.left() + 25.0, center.y)));
    frame(&mut app, click(true));
    frame(&mut app, click(false));
    assert!(app.toolbar_expanded);
    let mut reopened = collapsed;
    (0..35).for_each(|_| reopened = frame(&mut app, vec![]));
    assert_eq!(reopened, expanded);
}

#[test]
fn toolbar_has_no_more_button_and_keeps_uniform_icon_sizes() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 720.0));
    for _ in 0..2 {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |_| app.top_toolbar(&ctx, screen),
        )
        .drop_without_applying_deltas();
    }
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |_| app.top_toolbar(&ctx, screen),
    );
    out.textures_delta.clear();
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Circle(c) if (c.radius - 1.75).abs() < 0.01)),
        "顶栏不再有省略号按钮；字体与文件入口已并入属性面板和主菜单"
    );
    // 文字图标用 16 点视域：横杠宽度不超过 16.5，和其余 1.5 线宽矢量图标视觉一致。
    let narrow_title_bar = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { points, .. } => Some(*points),
            _ => None,
        })
        .any(|p| {
            (p[0].y - p[1].y).abs() < 0.01 && (15.0..=16.5).contains(&(p[0].x - p[1].x).abs())
        });
    assert!(
        narrow_title_bar,
        "文字图标的横杠不应撑满 20 点，应与其他矢量图标同视域"
    );
    out.drop_without_applying_deltas();
}
#[test]
fn opened_legacy_inline_styles_request_their_bundled_faces()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{FontFamily, FontWeight, Style, TextRun, TextStyle};
    use lineto_engine::Command;

    let mut app = LineToIoApp::new();
    let ctx = egui::Context::default();
    app.ensure_fonts(&ctx);
    app.session.execute(Command::AddText {
        bounds: lineto_geom::Rect::new(300.0, 150.0, 450.0, 230.0),
        text: "旧图文字".into(),
        style: Style::default(),
        text_runs: vec![
            TextRun {
                start: 0,
                end: 2,
                style: TextStyle {
                    font_family: Some(FontFamily::StKaiti),
                    ..TextStyle::default()
                },
            },
            TextRun {
                start: 2,
                end: 4,
                style: TextStyle {
                    font_family: Some(FontFamily::Hei),
                    font_weight: Some(FontWeight::Bold),
                    ..TextStyle::default()
                },
            },
        ],
    });
    let saved = lineto_io::json::to_string(app.session.doc())?;
    app.session.load(lineto_io::json::from_str(&saved)?);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        let loader = app
            .font_loader
            .as_ref()
            .ok_or("expected installed font loader")?;
        if loader.is_loaded(&FontFamily::Kai) && loader.is_bold_loaded(&FontFamily::Sans) {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "旧图的行内字体没有加载完成"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(lineto_io::json::to_string(app.session.doc())?, saved);
    Ok(())
}

#[test]
fn font_picker_is_only_in_text_editing_and_commits_once_on_blank_click() {
    use lineto_doc::{FontFamily, Style};
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(360.0, 180.0, 560.0, 320.0),
        style: Style::default(),
    });
    let id = app.session.selection().ids()[0];
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let out = workspace_frame(&ctx, &mut app, vec![]);
    for label in ["字体", "应用", "取消", "文字设置"] {
        assert!(!out.shapes.iter().any(|x| matches!(&x.shape,
            egui::Shape::Text(t) if t.galley.text() == label)));
    }
    out.drop_without_applying_deltas();
    let center = egui::pos2(460.0, 250.0);
    workspace_click(&ctx, &mut app, center);
    assert!(!app.canvas.text_editor.is_open());
    workspace_click(&ctx, &mut app, center);
    assert!(app.canvas.text_editor.is_open());
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = workspace_frame(&ctx, &mut app, vec![]);
    assert!(!out.shapes.iter().any(|x| matches!(&x.shape,
        egui::Shape::Text(t) if matches!(t.galley.text(), "描边" | "填充" | "应用" | "取消" | "完成"))));
    out.textures_delta.clear();
    out.drop_without_applying_deltas();
    let picker = workspace_label(&ctx, &mut app, "Noto Sans SC");
    workspace_click(&ctx, &mut app, picker);
    let serif = workspace_label(&ctx, &mut app, "Noto Serif SC");
    workspace_click(&ctx, &mut app, serif);
    assert!(app.canvas.text_editor.is_open());
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| &e.style),
        Some(&Style::default())
    );
    // 带着展开的候选列表结束编辑，再打开同一对象时应回到干净的卡片。
    let picker = workspace_label(&ctx, &mut app, "Noto Serif SC");
    workspace_click(&ctx, &mut app, picker);
    let font_list_visible = || {
        ctx.data(|d| {
            d.get_temp::<crate::ui_diagnostics::LayoutAudit>(egui::Id::new("ui_layout_audit"))
        })
        .is_some_and(|a| a.nodes().iter().any(|n| n.id == "font_list"))
    };
    assert!(font_list_visible());
    workspace_click(&ctx, &mut app, egui::pos2(800.0, 500.0));
    assert!(!app.canvas.text_editor.is_open());
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.font_family.clone()),
        Some(FontFamily::Installed("Noto Serif SC".into()))
    );
    app.session.undo();
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| &e.style),
        Some(&Style::default())
    );
    for _ in 0..35 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    workspace_click(&ctx, &mut app, center);
    workspace_click(&ctx, &mut app, center);
    assert!(app.canvas.text_editor.is_open());
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    assert!(!font_list_visible(), "新一轮编辑不能恢复旧候选列表");
}

#[test]
fn property_card_stays_clear_of_bottom_controls_at_minimum_window_size() -> Result<(), String> {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(436.0, 167.0, 704.0, 351.0),
        style: lineto_doc::Style {
            fill: [200, 40, 40, 255],
            ..Default::default()
        },
    });
    let id = app.session.selection().ids()[0];
    app.session.selection_mut().clear();
    let run = |app: &mut LineToIoApp, screen, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let click = |app: &mut LineToIoApp, screen, pos| {
        for pressed in [true, false] {
            run(
                app,
                screen,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    let node = |id| {
        ctx.data(|d| {
            d.get_temp::<crate::ui_diagnostics::LayoutAudit>(egui::Id::new("ui_layout_audit"))
        })
        .and_then(|a| a.nodes().iter().find(|n| n.id == id).cloned())
        .ok_or_else(|| format!("缺少布局节点 {id}"))
    };
    let visible_button = |out: &egui::FullOutput, label| {
        out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let center = t.pos + t.galley.rect.center().to_vec2();
                let (top, bottom) = (center.y - 14.0, center.y + 14.0);
                (top >= c.clip_rect.top() - 0.5 && bottom <= c.clip_rect.bottom() + 0.5)
                    .then_some(center)
            }
            _ => None,
        })
    };
    let normal = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1074.0, 686.0));
    run(&mut app, normal, vec![]).drop_without_applying_deltas();
    click(&mut app, normal, egui::pos2(570.0, 259.0));
    assert_eq!(app.session.selection().ids(), &[id]);
    run(&mut app, normal, vec![]).drop_without_applying_deltas();
    let mut out = run(&mut app, normal, vec![]);
    let full_normal = visible_button(&out, "无填充");
    out.textures_delta.clear();
    out.drop_without_applying_deltas();
    let header = node("property_header")?;
    assert!(
        header.actual.bottom() <= header.allocated.bottom() + 0.5,
        "选中矩形后标题应完整可见: {header:?}"
    );
    assert!(full_normal.is_some(), "正常窗口应完整显示无填充按钮");
    assert!(app.layout_warning_shown.is_none());

    let small = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 400.0));
    for _ in 0..3 {
        run(&mut app, small, vec![]).drop_without_applying_deltas();
    }
    let panel = node("property_panel")?.actual;
    assert!(
        panel.bottom()
            < app
                .canvas
                .controls
                .zoom
                .union(app.canvas.controls.history)
                .top()
    );
    let wheel_at = node("property_scroll")?.actual.center();
    let zoom = app.canvas.zoom;
    run(
        &mut app,
        small,
        vec![
            egui::Event::PointerMoved(wheel_at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    )
    .drop_without_applying_deltas();
    for _ in 0..6 {
        run(&mut app, small, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, small, vec![]);
    let button = visible_button(&out, "无填充");
    out.textures_delta.clear();
    out.drop_without_applying_deltas();
    click(
        &mut app,
        small,
        button.ok_or("小窗口滚到底后应完整显示无填充按钮")?,
    );
    assert_eq!(app.canvas.zoom, zoom, "面板滚轮不能顺带缩放画布");
    assert_eq!(app.session.selection().ids(), &[id]);
    let opacity = |app: &LineToIoApp| {
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.fill[3])
    };
    assert_eq!(opacity(&app), Some(255));
    click(&mut app, small, egui::pos2(360.0, 260.0));
    assert_eq!(opacity(&app), Some(0));
    assert!(app.layout_warning_shown.is_none());
    app.session.undo();
    assert_eq!(opacity(&app), Some(255));

    begin_font_card(&mut app, lineto_doc::Style::default());
    for _ in 0..3 {
        run(&mut app, small, vec![]).drop_without_applying_deltas();
    }
    let out = run(&mut app, small, vec![]);
    let picker = visible_button(&out, "Noto Sans SC").ok_or("小窗口字体入口被遮挡")?;
    out.drop_without_applying_deltas();
    click(&mut app, small, picker);
    for _ in 0..3 {
        run(&mut app, small, vec![]).drop_without_applying_deltas();
    }
    let list = node("font_list")?.actual;
    assert!(small.contains_rect(list), "{list:?}");
    assert!(list.left() > node("property_panel")?.actual.right());
    click(&mut app, small, picker);
    assert!(!egui::Popup::is_id_open(
        &ctx,
        crate::style_editor::font_popup_id()
    ));
    assert!(app.canvas.text_editor.is_open());
    Ok(())
}

#[test]
fn inline_editing_keeps_font_picker_reachable() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    app.canvas.text_editor.begin(
        None,
        lineto_geom::Rect::new(350.0, 180.0, 600.0, 340.0),
        "editing".into(),
        lineto_doc::Style::default(),
    );
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let labels: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        !labels.iter().any(|s| s == "选择字体"),
        "当前字体行本身就是选择器，不应再有重复按钮: {labels:?}"
    );
    let open = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "Noto Sans SC" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    assert!(open.x > 0.0, "原位编辑期间字体行必须仍在属性面板里可达");
    out.drop_without_applying_deltas();
    for pressed in [true, false] {
        run(
            &mut app,
            vec![
                egui::Event::PointerMoved(open),
                egui::Event::PointerButton {
                    pos: open,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    assert!(
        out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="Noto Serif SC")),
        "原位编辑期间仍应能展开字体候选"
    );
    assert!(app.canvas.text_editor.is_open());
    assert!(app.session.doc().is_empty());
    out.drop_without_applying_deltas();
}
#[test]
fn bold_inline_editing_keeps_layout_clean_without_sticky_notice() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    let bold = lineto_doc::Style {
        font_weight: lineto_doc::FontWeight::Bold,
        ..Default::default()
    };
    app.canvas.text_editor.begin(
        None,
        lineto_geom::Rect::new(350.0, 180.0, 600.0, 340.0),
        "1111".into(),
        bold,
    );
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 720.0));
    for _ in 0..6 {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
        .drop_without_applying_deltas();
    }
    let warning = ctx
        .data(|d| d.get_temp::<Option<String>>(egui::Id::new("ui_layout_warning")))
        .flatten();
    assert!(warning.is_none(), "编辑态不应报告布局越界: {warning:?}");
    assert!(app.file_notice.is_none(), "无布局告警时不应常驻提示条");
}
#[test]
fn arrow_tool_overrides_old_selection_and_shows_only_arrow_properties() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Ellipse,
        bounds: lineto_geom::Rect::new(350.0, 180.0, 550.0, 340.0),
        style: lineto_doc::Style::default(),
    });
    let id = app.session.selection().ids()[0];
    app.toolbar.active = Tool::Connect;
    for _ in 0..3 {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
        .drop_without_applying_deltas();
    }
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 720.0),
            )),
            ..Default::default()
        },
        |ui| app.show_contents(ui),
    );
    out.textures_delta.clear();
    let labels: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert!(
        labels.contains(&"新建箭头"),
        "箭头工具不能仍然绑定旧对象: {labels:?}"
    );
    for label in ["文字大小", "对齐", "文字色", "填充", "收起"] {
        assert!(!labels.contains(&label), "箭头面板不应出现 {label}");
    }
    assert!(labels.contains(&"描边"));
    assert!(labels.contains(&"描边粗细"));
    out.drop_without_applying_deltas();
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.clone()),
        Some(lineto_doc::Style::default())
    );
}

#[test]
fn arrow_group_right_click_picks_head_style_and_property_panel_sets_line_style_and_width() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let click = |app: &mut LineToIoApp, p: egui::Pos2, button: egui::PointerButton| {
        for pressed in [true, false] {
            run(
                app,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let arrow_slot = workspace_label(&ctx, &mut app, "A");
    click(&mut app, arrow_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let both = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "双头箭头" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(both.x > 0.0, "箭头右键应提供双头箭头");
    click(&mut app, both, egui::PointerButton::Primary);
    assert_eq!(app.toolbar.arrow_head, lineto_doc::ArrowHead::Both);

    for label in ["虚线", "粗"] {
        let mut out = run(&mut app, vec![]);
        out.textures_delta.clear();
        let p = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or(egui::pos2(-100.0, -100.0));
        out.drop_without_applying_deltas();
        assert!(p.x > 0.0, "箭头面板应提供 {label}");
        click(&mut app, p, egui::PointerButton::Primary);
    }
    workspace_click(&ctx, &mut app, egui::pos2(810.0, 540.0));
    let style = app.tool_styles.get(Tool::Connect);
    assert_eq!(style.arrow_head, lineto_doc::ArrowHead::Both);
    assert_eq!(style.stroke_style, lineto_doc::StrokeStyle::Dashed);
    assert_eq!(style.stroke_width, 3.0);
}

#[test]
fn ellipse_group_right_click_offers_circle_and_ellipse() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let click = |app: &mut LineToIoApp, p: egui::Pos2, button: egui::PointerButton| {
        for pressed in [true, false] {
            run(
                app,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let ellipse_slot = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Ellipse(e) if e.stroke.width == 1.5 => Some(e.center),
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    click(&mut app, ellipse_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let circle = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "圆形" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(circle.x > 0.0, "椭圆组右键应提供圆形");
    click(&mut app, circle, egui::PointerButton::Primary);
    assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Circle));
}

#[test]
fn switching_shape_variants_keeps_empty_hint_visible() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let slots: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Rect(r)
                if r.stroke.width == 1.5 && (20.0..=25.0).contains(&r.rect.width()) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .collect();
    assert!(!slots.is_empty(), "应有形状槽位");
    out.drop_without_applying_deltas();
    for pos in slots {
        for pressed in [true, false] {
            let mut out = run(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            out.textures_delta.clear();
            assert!(
                out.shapes.iter().any(
                    |c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == "LINE TO IO")
                ),
                "切换形状槽位时中央提示不应闪烁"
            );
            out.drop_without_applying_deltas();
        }
    }
}

#[test]
fn main_menu_offers_file_commands_and_has_no_font_entry() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.toolbar.active = Tool::Text;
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
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    for entry in ["新建画布", "打开…", "保存", "另存为…"] {
        assert!(
            labels.iter().any(|s| s == entry),
            "主菜单缺少 {entry}: {labels:?}"
        );
    }
    let menu_rows = labels.iter().filter(|s| *s == "字体").count();
    assert!(
        menu_rows <= 1,
        "主菜单不再有字体分类；面板里的字体区标题不含多余复本: {labels:?}"
    );
    out.drop_without_applying_deltas();
}
pub(super) fn workspace_frame(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    workspace_frame_at_size(ctx, app, egui::vec2(1100.0, 720.0), events)
}
fn workspace_frame_at_size(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ui| app.show_contents(ui),
    )
}
pub(super) fn workspace_click(ctx: &egui::Context, app: &mut LineToIoApp, pos: egui::Pos2) {
    for pressed in [true, false] {
        workspace_frame(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
    }
}
pub(super) fn workspace_label(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    label: &str,
) -> egui::Pos2 {
    let mut out = workspace_frame(ctx, app, vec![]);
    out.textures_delta.clear();
    let pos = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == label => {
            Some(t.pos + t.galley.rect.center().to_vec2())
        }
        _ => None,
    });
    out.drop_without_applying_deltas();
    assert!(pos.is_some(), "未找到 {label}");
    pos.unwrap_or(egui::pos2(-100.0, -100.0))
}

#[test]
fn smart_pen_previews_and_commits_once_on_release() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let toolbar = ctx
        .data(|data| data.get_temp::<Rect>(egui::Id::new("top_tools_rect")))
        .ok_or("missing toolbar")?;
    let pen = egui::pos2(toolbar.right() - 66.0, toolbar.center().y);
    for pressed in [true, false] {
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(pen),
                egui::Event::PointerButton {
                    pos: pen,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
    }
    let smart = workspace_label(&ctx, &mut app, "智能画笔");
    workspace_click(&ctx, &mut app, smart);
    assert_eq!(app.toolbar.active, Tool::SmartPen);

    let pointer = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let draw = |app: &mut LineToIoApp, points: &[egui::Pos2]| {
        for (index, &point) in points.iter().enumerate() {
            let mut events = vec![egui::Event::PointerMoved(point)];
            if index == 0 {
                events.push(pointer(point, true));
            }
            workspace_frame(&ctx, app, events).drop_without_applying_deltas();
        }
    };
    let rect = [
        (350.0, 250.0),
        (510.0, 250.0),
        (510.0, 340.0),
        (350.0, 340.0),
        (350.0, 250.0),
    ]
    .map(|(x, y)| egui::pos2(x, y));
    draw(&mut app, &rect);
    assert!(app.canvas.has_smart_pen_draft());
    assert_eq!(app.session.doc().elements().iter().count(), 0);
    workspace_frame(
        &ctx,
        &mut app,
        app_key(egui::Modifiers::NONE, egui::Key::Escape),
    )
    .drop_without_applying_deltas();
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            pointer(rect[0], false),
            app_key_release(egui::Modifiers::NONE, egui::Key::Escape),
        ],
    )
    .drop_without_applying_deltas();
    assert!(!app.canvas.has_smart_pen_draft());
    assert!(!app.session.history().can_undo());
    assert_eq!(app.toolbar.active, Tool::SmartPen);

    draw(&mut app, &rect[..4]);
    workspace_frame(&ctx, &mut app, vec![pointer(rect[3], false)]).drop_without_applying_deltas();
    assert!(!app.canvas.has_smart_pen_draft());
    assert_eq!(app.session.doc().elements().iter().count(), 0);

    let crossed = [rect[0], rect[2], rect[1], rect[3], rect[0]];
    draw(&mut app, &crossed);
    workspace_frame(&ctx, &mut app, vec![pointer(crossed[4], false)])
        .drop_without_applying_deltas();
    assert!(!app.session.history().can_undo());

    let diamond = [
        (430.0, 240.0),
        (510.0, 290.0),
        (430.0, 340.0),
        (350.0, 290.0),
        (430.0, 240.0),
    ]
    .map(|(x, y)| egui::pos2(x, y));
    let ellipse: Vec<_> = (0..=32)
        .map(|step| {
            let a = std::f32::consts::TAU * step as f32 / 32.0;
            egui::pos2(430.0 + 80.0 * a.cos(), 290.0 + 45.0 * a.sin())
        })
        .collect();
    for (index, (stroke, kind)) in [
        (rect.as_slice(), ShapeKind::Rect),
        (diamond.as_slice(), ShapeKind::Diamond),
        (ellipse.as_slice(), ShapeKind::Ellipse),
    ]
    .into_iter()
    .enumerate()
    {
        draw(&mut app, stroke);
        assert_eq!(app.session.doc().elements().iter().count(), index);
        let result = workspace_frame(&ctx, &mut app, vec![]);
        assert!(!result.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if matches!(text.galley.text(), "创建" | "取消"))));
        if index == 0 {
            let width = rect[1].x - rect[0].x;
            let height = rect[3].y - rect[0].y;
            assert!(result.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(shape) if shape.rect.width() == width && shape.rect.height() == height)));
        }
        result.drop_without_applying_deltas();
        let release = *stroke.last().ok_or("empty outline")?;
        workspace_frame(
            &ctx,
            &mut app,
            vec![pointer(release, false), pointer(release, false)],
        )
        .drop_without_applying_deltas();
        assert!(!app.canvas.has_smart_pen_draft());
        assert_eq!(app.session.doc().elements().iter().count(), index + 1);
        assert!(app.session.doc().elements().iter().any(|element| matches!(element.kind, lineto_doc::ElementKind::Shape { kind: actual, .. } if actual == kind)));
    }
    app.session.undo();
    assert_eq!(app.session.doc().elements().iter().count(), 2);
    app.session.redo();
    let saved = lineto_io::json::to_string(app.session.doc())?;
    let reopened = lineto_io::json::from_str(&saved)?;
    assert_eq!(reopened.elements().iter().count(), 3);
    assert_eq!(lineto_io::json::to_string(&reopened)?, saved);
    app.execute_action(&ctx, Action::Tool(Tool::Pen));
    draw(&mut app, &rect);
    workspace_frame(&ctx, &mut app, vec![pointer(rect[4], false)]).drop_without_applying_deltas();
    assert!(
        app.session
            .doc()
            .elements()
            .iter()
            .any(|element| matches!(element.kind, lineto_doc::ElementKind::Stroke { .. }))
    );
    Ok(())
}

#[test]
fn ink_tools_draw_erase_and_protect_locked_strokes() -> Result<(), Box<dyn std::error::Error>> {
    use egui::{Event, Key, Modifiers, PointerButton, pos2};
    use lineto_doc::ElementKind;
    use lineto_engine::Command;

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    let frame = |app: &mut LineToIoApp, events| {
        workspace_frame_at_size(&ctx, app, egui::vec2(640.0, 400.0), events)
    };
    let key = |app: &mut LineToIoApp, key| {
        frame(
            app,
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec(),
        )
        .drop_without_applying_deltas();
    };
    let gesture = |app: &mut LineToIoApp, from, to| {
        for (pos, pressed) in [(from, true), (to, false)] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    key(&mut app, Key::P);
    assert_eq!(app.toolbar.active, Tool::Pen);
    for _ in 0..2 {
        frame(&mut app, vec![]).drop_without_applying_deltas();
    }

    let mut output = frame(&mut app, vec![]);
    output.textures_delta.clear();
    let bounds = app.canvas.controls.tools;
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|item| match &item.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    for label in ["笔迹颜色", "笔宽", "圆珠笔"] {
        assert!(labels.contains(&label), "画笔设置缺少 {label}: {labels:?}");
    }
    for label in ["钢笔", "荧光笔", "蜡笔", "激光笔"] {
        assert!(!labels.contains(&label), "笔型选项应在小卡片里：{label}");
    }
    assert!(
        !labels
            .iter()
            .any(|label| matches!(*label, "字体" | "字重" | "文字大小" | "文本对齐" | "文字色")),
        "{labels:?}"
    );
    assert!(app.canvas.controls.menu.right() < bounds.left() && bounds.right() < 640.0);
    assert!((bounds.center().x - 320.0).abs() < 1.0);
    for label in ["P", "E"] {
        let mark = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                _ => None,
            })
            .ok_or("工具快捷键角标未绘制")?;
        assert!(
            bounds.contains_rect(mark) && mark.top() >= bounds.center().y + 8.0,
            "角标 {label}：{mark:?}，工具栏：{bounds:?}"
        );
    }
    assert!(
        !labels
            .iter()
            .any(|label| label.contains("property_panel actual"))
    );
    let coarse = output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(t) if t.galley.text() == "粗" => {
                let pos = t.pos + t.galley.rect.center().to_vec2();
                assert!(
                    clipped.clip_rect.contains(pos),
                    "笔宽按钮被裁切 {pos:?} {:?}",
                    clipped.clip_rect
                );
                Some(pos)
            }
            _ => None,
        })
        .ok_or("画笔属性未显示笔宽")?;
    output.drop_without_applying_deltas();
    gesture(&mut app, coarse, coarse);
    assert_eq!(app.canvas.new_style.stroke_width, 3.0);
    assert!(app.style_editor.tool_draft().is_none());

    for y in [220.0, 250.0] {
        gesture(&mut app, pos2(360.0, y), pos2(520.0, y));
        assert_eq!(app.toolbar.active, Tool::Pen);
        assert!(
            app.session.selection().ids().is_empty(),
            "松手后笔迹不应被自动选中"
        );
    }
    let dot = pos2(440.0, 280.0);
    gesture(&mut app, dot, dot);
    assert!(app.session.selection().ids().is_empty());
    let ids: Vec<_> = app.session.doc().elements().iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 3);
    for (id, expected_len) in ids.iter().zip([2, 2, 1]) {
        let stroke = app.session.doc().elements().get(*id).ok_or("笔迹丢失")?;
        assert!(
            matches!(&stroke.kind, ElementKind::Stroke { points } if points.len() == expected_len)
        );
        assert_eq!(stroke.style.stroke_width, 3.0);
    }

    key(&mut app, Key::V);
    gesture(&mut app, dot, dot);
    let locked = ids[2];
    assert_eq!(app.session.selection().ids(), &[locked]);
    frame(&mut app, vec![]).drop_without_applying_deltas();
    let lock_button = pos2(bounds.left() + 24.0, bounds.center().y);
    gesture(&mut app, lock_button, lock_button);
    assert!(app.selection_is_locked());
    let original = app.session.doc().elements().get(locked).cloned();
    let locked_version = app.session.doc_version();
    gesture(&mut app, dot, pos2(490.0, 320.0));
    app.session.execute(Command::SetStyle {
        id: locked,
        style: Default::default(),
    });
    app.session.execute(Command::Delete { ids: vec![locked] });
    assert_eq!(app.session.doc_version(), locked_version);
    assert_eq!(app.session.doc().elements().get(locked), original.as_ref());

    key(&mut app, Key::E);
    assert_eq!(app.toolbar.active, Tool::Eraser);
    frame(&mut app, vec![]).drop_without_applying_deltas();
    let mut output = frame(&mut app, vec![]);
    output.textures_delta.clear();
    let large = output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(t) if t.galley.text() == "大" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        });
    output.drop_without_applying_deltas();
    let large = large.ok_or("橡皮面板应显示大小选项")?;
    gesture(&mut app, large, large);
    assert_eq!(app.canvas.eraser_radius, 24.0);
    gesture(&mut app, pos2(440.0, 185.0), pos2(440.0, 310.0));
    assert_eq!(app.session.doc().elements().iter().count(), 1);
    assert_eq!(app.session.doc().elements().get(locked), original.as_ref());
    app.session.undo();
    assert_eq!(app.session.doc().elements().iter().count(), 3);

    let path = app_temp_save_path("locked-ink");
    lineto_io::save(&path, app.session.doc())?;
    assert!(std::fs::read_to_string(&path)?.contains("\"version\": 4"));
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(path)?;
    assert_eq!(reopened.elements().get(locked), original.as_ref());
    app.session.load(reopened);
    key(&mut app, Key::V);
    gesture(&mut app, dot, dot);
    assert!(app.selection_is_locked());
    frame(&mut app, vec![]).drop_without_applying_deltas();
    gesture(&mut app, lock_button, lock_button);
    assert!(!app.selection_is_locked());
    app.session.execute(Command::Delete { ids: vec![locked] });
    assert!(app.session.doc().elements().get(locked).is_none());

    key(&mut app, Key::P);
    let visible_label = |app: &mut LineToIoApp, name| {
        let mut output = frame(app, vec![]);
        output.textures_delta.clear();
        let found = output.shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == name => {
                let pos = t.pos + t.galley.rect.center().to_vec2();
                item.clip_rect.contains(pos).then_some(pos)
            }
            _ => None,
        });
        output.drop_without_applying_deltas();
        found
    };
    let picker = visible_label(&mut app, "圆珠笔").ok_or("笔型入口不可见")?;
    gesture(&mut app, picker, picker);
    let popup = crate::style_editor::brush_popup_id();
    assert!(egui::Popup::is_id_open(&ctx, popup));
    for name in ["钢笔", "荧光笔", "蜡笔", "激光笔"] {
        let pos = visible_label(&mut app, name).ok_or("笔型选项不可见")?;
        assert!(pos.x > app.canvas.controls.panel.right() && pos.x < 640.0);
        assert!((0.0..400.0).contains(&pos.y));
    }
    let before = app.session.doc_version();
    let blank = pos2(540.0, 198.0);
    gesture(&mut app, blank, blank);
    assert!(!egui::Popup::is_id_open(&ctx, popup));
    assert_eq!(
        app.session.doc_version(),
        before,
        "点空白关小卡片时不应落笔"
    );
    gesture(&mut app, picker, picker);
    let crayon = visible_label(&mut app, "蜡笔").ok_or("蜡笔选项不可见")?;
    gesture(&mut app, crayon, crayon);
    assert!(!egui::Popup::is_id_open(&ctx, popup));
    let brush_style = app.canvas.new_style.clone();
    assert_eq!(brush_style.brush.kind, lineto_doc::BrushKind::Crayon);
    assert!(visible_label(&mut app, "荧光笔").is_none());
    assert!(visible_label(&mut app, "蜡笔").is_some());
    gesture(&mut app, pos2(360.0, 310.0), pos2(520.0, 310.0));
    let path = app_temp_save_path("crayon-ink");
    lineto_io::save(&path, app.session.doc())?;
    assert!(std::fs::read_to_string(&path)?.contains("\"version\": 5"));
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(path)?;
    assert!(reopened.elements().iter().any(|e| e.style == brush_style));
    Ok(())
}

#[test]
fn brush_panel_docks_resizes_and_opens_popups_inside_the_workspace() -> Result<(), String> {
    use egui::{Event, Modifiers, PointerButton, pos2, vec2};
    use lineto_io::settings::BrushPanelPosition::{Bottom, Left, Right};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    app.toolbar.active = Tool::Pen;
    let small = vec2(640.0, 400.0);
    let frame = |app: &mut LineToIoApp, events| workspace_frame_at_size(&ctx, app, small, events);
    let label = |app: &mut LineToIoApp, name: &str| {
        let output = frame(app, vec![]);
        let mut clipped = None;
        let pos = output.shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == name => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                clipped = Some((rect, item.clip_rect));
                item.clip_rect.contains_rect(rect).then_some(rect.center())
            }
            _ => None,
        });
        output.drop_without_applying_deltas();
        pos.ok_or_else(|| format!("画笔卡片未完整显示 {name}: {clipped:?}"))
    };
    let gesture = |app: &mut LineToIoApp, from, to| {
        for (pos, pressed) in [(from, Some(true)), (to, None), (to, Some(false))] {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            frame(app, events).drop_without_applying_deltas();
        }
        frame(app, vec![]).drop_without_applying_deltas();
    };
    for _ in 0..3 {
        frame(&mut app, vec![]).drop_without_applying_deltas();
    }
    let slim = app.canvas.controls.panel;
    assert!((slim.width() - 144.0).abs() < 1.0, "{slim:?}");
    let grip = pos2(slim.right() - 5.0, slim.center().y);
    gesture(&mut app, grip, grip + vec2(32.0, 0.0));
    let resized = app.canvas.controls.panel;
    assert!(
        (resized.width() - slim.width() - 32.0).abs() < 1.0,
        "{resized:?}"
    );
    let wide_button = label(&mut app, "宽版")?;
    gesture(&mut app, wide_button, wide_button);
    let wide = app.canvas.controls.panel;
    assert!((wide.width() - 248.0).abs() < 1.0, "{wide:?}");
    let slim_button = label(&mut app, "细长")?;
    gesture(&mut app, slim_button, slim_button);
    assert!((app.canvas.controls.panel.width() - resized.width()).abs() < 0.5);
    let corner = resized.right_bottom() - vec2(5.0, 5.0);
    gesture(&mut app, corner, corner + vec2(20.0, -25.0));
    let smaller = app.canvas.controls.panel;
    assert!(
        (smaller.width() - resized.width() - 20.0).abs() < 1.0,
        "{smaller:?} / {resized:?}"
    );
    assert!((smaller.height() - resized.height() + 25.0).abs() < 1.0);

    for position in [Right, Bottom, Left] {
        app.preferences.canvas.brush_panel_position = position;
        for _ in 0..3 {
            frame(&mut app, vec![]).drop_without_applying_deltas();
        }
        let controls = app.canvas.controls;
        let panel = controls.panel;
        assert!(Rect::from_min_size(egui::Pos2::ZERO, small).contains_rect(panel));
        assert!(panel.bottom() < controls.zoom.top().min(controls.history.top()));
        match position {
            Right => assert!(panel.right() > small.x - 20.0),
            Bottom => {
                assert!((panel.center().x - small.x / 2.0).abs() < 1.0, "{panel:?}");
                assert!(panel.height() < 160.0, "{panel:?}");
                let headings = ["笔型", "笔宽", "笔迹颜色", "不透明度"];
                let baseline = label(&mut app, headings[0])?.y;
                for heading in headings {
                    let y = label(&mut app, heading)?.y;
                    assert!((baseline - y).abs() < 2.0, "{heading}: {baseline} / {y}");
                }
            }
            Left => assert!(panel.left() < 20.0),
        }
        let picker = label(&mut app, "圆珠笔")?;
        gesture(&mut app, picker, picker);
        let option = label(&mut app, "荧光笔")?;
        let assert_popup = |name: &str, point: egui::Pos2| match position {
            Right => assert!(point.x < panel.left(), "{name}: {point:?}, {panel:?}"),
            Bottom => assert!(point.y < panel.top(), "{name}: {point:?}, {panel:?}"),
            Left => assert!(point.x > panel.right(), "{name}: {point:?}, {panel:?}"),
        };
        assert_popup("笔型", option);
        gesture(&mut app, panel.center(), panel.center());
        let color = crate::color_picker::brush_swatch_id("笔迹颜色");
        if position != Bottom {
            frame(
                &mut app,
                vec![
                    Event::PointerMoved(panel.center()),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -150.0),
                        modifiers: Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                    },
                ],
            )
            .drop_without_applying_deltas();
            for _ in 0..4 {
                frame(&mut app, vec![]).drop_without_applying_deltas();
            }
        }
        let trigger = ctx
            .read_response(color.with("trigger"))
            .ok_or("找不到色盘入口")?;
        let swatch = trigger.rect.center();
        gesture(&mut app, swatch, swatch);
        assert!(
            egui::Popup::is_id_open(&ctx, color),
            "{position:?}, {swatch:?}, {panel:?}, {:?}",
            trigger.interact_rect
        );
        let popup = ctx
            .memory(|memory| memory.area_rect(color))
            .ok_or("找不到色盘的边框")?;
        let nearest_edge = match position {
            Right => popup.right_center(),
            Bottom => popup.center_bottom(),
            Left => popup.left_center(),
        };
        assert_popup("色盘边框", nearest_edge);
        let blank = pos2(if position == Left { 600.0 } else { 35.0 }, 95.0);
        gesture(&mut app, blank, blank);
        assert!(!egui::Popup::is_id_open(&ctx, color), "{position:?}");
        assert!(
            app.session.doc().is_empty(),
            "调整卡片和操作浮层时不能误落笔"
        );
        if position == Bottom {
            let preset = label(&mut app, "粗")?;
            gesture(&mut app, preset, preset);
            assert_eq!(
                app.canvas.new_style.stroke_width,
                lineto_io::settings::DEFAULT_STROKE_SHORTCUTS[2],
            );
            let advanced = label(&mut app, "运笔与填充")?;
            gesture(&mut app, advanced, advanced);
            assert!(
                crate::style_editor::brush_popup_open(&ctx),
                "运笔面板没有展开: {advanced:?}, {panel:?}"
            );
            let scroll_advanced = |app: &mut LineToIoApp| -> Result<(), String> {
                let popup = ctx
                    .memory(|m| m.area_rect(egui::Id::new("brush_advanced_popup")))
                    .ok_or("找不到运笔面板")?;
                frame(
                    app,
                    vec![
                        Event::PointerMoved(popup.center()),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, -160.0),
                            modifiers: Modifiers::NONE,
                            phase: egui::TouchPhase::Move,
                        },
                    ],
                )
                .drop_without_applying_deltas();
                for _ in 0..4 {
                    frame(app, vec![]).drop_without_applying_deltas();
                }
                Ok(())
            };
            if label(&mut app, "纯色").is_err() {
                scroll_advanced(&mut app)?;
            }
            let fill = label(&mut app, "纯色")?;
            assert_popup("填充", fill);
            gesture(&mut app, fill, fill);
            scroll_advanced(&mut app)?;
            let fill_id = crate::color_picker::brush_swatch_id("填充色");
            let swatch = ctx
                .read_response(fill_id.with("trigger"))
                .ok_or("找不到填充色盘入口")?
                .rect
                .center();
            gesture(&mut app, swatch, swatch);
            assert!(egui::Popup::is_id_open(&ctx, fill_id), "填充色盘应独立展开");
            let picker = ctx
                .memory(|m| m.area_rect(fill_id))
                .ok_or("缺少填充色盘布局")?;
            assert_popup("填充色盘", picker.center());
            gesture(&mut app, blank, blank);
            assert!(!crate::style_editor::brush_popup_open(&ctx));
            assert!(app.session.doc().is_empty());
        }
    }
    let wide_screen = vec2(2560.0, 1056.0);
    workspace_frame_at_size(&ctx, &mut app, wide_screen, vec![]).drop_without_applying_deltas();
    assert!((app.canvas.controls.panel.width() - smaller.width()).abs() < 1.0);
    app.preferences.canvas.brush_panel_position = Bottom;
    for _ in 0..3 {
        workspace_frame_at_size(&ctx, &mut app, wide_screen, vec![]).drop_without_applying_deltas();
    }
    let panel = app.canvas.controls.panel;
    assert!((panel.center().x - wide_screen.x / 2.0).abs() < 1.0);
    assert!(panel.width() < 640.0 && panel.height() < 160.0, "{panel:?}");
    Ok(())
}

#[test]
fn tool_panels_drag_snap_and_keep_the_canvas_ink_unchanged() -> Result<(), String> {
    use egui::{Event, Modifiers, PointerButton, pos2, vec2};
    use lineto_io::settings::BrushPanelPosition::{Left, Right};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    let screen = vec2(1100.0, 720.0);
    let frame = |app: &mut LineToIoApp, pos, button| {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = button {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        workspace_frame_at_size(&ctx, app, screen, events).drop_without_applying_deltas();
    };
    let snap_target = || {
        ctx.data(|d| {
            let audit =
                d.get_temp::<crate::ui_diagnostics::LayoutAudit>(egui::Id::new("ui_layout_audit"))?;
            audit
                .nodes()
                .iter()
                .find(|node| node.id == "tool_panel_snap_target")
                .map(|node| node.actual)
        })
    };
    let header = |app: &LineToIoApp, name| {
        ctx.read_response(egui::Id::new(name).with("move"))
            .map(|r| r.rect.center())
            .unwrap_or_else(|| app.canvas.controls.panel.left_top() + vec2(36.0, 22.0))
    };

    app.toolbar.active = Tool::Pen;
    app.preferences.canvas.brush_panel_position = Right;
    for _ in 0..3 {
        workspace_frame_at_size(&ctx, &mut app, screen, vec![]).drop_without_applying_deltas();
    }
    let pen = app.canvas.controls.panel;
    assert!(pen.height() < 440.0, "画笔折叠时留白过多：{pen:?}");
    let start = header(&app, "brush_properties");
    frame(&mut app, start, Some(true));
    frame(&mut app, pos2(960.0, 400.0), None);
    assert!(snap_target().is_none(), "卡片仍在画布内侧时不应吸附");
    frame(&mut app, pos2(1050.0, 400.0), None);
    assert!(snap_target().is_some(), "右侧吸附不应要求鼠标贴住窗口边缘");
    frame(&mut app, pos2(1078.0, 400.0), None);
    let right = snap_target().ok_or("靠近右边后没有显示吸附预览")?;
    assert!(right.right() > 1080.0);
    frame(&mut app, pos2(1078.0, 710.0), None);
    assert_eq!(snap_target(), Some(right), "角落不应来回切换");
    frame(&mut app, pos2(945.0, 710.0), None);
    let bottom = snap_target().ok_or("离开右侧后应切换到底边")?;
    assert!((bottom.center().x - screen.x / 2.0).abs() < 1.0);
    frame(&mut app, pos2(600.0, 455.0), None);
    assert!(snap_target().is_none(), "离开吸附距离以后预览应消失");
    let middle = pos2(500.0, 300.0);
    frame(&mut app, middle, None);
    assert!(app.canvas.controls.panel.contains(middle));
    frame(&mut app, middle, Some(false));
    frame(&mut app, middle, None);
    let floating = app.canvas.controls.panel;
    assert!(
        floating.left() > 400.0 && floating.right() < 700.0,
        "{floating:?}"
    );

    let start = header(&app, "brush_properties");
    let bottom_edge = pos2(600.0, app.canvas.controls.zoom.top() - 64.0);
    frame(&mut app, start, Some(true));
    frame(&mut app, bottom_edge, None);
    let preview = snap_target().ok_or("缺少横向卡片落点")?;
    let grip = app.canvas.controls.panel.min + (start - floating.min);
    assert!(
        (grip - bottom_edge).length() < 2.0,
        "{grip:?} / {bottom_edge:?}"
    );
    frame(&mut app, bottom_edge + vec2(6.0, -4.0), None);
    assert_eq!(snap_target(), Some(preview), "吸附范围内移动不应改变落点");
    frame(&mut app, bottom_edge, Some(false));
    let docked = app.canvas.controls.panel;
    let controls = app.canvas.controls;
    assert!((docked.center().x - screen.x / 2.0).abs() < 1.0);
    assert!(docked.bottom() < controls.zoom.top().min(controls.history.top()));
    assert!(
        (docked.min - preview.min).length() < 2.0,
        "{docked:?} / {preview:?}"
    );
    assert!(
        (docked.size() - preview.size()).length() < 2.0,
        "{docked:?} / {preview:?}"
    );
    assert!(app.session.doc().is_empty(), "拖动画笔卡片时不能误画");

    frame(&mut app, bottom_edge, None);
    let start = header(&app, "brush_properties");
    let left_edge = pos2(5.0, 390.0);
    frame(&mut app, start, Some(true));
    frame(&mut app, left_edge, None);
    let preview = snap_target().ok_or("缺少纵向卡片落点")?;
    frame(&mut app, left_edge, Some(false));
    frame(&mut app, left_edge, None);
    let docked = app.canvas.controls.panel;
    assert!(
        (docked.min - preview.min).length() < 2.0,
        "{docked:?} / {preview:?}"
    );
    assert!(
        (docked.size() - preview.size()).length() < 2.0,
        "{docked:?} / {preview:?}"
    );

    let from = pos2(400.0, 292.0);
    let to = pos2(660.0, 322.0);
    frame(&mut app, from, Some(true));
    frame(&mut app, to, None);
    frame(&mut app, to, Some(false));
    assert_eq!(app.session.doc().elements().len(), 1);
    app.toolbar.active = Tool::Eraser;
    app.preferences.canvas.brush_panel_position = Left;
    for _ in 0..3 {
        frame(&mut app, to, None);
    }
    let eraser = app.canvas.controls.panel;
    assert!(
        eraser.width() < 175.0 && eraser.height() < 205.0,
        "{eraser:?}"
    );
    let grip = pos2(eraser.right() - 5.0, eraser.center().y);
    frame(&mut app, grip, Some(true));
    frame(&mut app, to, None);
    frame(&mut app, to, Some(false));
    frame(&mut app, to, None);
    let wider = app.canvas.controls.panel;
    assert!((wider.width() - 184.0).abs() < 1.0, "{wider:?}");
    assert!(wider.height() < 205.0, "{wider:?}");

    let start = header(&app, "eraser_properties");
    let right_edge = pos2(1095.0, 310.0);
    frame(&mut app, start, Some(true));
    frame(&mut app, to, None);
    frame(&mut app, right_edge, None);
    let preview = snap_target().ok_or("橡皮擦没有显示右侧吸附预览")?;
    frame(&mut app, right_edge, Some(false));
    frame(&mut app, right_edge, None);
    let docked = app.canvas.controls.panel;
    assert!((docked.center() - preview.center()).length() < 2.0);
    assert_eq!(
        app.session.doc().elements().len(),
        1,
        "拖动或拉伸橡皮卡片时不能擦到画布"
    );
    Ok(())
}

#[test]
fn all_property_cards_resize_drag_and_paint_the_actual_snap_target() -> Result<(), String> {
    use egui::{Event, Modifiers, PointerButton, pos2, vec2};
    use lineto_io::settings::BrushPanelPosition::{Bottom, Left, Right};

    for (tool, panel_name, size) in [
        (
            Tool::Place(ShapeKind::Rect),
            "object_properties",
            vec2(1100.0, 720.0),
        ),
        (Tool::Connect, "object_properties", vec2(640.0, 400.0)),
        (Tool::Text, "object_properties", vec2(1800.0, 720.0)),
        (Tool::Select, "object_properties", vec2(640.0, 400.0)),
        (Tool::Pen, "brush_properties", vec2(1100.0, 720.0)),
        (Tool::Eraser, "eraser_properties", vec2(640.0, 400.0)),
    ] {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.ensure_fonts(&ctx);
        if tool == Tool::Select {
            app.session.execute(lineto_engine::Command::AddShape {
                kind: ShapeKind::Rect,
                bounds: lineto_geom::Rect::new(285.0, 110.0, 395.0, 208.0),
                style: Default::default(),
            });
        }
        let before = app.session.doc_version();
        app.preferences.canvas.brush_panel_position = Bottom;
        app.toolbar.active = tool;
        let frame = |app: &mut LineToIoApp, pos, pressed| {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            workspace_frame_at_size(&ctx, app, size, events)
        };
        let header = || {
            ctx.read_response(egui::Id::new(panel_name).with("move"))
                .map(|response| response.rect.center())
                .ok_or_else(|| format!("{tool:?} 缺少标题拖动区"))
        };
        let rendered_target = |out: &egui::FullOutput| {
            let brand = crate::ui_style::color(lineto_theme::Theme::light().palette.brand);
            let mut previews = out.shapes.iter().filter_map(|item| match &item.shape {
                egui::Shape::Rect(shape)
                    if shape.stroke == egui::Stroke::new(1.0, brand.gamma_multiply(0.35))
                        && shape.fill == brand.gamma_multiply(0.09)
                        && item.clip_rect.contains_rect(shape.rect) =>
                {
                    Some(shape.rect)
                }
                _ => None,
            });
            let target = previews.next();
            assert!(previews.next().is_none(), "{tool:?} 重复绘制了预览");
            assert!(
                !out.shapes.iter().any(|item| {
                    matches!(&item.shape, egui::Shape::Rect(shape)
                    if (shape.fill == brand.gamma_multiply(0.09) && Some(shape.rect) != target)
                        || shape.fill == brand.gamma_multiply(0.34))
                }),
                "{tool:?} 仍绘制了整条边或模糊阴影"
            );
            target
        };
        let blank = pos2(size.x / 2.0, size.y / 2.0);
        for _ in 0..3 {
            frame(&mut app, blank, None).drop_without_applying_deltas();
        }
        let notice_before_drag = app.file_notice.clone();
        let bottom = app.canvas.controls.panel;
        let floor = app.canvas.controls.zoom.top() - 12.0;
        assert!((bottom.bottom() - floor).abs() < 2.0, "{tool:?} {bottom:?}");
        assert!(
            (bottom.center().x - blank.x).abs() < 1.0,
            "{tool:?} {bottom:?}"
        );

        let start = header()?;
        frame(&mut app, start, Some(true)).drop_without_applying_deltas();
        let right_edge = pos2(size.x - 8.0, size.y * 0.4);
        let out = frame(&mut app, right_edge, None);
        let target = rendered_target(&out);
        out.drop_without_applying_deltas();
        let target = target.ok_or_else(|| format!("{tool:?} 右侧没有画出落点预览"))?;
        frame(&mut app, right_edge, Some(false)).drop_without_applying_deltas();
        let out = frame(&mut app, right_edge, None);
        assert!(rendered_target(&out).is_none(), "{tool:?} 松手后预览仍在");
        out.drop_without_applying_deltas();
        let right = app.canvas.controls.panel;
        assert!(
            (right.min - target.min).length() < 2.5,
            "{tool:?} {right:?} / {target:?}"
        );
        assert!(
            (right.size() - target.size()).length() < 2.5,
            "{tool:?} {right:?} / {target:?}"
        );

        let start = header()?;
        let over_bottom_controls = app.canvas.controls.zoom.center();
        frame(&mut app, start, Some(true)).drop_without_applying_deltas();
        frame(&mut app, over_bottom_controls, None).drop_without_applying_deltas();
        assert!(
            app.layout_warning_shown.is_none(),
            "{tool:?} 快速拖过底栏: {:?}",
            app.layout_warning_shown
        );
        frame(&mut app, right_edge, Some(false)).drop_without_applying_deltas();
        frame(&mut app, right_edge, None).drop_without_applying_deltas();

        let grip = right.left_bottom() + vec2(5.0, -5.0);
        let resize = grip + vec2(-24.0, -28.0);
        for (point, button) in [
            (grip, Some(true)),
            (resize, None),
            (resize, Some(false)),
            (resize, None),
        ] {
            frame(&mut app, point, button).drop_without_applying_deltas();
        }
        let adjusted = app.canvas.controls.panel;
        assert!(
            adjusted.width() > right.width() + 8.0,
            "{tool:?}: {right:?} → {adjusted:?}"
        );
        assert!(
            adjusted.height() < right.height() - 5.0,
            "{tool:?}: {right:?} → {adjusted:?}"
        );

        let start = header()?;
        frame(&mut app, start, Some(true)).drop_without_applying_deltas();
        let bottom_edge = pos2(size.x * 0.43, floor - 36.0);
        let out = frame(&mut app, bottom_edge, None);
        let target = rendered_target(&out);
        out.drop_without_applying_deltas();
        let target = target.ok_or_else(|| format!("{tool:?} 到缩放栏上方时没有画出底部预览"))?;
        frame(&mut app, bottom_edge, Some(false)).drop_without_applying_deltas();
        frame(&mut app, bottom_edge, None).drop_without_applying_deltas();
        let landed = app.canvas.controls.panel;
        assert!(
            (landed.min - target.min).length() < 2.5,
            "{tool:?} {landed:?} / {target:?}"
        );
        assert!(
            (landed.size() - target.size()).length() < 2.5,
            "{tool:?} {landed:?} / {target:?}"
        );
        let corner = landed.right_top() + vec2(-5.0, 5.0);
        for (point, button) in [
            (corner, Some(true)),
            (corner + vec2(-190.0, -240.0), None),
            (corner + vec2(95.0, 100.0), None),
            (corner + vec2(-190.0, -260.0), None),
            (corner + vec2(95.0, 50.0), Some(false)),
            (blank, None),
        ] {
            frame(&mut app, point, button).drop_without_applying_deltas();
            assert!(
                app.layout_warning_shown.is_none(),
                "{tool:?} {point:?}: {:?}",
                app.layout_warning_shown
            );
            let panel = app.canvas.controls.panel;
            assert!(panel.bottom() <= floor + 0.5, "{tool:?} {panel:?}");
        }
        let mode_button = |app: &mut LineToIoApp, label: &str| {
            let out = frame(app, blank, None);
            let point = out.shapes.iter().find_map(|item| {
                let egui::Shape::Text(text) = &item.shape else {
                    return None;
                };
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                (text.galley.text() == label && item.clip_rect.contains_rect(rect))
                    .then_some(rect.center())
            });
            out.drop_without_applying_deltas();
            point.ok_or_else(|| format!("{tool:?} 缺少 {label} 按钮"))
        };
        let click = |app: &mut LineToIoApp, at| {
            frame(app, at, Some(true)).drop_without_applying_deltas();
            frame(app, at, Some(false)).drop_without_applying_deltas();
            for _ in 0..3 {
                frame(app, blank, None).drop_without_applying_deltas();
            }
        };
        for position in [Bottom, Left, Right] {
            app.preferences.canvas.brush_panel_position = position;
            for _ in 0..3 {
                frame(&mut app, blank, None).drop_without_applying_deltas();
            }
            if let Ok(wide) = mode_button(&mut app, "宽版") {
                click(&mut app, wide);
            }
            let wide = app.canvas.controls.panel;
            let compact = mode_button(&mut app, "细长")?;
            click(&mut app, compact);
            let slim = app.canvas.controls.panel;
            assert!(
                slim.width() + 8.0 < wide.width(),
                "{tool:?} {position:?}: {wide:?} → {slim:?}"
            );
            assert!(
                app.layout_warning_shown.is_none(),
                "{tool:?} {position:?}: {:?}",
                app.layout_warning_shown
            );
            let expand = mode_button(&mut app, "宽版")?;
            click(&mut app, expand);
            assert!((app.canvas.controls.panel.width() - wide.width()).abs() < 1.0);

            if position != Bottom {
                let panel = app.canvas.controls.panel;
                let dir = if position == Left { 1.0 } else { -1.0 };
                let edge = if position == Left {
                    panel.right()
                } else {
                    panel.left()
                };
                let grip = pos2(edge - dir * 5.0, panel.center().y);
                let min = grip - vec2(dir * (panel.width() - 145.0), 0.0);
                frame(&mut app, grip, Some(true)).drop_without_applying_deltas();
                frame(&mut app, min, None).drop_without_applying_deltas();
                assert!(
                    app.canvas.controls.panel.width() <= 146.0,
                    "{tool:?} {position:?}"
                );
                frame(&mut app, min + vec2(dir * 3.0, 0.0), Some(false))
                    .drop_without_applying_deltas();
                assert!((app.canvas.controls.panel.width() - 148.0).abs() < 1.0);
                assert!(
                    app.layout_warning_shown.is_none(),
                    "{tool:?} {position:?}: {:?}",
                    app.layout_warning_shown
                );
                if tool == Tool::Place(ShapeKind::Rect) && position == Left {
                    let stroke = mode_button(&mut app, "粗")?;
                    click(&mut app, stroke);
                    assert_eq!(
                        app.canvas.new_style.stroke_width,
                        lineto_io::settings::DEFAULT_STROKE_SHORTCUTS[2],
                    );
                }
                let expand = mode_button(&mut app, "宽版")?;
                click(&mut app, expand);
                assert!((app.canvas.controls.panel.width() - wide.width()).abs() < 1.0);
            }
        }
        assert_eq!(app.file_notice, notice_before_drag, "{tool:?}");
        assert_eq!(
            app.session.doc_version(),
            before,
            "{tool:?} 拖卡片影响了文档"
        );
    }
    Ok(())
}

#[test]
fn layer_buttons_move_the_selected_object_and_survive_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    let mut ids = Vec::new();
    for kind in [ShapeKind::Rect, ShapeKind::Ellipse, ShapeKind::Diamond] {
        app.session.execute(lineto_engine::Command::AddShape {
            kind,
            bounds: lineto_geom::Rect::new(390., 210., 590., 370.),
            style: Default::default(),
        });
        ids.push(app.session.selection().ids()[0]);
    }
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let label = workspace_label(&ctx, &mut app, "图层");
    let panel = app.canvas.controls.panel;
    let id = ids[2];
    for (column, expected) in [(0, 0), (2, 1), (3, 2), (1, 1)] {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        let x = panel.left() + 40.0 + column as f32 * 56.0;
        workspace_click(&ctx, &mut app, egui::pos2(x, label.y + 30.0));
        assert_eq!(
            app.session.doc().elements().position(id),
            Some(expected),
            "column {column}"
        );
    }
    let path = app_temp_save_path("layer-order");
    lineto_io::save(&path, app.session.doc())?;
    let reopened = lineto_io::open(&path)?;
    assert_eq!(reopened.elements().position(id), Some(1));
    std::fs::remove_file(path)?;
    app.session.undo();
    assert_eq!(app.session.doc().elements().position(id), Some(2));
    app.session.redo();
    assert_eq!(app.session.doc().elements().position(id), Some(1));
    Ok(())
}

#[test]
fn new_tool_defaults_apply_to_created_object_without_changing_old_selection() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Ellipse,
        bounds: lineto_geom::Rect::new(700.0, 400.0, 850.0, 500.0),
        style: lineto_doc::Style::default(),
    });
    let old = app.session.selection().ids()[0];
    app.toolbar.active = Tool::Place(ShapeKind::Rect);
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let coarse = workspace_label(&ctx, &mut app, "粗");
    workspace_click(&ctx, &mut app, coarse);
    assert_eq!(
        app.tool_styles
            .get(Tool::Place(ShapeKind::Rect))
            .stroke_width,
        1.5,
        "未应用仍是草稿"
    );
    workspace_click(&ctx, &mut app, egui::pos2(810.0, 540.0));
    assert_eq!(
        app.tool_styles
            .get(Tool::Place(ShapeKind::Rect))
            .stroke_width,
        3.0
    );
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(old)
            .map(|e| e.style.stroke_width),
        Some(1.5)
    );
    // 同一完整工作区中创建，读回文档而非只检查草稿。
    let a = egui::pos2(350.0, 200.0);
    let b = egui::pos2(580.0, 350.0);
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(a),
            egui::Event::PointerButton {
                pos: a,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    )
    .drop_without_applying_deltas();
    workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(b)])
        .drop_without_applying_deltas();
    workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::PointerButton {
            pos: b,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    )
    .drop_without_applying_deltas();
    let new = app.session.selection().ids()[0];
    assert_ne!(new, old);
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(new)
            .map(|e| e.style.stroke_width),
        Some(3.0)
    );
    for tool in [
        Tool::Connect,
        Tool::Text,
        Tool::Place(ShapeKind::Ellipse),
        Tool::Place(ShapeKind::Diamond),
        Tool::Place(ShapeKind::RoundedRect),
        Tool::Place(ShapeKind::Terminator),
    ] {
        app.toolbar.active = tool;
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        assert_eq!(
            app.canvas.new_style.stroke_width, 1.5,
            "{tool:?} 不继承矩形粗细"
        );
    }
    app.toolbar.active = Tool::Place(ShapeKind::Rect);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    assert_eq!(app.canvas.new_style.stroke_width, 3.0);
    app.session.undo();
    assert!(app.session.doc().elements().get(new).is_none());
    assert!(app.session.doc().elements().get(old).is_some());
}
#[test]
fn clicking_tools_updates_sidebar_immediately_and_main_menu_is_separate() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Ellipse,
        bounds: lineto_geom::Rect::new(700.0, 400.0, 850.0, 500.0),
        style: lineto_doc::Style::default(),
    });
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let arrow = workspace_label(&ctx, &mut app, "A");
    workspace_click(&ctx, &mut app, arrow);
    assert_eq!(app.toolbar.active, Tool::Connect);
    workspace_label(&ctx, &mut app, "新建箭头");
    let mut out = workspace_frame(&ctx, &mut app, vec![]);
    out.textures_delta.clear();
    assert!(!out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Text(t) if ["字体","填充","文字大小","收起"].contains(&t.galley.text()))));
    out.drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
    workspace_label(&ctx, &mut app, "视图");
    let mut out = workspace_frame(&ctx, &mut app, vec![]);
    out.textures_delta.clear();
    assert!(
        !out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="放大")),
        "先显示菜单分类"
    );
    out.drop_without_applying_deltas();
    let view = workspace_label(&ctx, &mut app, "视图");
    workspace_click(&ctx, &mut app, view);
    let zoom = workspace_label(&ctx, &mut app, "放大");
    assert!(zoom.x > view.x + 100.0, "视图应向侧边展开而非替换根菜单");
    workspace_label(&ctx, &mut app, "命令查找");
    let before = app.canvas.zoom;
    workspace_click(&ctx, &mut app, zoom);
    assert!(app.canvas.zoom > before);
    assert_eq!(app.toolbar.active, Tool::Connect);
    workspace_label(&ctx, &mut app, "新建箭头");
}

#[test]
fn chrome_text_uses_readable_sizes_at_native_dpi_without_changing_document_text() {
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.ensure_fonts(&ctx);
        let run = |app: &mut LineToIoApp, events| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 400.0),
                )),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(dpi);
            ctx.run_ui(input, |ui| app.show_contents(ui))
        };
        for _ in 0..3 {
            run(&mut app, vec![]).drop_without_applying_deltas();
        }
        let pos = egui::pos2(34.0, 34.0);
        for pressed in [true, false] {
            run(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
        run(&mut app, vec![]).drop_without_applying_deltas();
        let mut out = run(&mut app, vec![]);
        out.textures_delta.clear();
        assert!((out.pixels_per_point - dpi).abs() < 0.01);
        for (label, size) in [("命令查找", 14.0), ("Ctrl+K", 12.0)] {
            assert!(out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()==label&&t.galley.job.sections.iter().all(|s|s.format.font_id.size==size))),"{label} 应使用 {size} 点，DPI={dpi}");
        }
        out.drop_without_applying_deltas();
        assert_eq!(lineto_doc::Style::default().font_size, 14.0);
    }
}

/// Frame 以 Shape::Vec 批量提交阴影及背景，视觉断言需要展开绘制树。
pub(super) fn painted_shapes(out: &egui::FullOutput) -> Vec<&egui::Shape> {
    fn collect<'a>(shape: &'a egui::Shape, into: &mut Vec<&'a egui::Shape>) {
        if let egui::Shape::Vec(children) = shape {
            for child in children {
                collect(child, into);
            }
        } else {
            into.push(shape);
        }
    }
    let mut shapes = Vec::new();
    for clipped in &out.shapes {
        collect(&clipped.shape, &mut shapes);
    }
    shapes
}

/// 字体候选弹层开着的状态下点「应用」，必须真正提交填充色。
///
/// 复现过的缺陷：候选列表向下展开盖住页脚，那一下点击落在字体行上，
/// 只改了字体草稿、应用没有执行，用户看到的就是「应用完全不起作用」。
#[test]
fn blank_click_commits_shape_appearance_as_one_undo_step() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(360.0, 180.0, 560.0, 320.0),
        style: lineto_doc::Style::default(),
    });
    let id = app.session.selection().ids()[0];
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let coarse = workspace_label(&ctx, &mut app, "粗");
    workspace_click(&ctx, &mut app, coarse);
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.stroke_width),
        Some(1.5)
    );
    assert_eq!(app.session.selection().ids(), &[id]);
    workspace_click(&ctx, &mut app, egui::pos2(820.0, 530.0));
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.stroke_width),
        Some(3.0)
    );
    app.session.undo();
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(id)
            .map(|e| e.style.stroke_width),
        Some(1.5)
    );
}

fn begin_font_card(app: &mut LineToIoApp, style: lineto_doc::Style) {
    app.canvas.text_editor.begin(
        None,
        lineto_geom::Rect::new(355.0, 180.0, 580.0, 320.0),
        "编辑中的文字".into(),
        style,
    );
}

#[test]
fn font_picker_searches_system_fonts_and_returns_focus_to_text() -> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    begin_font_card(&mut app, lineto_doc::Style::default());
    app.font_choices
        .system
        .extend((0..8).map(|i| lineto_doc::FontFamily::Installed(format!("System Font {i}"))));
    let shown = |app: &mut LineToIoApp, label: &str| {
        let mut out = workspace_frame(&ctx, app, vec![]);
        let pos = out.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let pos = t.pos + t.galley.rect.center().to_vec2();
                shape.clip_rect.contains(pos).then_some(pos)
            }
            _ => None,
        });
        out.textures_delta.clear();
        out.drop_without_applying_deltas();
        pos
    };
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let picker = workspace_label(&ctx, &mut app, "Noto Sans SC");
    workspace_click(&ctx, &mut app, picker);
    let serif = shown(&mut app, "Noto Serif SC").ok_or("随包宋体候选可见")?;
    let bytes = app
        .font_loader
        .as_ref()
        .ok_or("缺少字体加载器")?
        .loaded_bytes;
    workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(serif)])
        .drop_without_applying_deltas();
    let loader = app.font_loader.as_ref().ok_or("缺少字体加载器")?;
    assert!(loader.pending().is_none());
    assert_eq!(loader.loaded_bytes, bytes);
    assert_eq!(shown(&mut app, "Noto Serif SC"), Some(serif));
    assert!(shown(&mut app, "系统字体").is_none());
    assert!(shown(&mut app, "点空白处完成").is_none());
    assert!(serif.x > app.canvas.controls.panel.right());
    workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text("system font 0".into())],
    )
    .drop_without_applying_deltas();
    let family = shown(&mut app, "System Font 0").ok_or("搜索未找到系统字体")?;
    let tag = shown(&mut app, "系统").ok_or("缺少系统标记")?;
    assert!(tag.x > family.x && (family.y - tag.y).abs() < 1.);
    assert!(shown(&mut app, "Noto Serif SC").is_none());
    workspace_click(&ctx, &mut app, family);
    assert!(
        app.canvas
            .text_editor
            .font_styles()
            .any(|(f, _)| crate::fonts::label(f) == "System Font 0")
    );
    assert!(!egui::Popup::is_id_open(
        &ctx,
        crate::style_editor::font_popup_id()
    ));
    let picker = workspace_label(&ctx, &mut app, "System Font 0");
    workspace_click(&ctx, &mut app, picker);
    assert!(shown(&mut app, "Noto Serif SC").is_some());
    workspace_frame(
        &ctx,
        &mut app,
        app_key(egui::Modifiers::NONE, egui::Key::Escape),
    )
    .drop_without_applying_deltas();
    assert!(!egui::Popup::is_id_open(
        &ctx,
        crate::style_editor::font_popup_id()
    ));
    workspace_frame(&ctx, &mut app, vec![egui::Event::Text("继续".into())])
        .drop_without_applying_deltas();
    let out = workspace_frame(&ctx, &mut app, vec![]);
    assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("继续") && !t.galley.text().contains("system font 0"))));
    out.drop_without_applying_deltas();
    assert!(app.canvas.text_editor.is_open());
    Ok(())
}

#[test]
fn font_list_scrolls_with_wheel_and_keeps_unapplied_draft() -> Result<(), &'static str> {
    use lineto_doc::FontFamily;
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    begin_font_card(&mut app, lineto_doc::Style::default());
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let switch = workspace_label(&ctx, &mut app, "Noto Sans SC");
    workspace_click(&ctx, &mut app, switch);
    let mut time = ctx.input(|i| i.time);
    let mut frame = |app: &mut LineToIoApp, events: Vec<egui::Event>| {
        time += 0.016;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                time: Some(time),
                predicted_dt: 0.016,
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let viewport = |id: &str| {
        ctx.data(|d| {
            d.get_temp::<crate::ui_diagnostics::LayoutAudit>(egui::Id::new("ui_layout_audit"))
        })
        .and_then(|audit| {
            audit
                .nodes()
                .iter()
                .find(|node| node.id == id)
                .map(|node| node.allocated)
        })
    };
    let visible_pos = |out: &egui::FullOutput, label: &str, region: Rect| {
        out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let pos = t.pos + t.galley.rect.center().to_vec2();
                (region.contains(pos) && c.clip_rect.contains(pos)).then_some(pos)
            }
            _ => None,
        })
    };
    let wheel = |pos, dy| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let mut out = frame(&mut app, vec![]);
    let list = viewport("font_list").ok_or("候选列表未展开")?;
    let panel = viewport("property_scroll").ok_or("缺少外层滚动视口")?;
    let serif_before = visible_pos(&out, "Noto Serif SC", list).ok_or("初始宋体行不可见")?;
    out.textures_delta.clear();
    out.drop_without_applying_deltas();
    assert!(list.left() > panel.right());
    let inside = list.center();
    frame(&mut app, wheel(inside, -40.0)).drop_without_applying_deltas();
    for _ in 0..12 {
        frame(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = frame(&mut app, vec![]);
    let serif_after =
        visible_pos(&out, "Noto Serif SC", list).ok_or("滚动后宋体行应仍有可见部分")?;
    assert!(
        serif_before.y - serif_after.y > 20.0,
        "滚轮没有移动内层候选"
    );
    let visible_list = viewport("font_list").ok_or("滚动关闭了字体列表")?;
    let inter = visible_pos(&out, "Inter", visible_list).ok_or("滚动后 Inter 行不可选")?;
    out.textures_delta.clear();
    out.drop_without_applying_deltas();
    for pressed in [true, false] {
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(inter),
                egui::Event::PointerButton {
                    pos: inter,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
    }
    assert!(
        app.canvas
            .text_editor
            .font_styles()
            .any(|(f, _)| *f == FontFamily::Installed("Inter".into()))
    );
    assert!(app.session.doc().is_empty());
    workspace_click(&ctx, &mut app, egui::pos2(810.0, 530.0));
    assert!(!app.canvas.text_editor.is_open());
    assert_eq!(
        app.session
            .doc()
            .elements()
            .iter()
            .next()
            .map(|e| e.style.font_family.clone()),
        Some(FontFamily::Installed("Inter".into()))
    );
    app.session.undo();
    assert!(app.session.doc().is_empty());
    Ok(())
}

#[test]
fn shared_button_scales_down_on_press_and_returns_to_rest() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.toolbar.active = Tool::Place(ShapeKind::Rect);
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let button = workspace_label(&ctx, &mut app, "粗");
    let mut pressed = workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(button),
            egui::Event::PointerButton {
                pos: button,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    pressed.textures_delta.clear();
    for _ in 0..4 {
        pressed = workspace_frame(&ctx, &mut app, vec![]);
    }
    pressed.textures_delta.clear();
    let pressed_rect = painted_shapes(&pressed)
        .into_iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.rect.contains(button) && (20.0..=32.0).contains(&r.rect.height()) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .min_by(|a, b| a.width().total_cmp(&b.width()));
    pressed.drop_without_applying_deltas();
    let mut released = workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    for _ in 0..20 {
        released = workspace_frame(&ctx, &mut app, vec![]);
    }
    released.textures_delta.clear();
    let rest_rect = painted_shapes(&released)
        .into_iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.rect.contains(button) && (20.0..=32.0).contains(&r.rect.height()) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .min_by(|a, b| a.width().total_cmp(&b.width()));
    released.drop_without_applying_deltas();
    assert!(pressed_rect.is_some(), "按下帧应绘制按钮背景");
    assert!(rest_rect.is_some(), "松手帧应绘制按钮背景");
    if let (Some(pressed_rect), Some(rest_rect)) = (pressed_rect, rest_rect) {
        assert!(
            pressed_rect.width() < rest_rect.width(),
            "按下时应缩小，松手后恢复：{pressed_rect:?} vs {rest_rect:?}"
        );
    }
}

/// 文档字号 96 时，面板里的字体名仍是 UI 字号的单行，不越出面板宽度。
#[test]
fn font_name_stays_small_and_inside_panel_at_large_document_size() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    begin_font_card(
        &mut app,
        lineto_doc::Style {
            font_size: 96.0,
            ..Default::default()
        },
    );
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = workspace_frame(&ctx, &mut app, vec![]);
    out.textures_delta.clear();
    let name = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == "Noto Sans SC" => Some(t.clone()),
        _ => None,
    });
    out.drop_without_applying_deltas();
    assert!(name.is_some(), "面板必须显示当前字体名");
    let Some(name) = name else { return };
    let size = name
        .galley
        .job
        .sections
        .first()
        .map(|s| s.format.font_id.size)
        .unwrap_or(0.0);
    assert!(
        (12.0..=18.0).contains(&size),
        "字体名应使用 UI 字号而不是文档字号，实际 {size}"
    );
    let rect = name.galley.rect.translate(name.pos.to_vec2());
    assert!(
        rect.max.x <= app.canvas.controls.panel.right(),
        "字体名不能越出面板右侧：{rect:?}"
    );
}

/// 形状菜单必须与工具栏留出净间距，且三个矩形变体使用各自可辨识的轮廓。
#[test]
fn shape_menu_icons_are_distinct_and_menu_clears_toolbar() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 720.0));
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let click = |app: &mut LineToIoApp, p: egui::Pos2, button: egui::PointerButton| {
        for pressed in [true, false] {
            run(
                app,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let shapes = painted_shapes(&out);
    let rect_slot = shapes
        .iter()
        .find_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.stroke.width == 1.5
                    && r.corner_radius.nw == 0
                    && (20.0..=22.0).contains(&r.rect.width()) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(rect_slot.x > 0.0, "应找到工具栏矩形槽位");

    click(&mut app, rect_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let shapes = painted_shapes(&out);
    let rounded_text = shapes
        .iter()
        .find_map(|shape| match shape {
            egui::Shape::Text(t) if t.galley.text() == "圆角矩形" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    assert!(rounded_text.x > 0.0, "应展开圆角矩形选项");

    let cards: Vec<_> = shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.blur_width == 0.0 && r.corner_radius.nw == 12 && r.stroke.width == 1.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    let toolbar = cards.iter().copied().find(|r| r.contains(rect_slot));
    let menu = cards.iter().copied().find(|r| r.contains(rounded_text));
    assert!(toolbar.is_some(), "应找到工具栏外框");
    assert!(menu.is_some(), "应找到形状菜单外框");
    let (Some(toolbar), Some(menu)) = (toolbar, menu) else {
        return;
    };
    assert!(
        menu.top() >= toolbar.bottom() + 7.5,
        "形状菜单不能压住工具栏：工具栏 {toolbar:?}，菜单 {menu:?}"
    );

    let icons: Vec<_> = shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(r) if r.stroke.width == 1.5 && menu.contains_rect(r.rect) => {
                Some((r.rect.width(), r.rect.height(), r.corner_radius.nw))
            }
            _ => None,
        })
        .collect();
    assert_eq!(icons.len(), 3, "菜单应包含三个形状图标：{icons:?}");
    assert!(
        icons
            .iter()
            .any(|&(w, h, radius)| (w - 21.0).abs() < 0.5 && (h - 19.0).abs() < 0.5 && radius == 0),
        "直角矩形图标应有独立轮廓：{icons:?}"
    );
    assert!(
        icons
            .iter()
            .any(|&(w, h, radius)| (w - 22.0).abs() < 0.5 && (h - 20.0).abs() < 0.5 && radius == 4),
        "圆角矩形图标应有独立轮廓：{icons:?}"
    );
    assert!(
        icons
            .iter()
            .any(|&(w, h, radius)| (w - 25.0).abs() < 0.5 && (h - 18.0).abs() < 0.5 && radius == 9),
        "起止框图标应是独立胶囊轮廓：{icons:?}"
    );
    out.drop_without_applying_deltas();

    // 靠近窗口右缘时，同一个统一入口应自动换方向，而不是把菜单夹回工具栏。
    let mut narrow_app = LineToIoApp::new();
    let narrow_ctx = egui::Context::default();
    let narrow = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 720.0));
    let run_narrow = |app: &mut LineToIoApp, events| {
        narrow_ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(narrow),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let click_narrow = |app: &mut LineToIoApp, p: egui::Pos2, button: egui::PointerButton| {
        for pressed in [true, false] {
            run_narrow(
                app,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    for _ in 0..3 {
        run_narrow(&mut narrow_app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run_narrow(&mut narrow_app, vec![]);
    out.textures_delta.clear();
    let shapes = painted_shapes(&out);
    let rect_slot = shapes
        .iter()
        .find_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.stroke.width == 1.5
                    && r.corner_radius.nw == 0
                    && (20.0..=22.0).contains(&r.rect.width()) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(rect_slot.x > 0.0, "窄窗口下应找到工具栏矩形槽位");

    click_narrow(&mut narrow_app, rect_slot, egui::PointerButton::Secondary);
    let mut out = run_narrow(&mut narrow_app, vec![]);
    out.textures_delta.clear();
    let shapes = painted_shapes(&out);
    let rounded_text = shapes
        .iter()
        .find_map(|shape| match shape {
            egui::Shape::Text(t) if t.galley.text() == "圆角矩形" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    assert!(rounded_text.x > 0.0, "窄窗口下应展开圆角矩形选项");
    let cards: Vec<_> = shapes
        .iter()
        .filter_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.blur_width == 0.0 && r.corner_radius.nw == 12 && r.stroke.width == 1.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    let toolbar = cards.iter().copied().find(|r| r.contains(rect_slot));
    let menu = cards.iter().copied().find(|r| r.contains(rounded_text));
    assert!(toolbar.is_some(), "窄窗口下应找到工具栏外框");
    assert!(menu.is_some(), "窄窗口下应找到形状菜单外框");
    let (Some(toolbar), Some(menu)) = (toolbar, menu) else {
        return;
    };
    assert!(
        menu.top() >= toolbar.bottom() + 7.5,
        "窄窗口下菜单也不能压住工具栏：工具栏 {toolbar:?}，菜单 {menu:?}"
    );
    assert!(
        menu.left() >= 0.0 && menu.right() <= narrow.right(),
        "窄窗口下菜单不能越出窗口：菜单 {menu:?}"
    );
    out.drop_without_applying_deltas();
}

/// 矩形槽位左键展开样式菜单；选择变体后图标、当前工具与属性栏同步，
/// 画布拖拽创建所选变体。右键仍能展开同一菜单，单成员组右键也有样式项。
#[test]
fn right_click_picks_group_variant_and_left_click_uses_it() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let run = |app: &mut LineToIoApp, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100.0, 720.0),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
    };
    let click = |app: &mut LineToIoApp, p: egui::Pos2, button: egui::PointerButton| {
        for pressed in [true, false] {
            run(
                app,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    for _ in 0..3 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let rect_slot = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Rect(r)
                if r.stroke.width == 1.5
                    && (20.0..=25.0).contains(&r.rect.width())
                    && r.corner_radius.nw == 0 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();

    // 左键矩形槽位：只选中当前变体，不展开菜单。
    click(&mut app, rect_slot, egui::PointerButton::Primary);
    assert_eq!(
        app.toolbar.active,
        Tool::Place(ShapeKind::Rect),
        "左键矩形槽位只选中当前变体"
    );
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let rounded = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "圆角矩形" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(rounded.x < 0.0, "左键不应展开圆角矩形菜单");

    // 右键矩形槽位展开变体菜单。
    click(&mut app, rect_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let rounded = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "圆角矩形" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(rounded.x > 0.0, "右键应展开圆角矩形选项");
    click(&mut app, rounded, egui::PointerButton::Primary);
    assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::RoundedRect));
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let labels: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        labels.iter().any(|s| s == "新建圆角矩形"),
        "选择变体后属性栏应同步为新建圆角矩形: {labels:?}"
    );
    let rounded_icon = out.shapes.iter().any(|c| {
        matches!(&c.shape,
        egui::Shape::Rect(r) if r.stroke.width == 1.5
            && (20.0..=25.0).contains(&r.rect.width())
            && r.corner_radius.nw >= 4)
    });
    out.drop_without_applying_deltas();
    assert!(rounded_icon, "槽位应显示刚选的圆角矩形");

    // 右键矩形槽位同样能展开样式菜单。
    click(&mut app, rect_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let terminator = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "起止框" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(terminator.x > 0.0, "右键应展开样式菜单");
    click(&mut app, terminator, egui::PointerButton::Primary);
    assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Terminator));

    // 椭圆组右键应提供圆形和椭圆两个变体。
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let circle_slot = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Ellipse(e) if e.stroke.width == 1.5 => Some(e.center),
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    click(&mut app, circle_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let ellipse = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "椭圆" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    assert!(ellipse.x > 0.0, "椭圆组右键应展开样式菜单");
    click(&mut app, ellipse, egui::PointerButton::Primary);
    assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Ellipse));
    // 回到矩形槽位右键展开菜单，再选回起止框验证创建联动。
    click(&mut app, rect_slot, egui::PointerButton::Secondary);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let terminator = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "起止框" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    click(&mut app, terminator, egui::PointerButton::Primary);
    assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Terminator));

    // 画布拖出所选变体。
    let a = egui::pos2(300.0, 220.0);
    let b = egui::pos2(540.0, 380.0);
    let btn = |p, pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run(&mut app, vec![egui::Event::PointerMoved(a), btn(a, true)]).drop_without_applying_deltas();
    run(&mut app, vec![egui::Event::PointerMoved(b)]).drop_without_applying_deltas();
    run(&mut app, vec![btn(b, false)]).drop_without_applying_deltas();
    assert!(
        matches!(
            app.session.doc().elements().iter().next().map(|e| &e.kind),
            Some(lineto_doc::ElementKind::Shape {
                kind: ShapeKind::Terminator,
                ..
            })
        ),
        "实际应创建起止框，实际 {:?}",
        app.session
            .doc()
            .elements()
            .iter()
            .map(|e| format!("{:?}", e.kind))
            .collect::<Vec<_>>()
    );
}

/// 面板、字体列表和布局告警的共同核对：任一项不满足就带上阶段信息失败，避免只凭单帧通过。
fn assert_font_list_layout_clean(
    app: &mut LineToIoApp,
    ctx: &egui::Context,
    phase: &str,
) -> (f32, Option<(f32, f32)>) {
    let out = workspace_frame(ctx, app, vec![]);
    out.drop_without_applying_deltas();
    let warning = ctx.data(|d| d.get_temp::<Option<String>>(egui::Id::new("ui_layout_warning")));
    assert!(
        warning.as_ref().is_none_or(|w| w.is_none()),
        "{phase} 不应出现布局告警: {warning:?}"
    );
    let log = ctx
        .data(|d| d.get_temp::<String>(egui::Id::new("ui_layout_last_log")))
        .unwrap_or_default();
    assert!(log.is_empty(), "{phase} 不应产生布局告警日志: {log}");
    let audit = ctx
        .data(|d| {
            d.get_temp::<crate::ui_diagnostics::LayoutAudit>(egui::Id::new("ui_layout_audit"))
        })
        .unwrap_or_default();
    let panel = audit.nodes().iter().find(|n| n.id == "property_panel");
    assert!(panel.is_some(), "{phase} 必须记录 property_panel 节点");
    let Some(panel) = panel else {
        return (0.0, None);
    };
    assert!(
        panel.actual.max.x <= panel.allocated.max.x + 0.5,
        "{phase} 属性面板右缘超出分配区域: actual {:?} allocated {:?}",
        panel.actual,
        panel.allocated
    );
    assert!(
        panel.actual.width() <= panel.allocated.width() + 0.5,
        "{phase} 属性面板宽度异常: {:.1}",
        panel.actual.width()
    );
    let list = audit
        .nodes()
        .iter()
        .find(|n| n.id == "font_list")
        .map(|list| {
            assert!(
                list.actual.max.x <= list.allocated.max.x + 0.5
                    && list.actual.width() <= list.allocated.width() + 0.5,
                "{phase} 字体列表超出自身分配宽度: actual {:?} allocated {:?}",
                list.actual,
                list.allocated
            );
            (list.actual.width(), list.allocated.width())
        });
    (panel.actual.width(), list)
}

fn topmost_text_position(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    label: &str,
) -> Option<egui::Pos2> {
    let mut out = workspace_frame(ctx, app, vec![]);
    out.textures_delta.clear();
    let pos = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .min_by(|a, b| a.y.total_cmp(&b.y));
    out.drop_without_applying_deltas();
    pos
}

#[test]
fn font_list_open_close_keeps_panel_within_allocated_width_for_all_families_and_sizes() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    let families = app.font_choices.bundled.clone();
    assert_eq!(families.len(), 9);

    let mut opened_min = f32::INFINITY;
    let mut opened_max = 0.0_f32;
    let mut list_widths = (0.0_f32, 0.0_f32);
    let mut cases = 0_usize;
    for size in [14.0, 36.0, 96.0] {
        for family in &families {
            let label = crate::fonts::label(family);
            let style = lineto_doc::Style {
                font_size: size,
                font_family: family.clone(),
                ..Default::default()
            };
            if let Some((_, draft_style)) = app.canvas.text_editor.properties_mut() {
                *draft_style = style;
            } else {
                begin_font_card(&mut app, style);
            }
            for _ in 0..2 {
                assert_font_list_layout_clean(&mut app, &ctx, &format!("展开前 {label}/{size}"));
            }
            let before = ctx
                .data(|d| d.get_temp::<Rect>(egui::Id::new("object_properties_rect")))
                .map_or(0.0, |r| r.width());
            for cycle in 0..2 {
                let header = topmost_text_position(&ctx, &mut app, label)
                    .unwrap_or_else(|| egui::pos2(-100.0, -100.0));
                workspace_click(&ctx, &mut app, header);
                let mut opened_widths = Vec::new();
                for frame in 0..10 {
                    let (width, list) = assert_font_list_layout_clean(
                        &mut app,
                        &ctx,
                        &format!("展开中 {label}/{size} 第 {cycle} 次第 {frame} 帧"),
                    );
                    assert!(
                        list.is_some(),
                        "字体 {label}/{size} 第 {cycle} 次展开后必须记录并约束字体列表"
                    );
                    if let Some((actual, allocated)) = list {
                        list_widths.0 = list_widths.0.max(actual);
                        list_widths.1 = list_widths.1.max(allocated);
                    }
                    opened_min = opened_min.min(width);
                    opened_max = opened_max.max(width);
                    opened_widths.push(width);
                }
                assert!(
                    opened_widths
                        .iter()
                        .all(|w| (w - before).abs() <= 0.5 && (w - opened_widths[0]).abs() <= 0.5),
                    "字体 {label} 字号 {size} 第 {cycle} 次展开后宽度发生逐帧变化: 展开前 {before:.1} 展开后 {opened_widths:?}"
                );
                let close = topmost_text_position(&ctx, &mut app, label)
                    .unwrap_or_else(|| egui::pos2(-100.0, -100.0));
                workspace_click(&ctx, &mut app, close);
                for frame in 0..6 {
                    let (width, list) = assert_font_list_layout_clean(
                        &mut app,
                        &ctx,
                        &format!("收起后 {label}/{size} 第 {cycle} 次第 {frame} 帧"),
                    );
                    assert!(
                        list.is_none(),
                        "字体 {label}/{size} 第 {cycle} 次收起后不应再记录字体列表"
                    );
                    assert!(
                        (width - before).abs() <= 0.5,
                        "字体 {label}/{size} 第 {cycle} 次收起后宽度未恢复: 展开前 {before:.1} 收起后 {width:.1}"
                    );
                }
            }
            cases += 1;
        }
    }
    println!(
        "[font-list-metrics] cases={cases} opened_panel_width={opened_min:.1}..={opened_max:.1} list_actual={:.1} list_allocated={:.1} warnings=0",
        list_widths.0, list_widths.1
    );
}

#[test]
fn delete_actions_respect_locks_and_undo_once() {
    for key in [None, Some(egui::Key::Delete), Some(egui::Key::Backspace)] {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        let locked = app_shape_for_drag(&mut app);
        app.execute_action(&ctx, Action::ToggleLock);
        let editable = app_shape_for_drag(&mut app);
        app.session.selection_mut().set(vec![locked, editable]);
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        if let Some(key) = key {
            workspace_frame(&ctx, &mut app, app_key(egui::Modifiers::NONE, key))
                .drop_without_applying_deltas();
        } else {
            app.execute_action(&ctx, Action::Delete);
        }
        assert!(app.session.doc().elements().get(locked).is_some());
        assert!(app.session.doc().elements().get(editable).is_none());
        app.session.undo();
        assert!(app.session.doc().elements().get(editable).is_some());
    }
}

#[test]
fn history_shortcuts_restore_once_and_empty_redo_interrupts_drag() {
    for (modifiers, key) in [
        (egui::Modifiers::COMMAND, egui::Key::Y),
        (
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Z,
        ),
    ] {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        let id = app_shape_for_drag(&mut app);
        app_shape_for_drag(&mut app);
        app.session.undo();
        app.session.undo();
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, app_key(modifiers, key)).drop_without_applying_deltas();
        assert_eq!(app.session.doc().elements().len(), 1);
        assert!(app.session.doc().elements().get(id).is_some());
        assert!(app.session.history().can_redo());

        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app_shape_for_drag(&mut app);
        let version = app.session.doc_version();
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        let end = egui::pos2(450.0, 182.0);
        app_drag_shape_to(&ctx, &mut app, egui::pos2(370.0, 182.0), end);
        workspace_frame(&ctx, &mut app, app_key(modifiers, key)).drop_without_applying_deltas();
        assert!(!app.canvas.is_shape_dragging());
        workspace_frame(&ctx, &mut app, vec![app_pointer_button(end, false)])
            .drop_without_applying_deltas();
        assert_eq!(app.session.doc_version(), version);
    }
}

fn app_shape_for_drag(app: &mut LineToIoApp) -> lineto_doc::ElementId {
    app.session.execute(lineto_engine::Command::AddShape {
        kind: lineto_doc::ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0),
        style: lineto_doc::Style::default(),
    });
    app.session.selection().ids()[0]
}

fn app_pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn app_drag_shape_to(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    start: egui::Pos2,
    end: egui::Pos2,
) {
    workspace_frame(
        ctx,
        app,
        vec![
            egui::Event::PointerMoved(start),
            app_pointer_button(start, true),
        ],
    )
    .drop_without_applying_deltas();
    workspace_frame(ctx, app, vec![egui::Event::PointerMoved(end)]).drop_without_applying_deltas();
    assert!(app.canvas.is_shape_dragging(), "拖动后应存在形状草稿");
}

fn app_key(modifiers: egui::Modifiers, key: egui::Key) -> Vec<egui::Event> {
    vec![
        egui::Event::ModifiersChanged(modifiers),
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        },
    ]
}

fn app_key_release(modifiers: egui::Modifiers, key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers,
    }
}

fn app_ctrl_key(pressed: bool) -> egui::Event {
    let modifiers = if pressed {
        egui::Modifiers {
            command: true,
            ctrl: true,
            ..Default::default()
        }
    } else {
        egui::Modifiers::NONE
    };
    egui::Event::Key {
        key: egui::Key::ControlLeft,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

#[test]
fn workspace_circle_rect_connection_commits_at_release_not_later_pointer_position() {
    use lineto_doc::{ArrowEndpoint, ElementKind, ShapeKind, Style};
    use lineto_engine::Command;
    use lineto_geom::Rect;

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let mut add = |kind, bounds| {
        app.session.execute(Command::AddShape {
            kind,
            bounds,
            style: Style::default(),
        });
        app.session.selection().ids()[0]
    };
    let circle = add(ShapeKind::Circle, Rect::new(398.0, 145.0, 513.0, 260.0));
    let rect = add(ShapeKind::Rect, Rect::new(738.0, 254.0, 909.0, 418.0));
    let from = egui::pos2(455.0, 203.0);
    let at = egui::pos2(790.0, 348.0);
    let step = |app: &mut LineToIoApp, events| {
        workspace_frame(&ctx, app, events).drop_without_applying_deltas();
    };
    step(&mut app, vec![]);
    app.toolbar.active = Tool::Connect;
    step(&mut app, vec![]);
    step(
        &mut app,
        vec![
            egui::Event::PointerMoved(from),
            app_pointer_button(from, true),
        ],
    );
    step(&mut app, vec![egui::Event::PointerMoved(at)]);
    assert_eq!(app.session.doc().elements().len(), 2, "拖动中只有预览");
    step(
        &mut app,
        vec![
            app_pointer_button(at, false),
            egui::Event::PointerMoved(from),
        ],
    );
    let id = app.session.selection().ids()[0];
    assert!(
        matches!(app.session.doc().elements().get(id).map(|element| &element.kind),
        Some(ElementKind::Arrow { start: ArrowEndpoint::Bound(a), end: ArrowEndpoint::Bound(b), .. })
            if *a == circle && *b == rect),
        "松手后光标已移回圆，不得覆盖在矩形处的实际松手点"
    );
    assert_eq!(app.toolbar.active, Tool::Connect);
    assert_eq!(app.session.doc().elements().len(), 3);
    app.session.undo();
    assert_eq!(app.session.doc().elements().len(), 2);
}

#[test]
fn workspace_ellipse_arrow_body_and_endpoint_drag_do_not_snap_to_blank_corner()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind, ShapeKind, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let mut add = |bounds| {
        app.session.execute(Command::AddShape {
            kind: ShapeKind::Ellipse,
            bounds,
            style: Style::default(),
        });
        app.session.selection().ids()[0]
    };
    let a = add(Rect::new(463.0, 196.0, 575.0, 257.0));
    let b = add(Rect::new(747.0, 382.0, 937.0, 505.0));
    let original = (ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(b));
    app.session.execute(Command::AddArrow {
        start: original.0,
        end: original.1,
        style: Style::default(),
    });
    let arrow = app.session.selection().ids()[0];
    let (a0, b0) = app
        .session
        .doc()
        .elements()
        .arrow_points(original.0, original.1)
        .ok_or("原箭头应有两个可见端点")?;
    let screen = |p: Point| egui::pos2(p.x as f32, p.y as f32);
    let midpoint = egui::pos2(((a0.x + b0.x) * 0.5) as f32, ((a0.y + b0.y) * 0.5) as f32);
    let endpoints = |app: &LineToIoApp| match app
        .session
        .doc()
        .elements()
        .get(arrow)
        .map(|element| &element.kind)
    {
        Some(ElementKind::Arrow { start, end, .. }) => Ok((*start, *end)),
        _ => Err("原箭头应保持同一个对象 ID"),
    };
    let frame = |app: &mut LineToIoApp, events| {
        workspace_frame(&ctx, app, events).drop_without_applying_deltas();
    };
    let drag = |app: &mut LineToIoApp, from, to| {
        frame(
            app,
            vec![
                egui::Event::PointerMoved(from),
                app_pointer_button(from, true),
            ],
        );
        frame(app, vec![egui::Event::PointerMoved(to)]);
        // egui-winit 在触控松手后同帧发送 PointerGone；已经收到松手不应被当作取消。
        frame(
            app,
            vec![app_pointer_button(to, false), egui::Event::PointerGone],
        );
    };
    frame(&mut app, vec![]);
    workspace_click(&ctx, &mut app, midpoint);
    assert_eq!(app.session.selection().ids(), &[arrow]);
    assert!(app.style_editor.open, "与反馈一致：属性面板已打开");
    let dst = midpoint + egui::vec2(60.0, 150.0);
    drag(&mut app, midpoint, dst);
    let (ArrowEndpoint::Free(a1), ArrowEndpoint::Free(b1)) = endpoints(&app)? else {
        return Err("拖动线身应整体移走".into());
    };
    for (from, to) in [(a0, a1), (b0, b1)] {
        assert!(((to.x - from.x) - 60.0).abs() < 0.001);
        assert!(((to.y - from.y) - 150.0).abs() < 0.001);
    }
    app.session.undo();
    assert_eq!(endpoints(&app)?, original);
    workspace_click(&ctx, &mut app, midpoint);

    let new_anchor = Point::new(842.0, 382.0);
    drag(&mut app, screen(b0), screen(new_anchor));
    let pinned = endpoints(&app)?;
    assert_eq!(pinned.0, original.0);
    assert_eq!(pinned.1.binding(), Some(b));
    assert_eq!(
        app.session
            .doc()
            .elements()
            .arrow_points(pinned.0, pinned.1)
            .map(|(_, end)| end),
        Some(new_anchor),
        "沿同一椭圆换位置不应弹回原自动连接点"
    );
    let saved = lineto_io::json::to_string(app.session.doc())?;
    let reopened = lineto_io::json::from_str(&saved)?;
    assert_eq!(
        reopened.elements().get(arrow),
        app.session.doc().elements().get(arrow)
    );
    assert_eq!(
        reopened.elements().arrow_points(pinned.0, pinned.1),
        Some((a0, new_anchor))
    );
    app.session.execute(Command::Translate {
        ids: vec![b],
        dx: 30.0,
        dy: 20.0,
    });
    assert_eq!(
        app.session
            .doc()
            .elements()
            .fixed_endpoint_point(b, Point::new(0.0, -1.0)),
        Some(Point::new(872.0, 402.0))
    );
    app.session.execute(Command::Resize {
        id: b,
        bounds: Rect::new(777.0, 412.0, 997.0, 562.0),
    });
    assert_eq!(
        app.session
            .doc()
            .elements()
            .arrow_points(pinned.0, pinned.1)
            .map(|(_, end)| end),
        Some(Point::new(887.0, 412.0))
    );
    app.session.undo();
    app.session.undo();
    app.session.undo();
    assert_eq!(endpoints(&app)?, original);
    app.session.redo();
    assert_eq!(endpoints(&app)?, pinned);
    workspace_click(
        &ctx,
        &mut app,
        egui::pos2(
            ((a0.x + new_anchor.x) * 0.5) as f32,
            ((a0.y + new_anchor.y) * 0.5) as f32,
        ),
    );

    let corner = Point::new(750.0, 389.0);
    assert!(((corner.x - 842.0) / 95.0).powi(2) + ((corner.y - 443.5) / 61.5).powi(2) > 1.0);
    // 该点仍在外接框内，但距真实轮廓大于 14 个逻辑点。
    assert!(
        lineto_doc::outline_proximity(
            ShapeKind::Ellipse,
            Rect::new(747.0, 382.0, 937.0, 505.0),
            0.0,
            corner
        )
        .is_some_and(|proximity| proximity.distance > 14.0)
    );
    drag(&mut app, screen(new_anchor), screen(corner));
    assert_eq!(
        endpoints(&app)?,
        (original.0, ArrowEndpoint::Free(corner)),
        "拖到可见空白时只解开拖动的一端"
    );
    drag(&mut app, screen(corner), egui::pos2(742.0, 443.5));
    let rebound = (
        original.0,
        ArrowEndpoint::Fixed {
            target: b,
            direction: Point::new(-1.0, 0.0),
        },
    );
    assert_eq!(endpoints(&app)?, rebound, "靠近真实轮廓会固定在新的位置");
    let left = egui::pos2(747.0, 443.5);
    frame(
        &mut app,
        vec![
            egui::Event::PointerMoved(left),
            app_pointer_button(left, true),
        ],
    );
    frame(&mut app, vec![egui::Event::PointerMoved(screen(corner))]);
    frame(
        &mut app,
        vec![
            egui::Event::PointerGone,
            app_pointer_button(screen(corner), false),
        ],
    );
    assert_eq!(
        endpoints(&app)?,
        rebound,
        "先失去指针再收到松手，不能补交取消的草稿"
    );
    let old_source = Rect::new(970.0, 500.0, 1090.0, 640.0);
    app.session.execute(Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: old_source,
        style: Style::default(),
    });
    let c = app.session.selection().ids()[0];
    app.session.selection_mut().set(vec![arrow]);
    frame(&mut app, vec![]);
    drag(&mut app, left, egui::pos2(1030.0, 500.0));
    assert_eq!(
        endpoints(&app)?,
        (
            original.0,
            ArrowEndpoint::Fixed {
                target: c,
                direction: Point::new(0.0, -1.0)
            }
        )
    );
    Ok(())
}

#[test]
fn global_actions_cancel_shape_drag_without_dropping_concurrent_operation() {
    let ctx = egui::Context::default();
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);

    // Delete：先取消草稿，再按既有语义删除选中的形状；释放不会补交拖动。
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(
        &ctx,
        &mut app,
        app_key(egui::Modifiers::NONE, egui::Key::Delete),
    )
    .drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    assert!(app.session.doc().is_empty(), "Delete 应照常删除形状");
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert!(app.session.doc().is_empty(), "释放后不得重新出现/移动形状");
    app.session.undo();
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0)),
        "Delete 后 Undo 恢复原位置形状，说明拖动未提交"
    );

    // Undo：先取消草稿，再撤销此前 AddShape；释放不会补交拖动。
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    workspace_frame(&ctx, &mut app, app_key(cmd, egui::Key::Z)).drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    assert!(app.session.doc().is_empty(), "Undo 应撤销 AddShape");
    assert!(app.session.history().can_redo());
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert!(app.session.doc().is_empty(), "Undo 后释放不得提交拖动");

    // Redo：先取消草稿，再重做此前平移；拖动位移不得混入。
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    app.session.execute(lineto_engine::Command::Translate {
        ids: vec![id],
        dx: 10.0,
        dy: 0.0,
    });
    app.session.undo();
    assert!(app.session.history().can_redo());
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(&ctx, &mut app, app_key(cmd, egui::Key::Y)).drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    let after_redo = app
        .session
        .doc()
        .elements()
        .get(id)
        .map_or(0.0, |e| e.bounds().min_x);
    assert_eq!(after_redo, 310.0, "Redo 应只恢复此前平移 10");
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    let after_release = app
        .session
        .doc()
        .elements()
        .get(id)
        .map_or(0.0, |e| e.bounds().min_x);
    assert_eq!(after_release, 310.0, "Redo 后释放不得提交拖动");
    app.session.undo();
    let after_undo = app
        .session
        .doc()
        .elements()
        .get(id)
        .map_or(0.0, |e| e.bounds().min_x);
    assert_eq!(after_undo, 300.0);

    // New：取消草稿，确认放弃后清空文档；释放不得补交。
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(&ctx, &mut app, app_key(cmd, egui::Key::N)).drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    assert!(app.pending_document_change.is_some());
    assert!(!app.session.doc().is_empty());
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    let _ = ctx
        .run_ui(egui::RawInput::default(), |_| {
            app.resolve_document_change(&ctx, UnsavedChoice::Discard);
        })
        .drop_without_applying_deltas();
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert!(app.session.doc().is_empty());

    // T 切换文字工具：取消草稿，不修改文档。
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(&ctx, &mut app, app_key(egui::Modifiers::NONE, egui::Key::T))
        .drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    assert!(matches!(app.toolbar.active, Tool::Text));
    assert_eq!(
        app.session
            .doc()
            .elements()
            .iter()
            .next()
            .map(|e| e.bounds()),
        Some(lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0))
    );
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(
        app.session
            .doc()
            .elements()
            .iter()
            .next()
            .map(|e| e.bounds()),
        Some(lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0))
    );
}

#[test]
fn open_and_file_context_actions_are_classified_as_cancelling_drag() {
    assert!(!action_keeps_shape_drag(&Action::Open));
    assert!(!action_keeps_shape_drag(&Action::New));
    assert!(!action_keeps_shape_drag(&Action::SaveAs));
    assert!(!action_keeps_shape_drag(&Action::Delete));
    assert!(!action_keeps_shape_drag(&Action::Undo));
    assert!(!action_keeps_shape_drag(&Action::Redo));
    assert!(!action_keeps_shape_drag(&Action::Help));
    assert!(!action_keeps_shape_drag(&Action::Commands));
    assert!(action_keeps_shape_drag(&Action::ZoomIn));
    assert!(action_keeps_shape_drag(&Action::ZoomOut));
    assert!(action_keeps_shape_drag(&Action::ResetView));
    assert!(action_keeps_shape_drag(&Action::Save));
}

fn app_temp_save_path(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("lineto-ui-save-tests");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{tag}-{}.lto", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn app_saved_shape_bounds(path: &std::path::Path) -> Option<lineto_geom::Rect> {
    match lineto_io::open(path) {
        Ok(doc) => doc.elements().iter().next().map(|e| e.bounds()),
        Err(_) => None,
    }
}

fn app_session_shape_bounds(app: &LineToIoApp) -> Option<lineto_geom::Rect> {
    app.session
        .doc()
        .elements()
        .iter()
        .next()
        .map(|e| e.bounds())
}

struct SavePickerProbe {
    called: std::rc::Rc<std::cell::Cell<bool>>,
    saw_dragging: std::rc::Rc<std::cell::Cell<bool>>,
    current_seen: std::rc::Rc<std::cell::RefCell<Option<std::path::PathBuf>>>,
}

#[test]
fn unsaved_switch_keeps_document_on_cancel_failure_or_cancelled_save() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let before = app_shape_for_drag(&mut app);
    let mut operations = Vec::new();
    let (_, events) = lineto_log::capture(|| {
        ctx.run_ui(egui::RawInput::default(), |_| {
            app.execute_action(&ctx, Action::New);
            operations.push(app.pending_document_change.as_ref().map(|(op, _)| *op));
            app.resolve_document_change(&ctx, UnsavedChoice::Cancel);
            assert!(app.session.doc().elements().get(before).is_some());
            assert!(app.session.history().can_undo());

            app.new_document(&ctx);
            operations.push(app.pending_document_change.as_ref().map(|(op, _)| *op));
            app_install_save_picker(&mut app, None);
            app.resolve_document_change(&ctx, UnsavedChoice::Save);
            assert!(app.session.doc().elements().get(before).is_some());
            assert!(app.session.has_unsaved_changes());

            let missing = app_temp_save_path("unsaved-open-missing");
            let open_op = lineto_log::next_op();
            operations.push(Some(open_op));
            app.request_document_change(&ctx, open_op, DocumentChange::Open(missing));
            app.resolve_document_change(&ctx, UnsavedChoice::Discard);
            assert!(app.session.doc().elements().get(before).is_some());
            assert!(app.file_path.is_none());
            assert!(app.session.history().can_undo());

            app.new_document(&ctx);
            operations.push(app.pending_document_change.as_ref().map(|(op, _)| *op));
            app.resolve_document_change(&ctx, UnsavedChoice::Discard);
            assert!(app.session.doc().is_empty());
            assert!(!app.session.has_unsaved_changes());
            app.open_with_picker(&ctx, || None);
        })
        .drop_without_applying_deltas()
    });
    let finished: Vec<_> = events
        .iter()
        .filter(|event| {
            matches!(
                event.name(),
                Some("document.new_finished" | "document.open_finished")
            )
        })
        .collect();
    assert_eq!(finished.len(), 5);
    for (event, (op, name, result)) in finished.iter().zip([
        (operations[0], "document.new_finished", "cancelled"),
        (operations[1], "document.new_finished", "cancelled"),
        (operations[2], "document.open_finished", "failed"),
        (operations[3], "document.new_finished", "ok"),
    ]) {
        assert!(op.is_some(), "待处理操作应保留编号");
        assert_eq!(event.u64_field("op"), op);
        assert_eq!(event.name(), Some(name));
        assert_eq!(event.str_field("result"), Some(result));
    }
    let cancelled_open = finished[4];
    assert_eq!(cancelled_open.name(), Some("document.open_finished"));
    assert_eq!(cancelled_open.str_field("reason"), Some("no_path_returned"));
    assert!(
        cancelled_open
            .u64_field("op")
            .is_some_and(|op| !operations.contains(&Some(op)))
    );
}

fn app_install_save_picker(
    app: &mut LineToIoApp,
    result: Option<std::path::PathBuf>,
) -> SavePickerProbe {
    let called = std::rc::Rc::new(std::cell::Cell::new(false));
    let saw_dragging = std::rc::Rc::new(std::cell::Cell::new(true));
    let current_seen = std::rc::Rc::new(std::cell::RefCell::new(None));
    let called_capture = std::rc::Rc::clone(&called);
    let dragging_capture = std::rc::Rc::clone(&saw_dragging);
    let current_capture = std::rc::Rc::clone(&current_seen);
    app.save_picker = Some(Box::new(move |current, canvas| {
        called_capture.set(true);
        dragging_capture.set(canvas.is_shape_dragging());
        *current_capture.borrow_mut() = current.map(|p| p.to_path_buf());
        result.clone()
    }));
    SavePickerProbe {
        called,
        saw_dragging,
        current_seen,
    }
}

#[test]
fn save_with_existing_path_keeps_shape_drag_and_saves_formal_document() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let path = app_temp_save_path("existing-path");
    app.file_path = Some(path.clone());
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );

    app.execute_action(&ctx, Action::Save);
    assert!(
        app.canvas.is_shape_dragging(),
        "已有路径的 Action::Save 不得取消形状草稿"
    );
    assert_eq!(
        app_saved_shape_bounds(&path),
        Some(original),
        "保存应写入正式文档，而不是未提交的拖动预览"
    );

    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    workspace_frame(&ctx, &mut app, app_key(cmd, egui::Key::S)).drop_without_applying_deltas();
    assert!(
        app.canvas.is_shape_dragging(),
        "已有路径的 Ctrl+S 不得取消形状草稿"
    );
    assert_eq!(app_saved_shape_bounds(&path), Some(original));
    assert_eq!(app_session_shape_bounds(&app), Some(original));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn save_without_path_cancels_draft_before_picker_and_saves_formal_document() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let path = app_temp_save_path("without-path-success");
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );

    let mut saw_dragging = None;
    let mut current_seen = None;
    let saved = app.save_with_picker(&ctx, false, |current, canvas| {
        saw_dragging = Some(canvas.is_shape_dragging());
        current_seen = current.map(|p| p.to_path_buf());
        Some(path.clone())
    });
    assert!(saved);
    assert_eq!(
        saw_dragging,
        Some(false),
        "无路径 Save 应在调用保存对话框前取消草稿"
    );
    assert_eq!(current_seen, None);
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(app_saved_shape_bounds(&path), Some(original));
    assert_eq!(app_session_shape_bounds(&app), Some(original));

    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(egui::pos2(450.0, 182.0)),
            app_pointer_button(egui::pos2(450.0, 182.0), false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(
        app_session_shape_bounds(&app),
        Some(original),
        "对话框返回后释放不得恢复旧草稿并提交拖动"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cancelled_save_without_path_does_not_restore_draft_or_commit_displacement() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );

    let mut picker_called = false;
    let saved = app.save_with_picker(&ctx, false, |current, canvas| {
        assert!(current.is_none());
        assert!(
            !canvas.is_shape_dragging(),
            "保存对话框调用前草稿必须已经取消"
        );
        picker_called = true;
        None
    });
    assert!(!saved);
    assert!(picker_called);
    assert!(!app.canvas.is_shape_dragging());
    assert!(app.file_path.is_none());
    assert_eq!(app_session_shape_bounds(&app), Some(original));

    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(egui::pos2(450.0, 182.0)),
            app_pointer_button(egui::pos2(450.0, 182.0), false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(app_session_shape_bounds(&app), Some(original));
    app.session.undo();
    assert!(app.session.doc().is_empty(), "取消保存后不得提交旧拖动");
}

#[test]
fn save_as_cancels_draft_before_picker_for_keyboard_and_action() {
    let ctx = egui::Context::default();
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let existing = app_temp_save_path("save-as");
    let cmd_shift = egui::Modifiers {
        command: true,
        ctrl: true,
        shift: true,
        ..Default::default()
    };

    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    app.file_path = Some(existing.clone());
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );
    let probe = app_install_save_picker(&mut app, None);
    workspace_frame(&ctx, &mut app, app_key(cmd_shift, egui::Key::S))
        .drop_without_applying_deltas();
    assert!(probe.called.get(), "Ctrl+Shift+S 应调用保存选择器");
    assert!(!probe.saw_dragging.get(), "SaveAs 对话框调用前应取消草稿");
    assert_eq!(
        probe.current_seen.borrow().as_deref(),
        Some(existing.as_path())
    );
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(app.file_path.as_deref(), Some(existing.as_path()));
    assert!(app.save_picker.is_none());
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(egui::pos2(450.0, 182.0)),
            app_pointer_button(egui::pos2(450.0, 182.0), false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(app_session_shape_bounds(&app), Some(original));

    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    app.file_path = Some(existing.clone());
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );
    let probe = app_install_save_picker(&mut app, None);
    app.execute_action(&ctx, Action::SaveAs);
    assert!(probe.called.get(), "Action::SaveAs 应调用保存选择器");
    assert!(
        !probe.saw_dragging.get(),
        "Action::SaveAs 对话框调用前应取消草稿"
    );
    assert_eq!(
        probe.current_seen.borrow().as_deref(),
        Some(existing.as_path())
    );
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(app.file_path.as_deref(), Some(existing.as_path()));
    assert_eq!(app_session_shape_bounds(&app), Some(original));
}

#[test]
fn ctrl_s_and_action_save_share_cancel_semantics_without_path() {
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );
    let probe = app_install_save_picker(&mut app, None);
    workspace_frame(&ctx, &mut app, app_key(cmd, egui::Key::S)).drop_without_applying_deltas();
    assert!(probe.called.get(), "Ctrl+S 应调用保存选择器");
    assert!(!probe.saw_dragging.get(), "Ctrl+S 对话框调用前应取消草稿");
    assert!(probe.current_seen.borrow().is_none());
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(app_session_shape_bounds(&app), Some(original));

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let _ = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(
        &ctx,
        &mut app,
        egui::pos2(370.0, 182.0),
        egui::pos2(450.0, 182.0),
    );
    let probe = app_install_save_picker(&mut app, None);
    app.execute_action(&ctx, Action::Save);
    assert!(probe.called.get(), "Action::Save 应调用保存选择器");
    assert!(
        !probe.saw_dragging.get(),
        "Action::Save 对话框调用前应取消草稿"
    );
    assert!(probe.current_seen.borrow().is_none());
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(app_session_shape_bounds(&app), Some(original));
}

#[test]
fn real_copy_and_paste_events_use_internal_clipboard_once() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();

    // 真实桌面 Ctrl+C 通过 Event::Copy 进入现有内部剪贴板。
    workspace_frame(&ctx, &mut app, vec![egui::Event::Copy]).drop_without_applying_deltas();
    assert_eq!(app.clipboard.len(), 1, "Copy 事件应复制当前选中的单个形状");
    assert_eq!(app.clipboard[0].id, id);
    assert_eq!(app.session.doc().elements().len(), 1);
    assert!(!app.session.history().can_redo(), "复制不应产生文档历史");

    // 同时存在真实 Paste 事件与旧 Key 路径时，只粘贴一次。
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let mut paste_events = vec![egui::Event::Paste("外部剪贴板文本".to_string())];
    paste_events.extend(app_key(cmd, egui::Key::V));
    workspace_frame(&ctx, &mut app, paste_events).drop_without_applying_deltas();
    assert_eq!(
        app.session.doc().elements().len(),
        2,
        "一次 Ctrl+V 只应生成一个副本"
    );
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    let pasted = app
        .session
        .doc()
        .elements()
        .iter()
        .find(|element| element.id != id);
    assert!(pasted.is_some(), "应存在粘贴副本");
    if let Some(pasted) = pasted {
        assert_eq!(
            pasted.bounds(),
            lineto_geom::Rect::new(316.0, 166.0, 456.0, 230.0)
        );
    }
    assert!(!app.session.history().can_redo());

    // 真实 Ctrl+V 后续到达的 V 释放事件不得再次粘贴。
    workspace_frame(&ctx, &mut app, vec![app_key_release(cmd, egui::Key::V)])
        .drop_without_applying_deltas();
    assert_eq!(app.session.doc().elements().len(), 2);

    // Event::Copy 与旧 Ctrl+C 同帧时剪贴板仍只保留一份当前选择。
    let mut copy_events = vec![egui::Event::Copy];
    copy_events.extend(app_key(cmd, egui::Key::C));
    workspace_frame(&ctx, &mut app, copy_events).drop_without_applying_deltas();
    assert_eq!(app.clipboard.len(), 1);
    assert_eq!(app.session.doc().elements().len(), 2);

    // 旧 Key 路径单独仍可用，并且后续释放不重复粘贴。
    let mut legacy_app = LineToIoApp::new();
    let mut preferences = legacy_app.preferences.clone();
    preferences.canvas.paste_offset = 32.0;
    legacy_app.apply_preferences(preferences);
    let _ = app_shape_for_drag(&mut legacy_app);
    workspace_frame(&ctx, &mut legacy_app, vec![]).drop_without_applying_deltas();
    workspace_frame(&ctx, &mut legacy_app, app_key(cmd, egui::Key::C))
        .drop_without_applying_deltas();
    assert_eq!(legacy_app.clipboard.len(), 1);
    workspace_frame(&ctx, &mut legacy_app, app_key(cmd, egui::Key::V))
        .drop_without_applying_deltas();
    assert_eq!(legacy_app.session.doc().elements().len(), 2);
    assert!(
        legacy_app
            .session
            .doc()
            .elements()
            .iter()
            .any(|element| element.bounds() == lineto_geom::Rect::new(332.0, 182.0, 472.0, 246.0))
    );
    workspace_frame(
        &ctx,
        &mut legacy_app,
        vec![app_key_release(cmd, egui::Key::V)],
    )
    .drop_without_applying_deltas();
    assert_eq!(legacy_app.session.doc().elements().len(), 2);

    // 历史语义：一次 Undo 只撤销一次粘贴，一次 Redo 只恢复一个副本。
    workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Paste("再次粘贴".to_string())],
    )
    .drop_without_applying_deltas();
    assert_eq!(app.session.doc().elements().len(), 3);
    app.session.undo();
    assert_eq!(app.session.doc().elements().len(), 2);
    app.session.redo();
    assert_eq!(app.session.doc().elements().len(), 3);
}

#[test]
fn empty_and_invalid_paste_events_are_safe_without_internal_clipboard() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    assert!(app.clipboard.is_empty());

    for text in ["", "不是线图剪贴板格式", "{invalid json"] {
        workspace_frame(&ctx, &mut app, vec![egui::Event::Paste(text.to_string())])
            .drop_without_applying_deltas();
        assert_eq!(app.session.doc().elements().len(), 1);
        assert_eq!(
            app.session.doc().elements().get(id).map(|e| e.bounds()),
            Some(original)
        );
        assert!(!app.session.history().can_redo());
    }
}

#[test]
fn paste_event_cancels_shape_draft_before_pasting_and_release_does_not_commit() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_frame(&ctx, &mut app, vec![egui::Event::Copy]).drop_without_applying_deltas();
    assert_eq!(app.clipboard.len(), 1);

    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Paste("真实粘贴触发".to_string())],
    )
    .drop_without_applying_deltas();
    assert!(
        !app.canvas.is_shape_dragging(),
        "Paste 必须先取消 ShapeDragDraft"
    );
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    assert_eq!(
        app.session.doc().elements().len(),
        2,
        "取消草稿后应正常粘贴副本"
    );
    assert!(!app.session.history().can_redo());

    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original),
        "释放鼠标不得提交旧拖动"
    );
    assert_eq!(app.session.doc().elements().len(), 2);

    app.session.undo();
    assert_eq!(
        app.session.doc().elements().len(),
        1,
        "一次 Undo 只撤销粘贴"
    );
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    app.session.undo();
    assert!(
        app.session.doc().is_empty(),
        "再 Undo 直接清空 AddShape，证明取消拖动未新增历史"
    );
}

#[test]
fn empty_and_invalid_paste_events_cancel_shape_drag_without_changes() {
    let ctx = egui::Context::default();
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);
    for text in ["", "无效剪贴板文本", "not-valid"] {
        let mut app = LineToIoApp::new();
        let id = app_shape_for_drag(&mut app);
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        app_drag_shape_to(&ctx, &mut app, start, end);
        workspace_frame(&ctx, &mut app, vec![egui::Event::Paste(text.to_string())])
            .drop_without_applying_deltas();
        assert!(
            !app.canvas.is_shape_dragging(),
            "空或无效 Paste 也必须取消 ShapeDragDraft"
        );
        assert_eq!(app.session.doc().elements().len(), 1);
        assert_eq!(
            app.session.doc().elements().get(id).map(|e| e.bounds()),
            Some(original)
        );
        assert!(!app.session.history().can_redo());
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(end),
                app_pointer_button(end, false),
            ],
        )
        .drop_without_applying_deltas();
        assert_eq!(
            app.session.doc().elements().get(id).map(|e| e.bounds()),
            Some(original)
        );
        app.session.undo();
        assert!(app.session.doc().is_empty(), "取消的拖动不得写入历史");
    }
}

#[test]
fn ctrl_v_release_fallback_cancels_drag_when_system_clipboard_is_empty() {
    let ctx = egui::Context::default();
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);

    // 系统剪贴板为空时 egui-winit 不发送 Paste 事件，只会在 Ctrl+V 释放时留下 Key 释放事件。
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::ModifiersChanged(cmd),
            app_key_release(cmd, egui::Key::V),
        ],
    )
    .drop_without_applying_deltas();
    assert!(
        !app.canvas.is_shape_dragging(),
        "空剪贴板 Ctrl+V 仍必须取消草稿"
    );
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    assert_eq!(app.session.doc().elements().len(), 1);
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    app.session.undo();
    assert!(app.session.doc().is_empty());

    // 内部剪贴板已有内容而系统剪贴板为空时，释放回退也不能重复粘贴，只能补一次粘贴。
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_frame(&ctx, &mut app, vec![egui::Event::Copy]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::ModifiersChanged(cmd),
            app_key_release(cmd, egui::Key::V),
        ],
    )
    .drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(
        app.session.doc().elements().len(),
        2,
        "释放回退只补一次内部粘贴"
    );
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    let pasted = app
        .session
        .doc()
        .elements()
        .iter()
        .find(|element| element.id != id);
    assert!(pasted.is_some());
    if let Some(pasted) = pasted {
        assert_eq!(
            pasted.bounds(),
            lineto_geom::Rect::new(316.0, 166.0, 456.0, 230.0)
        );
    }
    workspace_frame(
        &ctx,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            app_pointer_button(end, false),
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(app.session.doc().elements().len(), 2);
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
}

#[test]
fn ctrl_v_release_orders_with_real_modifier_key_events_cancel_drag() {
    let ctx = egui::Context::default();
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);

    for ctrl_released_first in [false, true] {
        let mut app = LineToIoApp::new();
        let id = app_shape_for_drag(&mut app);
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        app_drag_shape_to(&ctx, &mut app, start, end);

        // 真实 winit 会同时产生 ModifiersChanged 和 ControlLeft 按键事件。
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::ModifiersChanged(cmd), app_ctrl_key(true)],
        )
        .drop_without_applying_deltas();
        if ctrl_released_first {
            workspace_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                    app_ctrl_key(false),
                ],
            )
            .drop_without_applying_deltas();
            assert!(app.canvas.is_shape_dragging());
            workspace_frame(
                &ctx,
                &mut app,
                vec![app_key_release(egui::Modifiers::NONE, egui::Key::V)],
            )
            .drop_without_applying_deltas();
        } else {
            workspace_frame(&ctx, &mut app, vec![app_key_release(cmd, egui::Key::V)])
                .drop_without_applying_deltas();
            workspace_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                    app_ctrl_key(false),
                ],
            )
            .drop_without_applying_deltas();
        }
        assert!(!app.canvas.is_shape_dragging());
        assert_eq!(
            app.session.doc().elements().get(id).map(|e| e.bounds()),
            Some(original)
        );
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(end),
                app_pointer_button(end, false),
            ],
        )
        .drop_without_applying_deltas();
        assert_eq!(
            app.session.doc().elements().get(id).map(|e| e.bounds()),
            Some(original)
        );
        assert_eq!(app.session.doc().elements().len(), 1);
        app.session.undo();
        assert!(app.session.doc().is_empty());
    }
}

#[test]
fn ctrl_v_release_order_variants_cancel_drag_and_paste_once() {
    let ctx = egui::Context::default();
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);

    for ctrl_released_first in [false, true] {
        for with_internal_clipboard in [false, true] {
            let mut app = LineToIoApp::new();
            let id = app_shape_for_drag(&mut app);
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
            if with_internal_clipboard {
                workspace_frame(&ctx, &mut app, vec![egui::Event::Copy])
                    .drop_without_applying_deltas();
                assert_eq!(app.clipboard.len(), 1);
            }
            app_drag_shape_to(&ctx, &mut app, start, end);

            // Ctrl 按下；系统剪贴板为空时 egui-winit 会吞掉 V 按下事件。
            workspace_frame(&ctx, &mut app, vec![egui::Event::ModifiersChanged(cmd)])
                .drop_without_applying_deltas();
            assert!(app.canvas.is_shape_dragging());
            if ctrl_released_first {
                workspace_frame(
                    &ctx,
                    &mut app,
                    vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
                )
                .drop_without_applying_deltas();
                workspace_frame(
                    &ctx,
                    &mut app,
                    vec![app_key_release(egui::Modifiers::NONE, egui::Key::V)],
                )
                .drop_without_applying_deltas();
            } else {
                workspace_frame(&ctx, &mut app, vec![app_key_release(cmd, egui::Key::V)])
                    .drop_without_applying_deltas();
                workspace_frame(
                    &ctx,
                    &mut app,
                    vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
                )
                .drop_without_applying_deltas();
            }

            assert!(
                !app.canvas.is_shape_dragging(),
                "任意 Ctrl/V 释放顺序都必须取消草稿"
            );
            assert_eq!(
                app.session.doc().elements().get(id).map(|e| e.bounds()),
                Some(original)
            );
            let expected_len = if with_internal_clipboard { 2 } else { 1 };
            assert_eq!(
                app.session.doc().elements().len(),
                expected_len,
                "空系统剪贴板下最多按内部剪贴板补一次粘贴"
            );

            // 组合键完成后普通 V 不得继续被当成 Ctrl+V，也不得粘贴。
            workspace_frame(&ctx, &mut app, app_key(egui::Modifiers::NONE, egui::Key::V))
                .drop_without_applying_deltas();
            workspace_frame(
                &ctx,
                &mut app,
                vec![app_key_release(egui::Modifiers::NONE, egui::Key::V)],
            )
            .drop_without_applying_deltas();
            assert_eq!(
                app.session.doc().elements().len(),
                expected_len,
                "组合键状态必须已复位，后续普通 V 不得粘贴"
            );
            assert_eq!(
                app.session.doc().elements().get(id).map(|e| e.bounds()),
                Some(original)
            );

            app.session.undo();
            assert_eq!(
                app.session.doc().elements().len(),
                if with_internal_clipboard { 1 } else { 0 },
                "一次 Undo 只撤销内部粘贴，证明取消拖动未写历史"
            );
            if with_internal_clipboard {
                app.session.undo();
            }
            assert!(app.session.doc().is_empty());
            workspace_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::PointerMoved(end),
                    app_pointer_button(end, false),
                ],
            )
            .drop_without_applying_deltas();
        }
    }
}

#[test]
fn mouse_release_before_ctrl_v_releases_cancels_drag_without_commit() {
    let ctx = egui::Context::default();
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);

    for with_internal_clipboard in [false, true] {
        for v_released_first in [false, true] {
            let mut app = LineToIoApp::new();
            let id = app_shape_for_drag(&mut app);
            workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
            if with_internal_clipboard {
                workspace_frame(&ctx, &mut app, vec![egui::Event::Copy])
                    .drop_without_applying_deltas();
                assert_eq!(app.clipboard.len(), 1);
            }
            app_drag_shape_to(&ctx, &mut app, start, end);

            // 真实空系统剪贴板序列：Ctrl 按下可见，V 按下被 egui-winit 吞掉。
            workspace_frame(&ctx, &mut app, vec![egui::Event::ModifiersChanged(cmd)])
                .drop_without_applying_deltas();
            assert!(app.canvas.is_shape_dragging());

            // 鼠标先于 V 释放；此时 Ctrl 仍按下，必须先取消草稿。
            workspace_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::PointerMoved(end),
                    egui::Event::PointerButton {
                        pos: end,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: cmd,
                    },
                ],
            )
            .drop_without_applying_deltas();
            assert!(!app.canvas.is_shape_dragging(), "鼠标先释放时必须取消草稿");
            assert_eq!(
                app.session.doc().elements().get(id).map(|e| e.bounds()),
                Some(original),
                "鼠标先释放不得提交旧拖动"
            );
            assert_eq!(app.session.doc().elements().len(), 1);

            if v_released_first {
                workspace_frame(&ctx, &mut app, vec![app_key_release(cmd, egui::Key::V)])
                    .drop_without_applying_deltas();
                workspace_frame(
                    &ctx,
                    &mut app,
                    vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
                )
                .drop_without_applying_deltas();
            } else {
                workspace_frame(
                    &ctx,
                    &mut app,
                    vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
                )
                .drop_without_applying_deltas();
                workspace_frame(
                    &ctx,
                    &mut app,
                    vec![app_key_release(egui::Modifiers::NONE, egui::Key::V)],
                )
                .drop_without_applying_deltas();
            }

            assert_eq!(
                app.session.doc().elements().get(id).map(|e| e.bounds()),
                Some(original)
            );
            assert_eq!(
                app.session.doc().elements().len(),
                if with_internal_clipboard { 2 } else { 1 },
                "后续 V 释放最多补一次内部粘贴"
            );
            app.session.undo();
            assert_eq!(
                app.session.doc().elements().len(),
                if with_internal_clipboard { 1 } else { 0 }
            );
            if with_internal_clipboard {
                app.session.undo();
            }
            assert!(app.session.doc().is_empty(), "不得产生拖动历史");
        }
    }
}

#[test]
fn plain_v_does_not_cancel_shape_drag_or_paste() {
    let ctx = egui::Context::default();
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_frame(&ctx, &mut app, vec![egui::Event::Copy]).drop_without_applying_deltas();
    assert_eq!(app.clipboard.len(), 1);
    app_drag_shape_to(&ctx, &mut app, start, end);

    workspace_frame(&ctx, &mut app, app_key(egui::Modifiers::NONE, egui::Key::V))
        .drop_without_applying_deltas();
    workspace_frame(
        &ctx,
        &mut app,
        vec![app_key_release(egui::Modifiers::NONE, egui::Key::V)],
    )
    .drop_without_applying_deltas();

    assert!(
        app.canvas.is_shape_dragging(),
        "普通 V 不得取消 ShapeDragDraft"
    );
    assert_eq!(app.session.doc().elements().len(), 1, "普通 V 不得意外粘贴");
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );

    workspace_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    )
    .drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    app.session.undo();
    assert!(app.session.doc().is_empty());
}

#[test]
fn paste_event_and_repeated_ctrl_v_chords_do_not_duplicate_or_leak() {
    let ctx = egui::Context::default();
    let cmd = egui::Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let original = lineto_geom::Rect::new(300.0, 150.0, 440.0, 214.0);
    let start = egui::pos2(370.0, 182.0);
    let end = egui::pos2(450.0, 182.0);

    // 有效 Paste 事件与 Ctrl+V 按键同帧出现时只粘贴一次。
    let mut app = LineToIoApp::new();
    let id = app_shape_for_drag(&mut app);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_frame(&ctx, &mut app, vec![egui::Event::Copy]).drop_without_applying_deltas();
    app_drag_shape_to(&ctx, &mut app, start, end);
    let mut events = vec![egui::Event::Paste("外部文本".to_string())];
    events.extend(app_key(cmd, egui::Key::V));
    workspace_frame(&ctx, &mut app, events).drop_without_applying_deltas();
    assert!(!app.canvas.is_shape_dragging());
    assert_eq!(app.session.doc().elements().len(), 2);
    assert_eq!(
        app.session.doc().elements().get(id).map(|e| e.bounds()),
        Some(original)
    );
    workspace_frame(&ctx, &mut app, vec![app_key_release(cmd, egui::Key::V)])
        .drop_without_applying_deltas();
    assert_eq!(app.session.doc().elements().len(), 2);
    app.session.undo();
    assert_eq!(app.session.doc().elements().len(), 1);

    // 连续两次空系统剪贴板 Ctrl+V：每次各自粘贴一次，状态正确复位。
    let mut repeated = LineToIoApp::new();
    let repeated_id = app_shape_for_drag(&mut repeated);
    workspace_frame(&ctx, &mut repeated, vec![]).drop_without_applying_deltas();
    workspace_frame(&ctx, &mut repeated, vec![egui::Event::Copy]).drop_without_applying_deltas();
    for expected_len in [2usize, 3usize] {
        workspace_frame(
            &ctx,
            &mut repeated,
            vec![egui::Event::ModifiersChanged(cmd)],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut repeated,
            vec![app_key_release(cmd, egui::Key::V)],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut repeated,
            vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
        )
        .drop_without_applying_deltas();
        assert_eq!(
            repeated.session.doc().elements().len(),
            expected_len,
            "连续 Ctrl+V 每次只应增加一个粘贴副本"
        );
    }
    assert_eq!(
        repeated
            .session
            .doc()
            .elements()
            .get(repeated_id)
            .map(|e| e.bounds()),
        Some(original)
    );

    // 两次 Ctrl+V 后普通 V 不得继续被当作 Ctrl+V。
    workspace_frame(
        &ctx,
        &mut repeated,
        app_key(egui::Modifiers::NONE, egui::Key::V),
    )
    .drop_without_applying_deltas();
    workspace_frame(
        &ctx,
        &mut repeated,
        vec![app_key_release(egui::Modifiers::NONE, egui::Key::V)],
    )
    .drop_without_applying_deltas();
    assert_eq!(repeated.session.doc().elements().len(), 3);

    repeated.session.undo();
    repeated.session.undo();
    assert_eq!(repeated.session.doc().elements().len(), 1);
    repeated.session.undo();
    assert!(repeated.session.doc().is_empty());
}

#[test]
fn responsive_card_tracks_workspace_and_top_blank_accepts_press() {
    for scale in [1.0, 1.25, 1.5] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        let mut app = LineToIoApp::new();
        app.toolbar.active = Tool::Place(ShapeKind::Rect);
        let frame = |app: &mut LineToIoApp, width, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::pos2(7.0, 9.0),
                        egui::vec2(width, 500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.show_contents(ui),
            )
            .drop_without_applying_deltas();
        };
        let rect = |id| {
            ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(id)))
                .unwrap_or(Rect::NOTHING)
        };
        let mut widths = Vec::new();
        for width in [640.0, 1440.0] {
            for _ in 0..3 {
                frame(&mut app, width, vec![]);
            }
            let panel = rect("object_properties_rect");
            assert!(panel.is_positive() && panel.top() > rect("top_tools_rect").bottom());
            assert!(panel.bottom() < rect("zoom_rect").top());
            assert!(
                app.layout_warning_shown.is_none(),
                "{:?}",
                app.layout_warning_shown
            );
            widths.push(panel.width());
        }
        assert!(widths[1] > widths[0], "{scale}: {widths:?}");
        let tools = rect("top_tools_rect");
        let pos = egui::pos2(tools.right() + tools.height(), tools.center().y);
        let button = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let panel = rect("object_properties_rect");
        frame(
            &mut app,
            1440.0,
            button(panel.center_top() + egui::Vec2::DOWN, true),
        );
        frame(&mut app, 1440.0, vec![egui::Event::PointerMoved(pos)]);
        assert!(!app.canvas.has_creation_preview(), "从卡片拖出不能起笔");
        frame(&mut app, 1440.0, button(pos, false));
        assert!(app.session.doc().is_empty());
        assert_eq!(
            rect("object_properties_rect"),
            panel,
            "悬停和拖出时卡片应保持稳定"
        );
        frame(&mut app, 1440.0, button(pos, true));
        assert!(
            app.canvas.has_creation_preview(),
            "顶部空白应可起笔 {scale} {pos:?}"
        );
    }
}

#[test]
fn settings_menu_reloads_applies_and_saves_new_tool_defaults()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::ArrowHead;
    use lineto_io::settings::BrushPanelPosition;
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("settings-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("settings.toml");
    std::fs::write(&path, "version = 999")?;
    let (editor, original) = SettingsEditor::load(Some(path.clone()));
    let mut app = LineToIoApp::with_settings(editor, original);
    let ctx = egui::Context::default();
    app.ensure_fonts(&ctx);
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(410.0, 230.0, 480.0, 290.0),
        style: lineto_doc::Style::default(),
    });
    let existing = app.session.selection().ids()[0];
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
    let menu_entry = workspace_label(&ctx, &mut app, "设置");
    workspace_click(&ctx, &mut app, menu_entry);
    assert!(app.dialogs.is_open());

    let small_size = egui::vec2(640.0, 400.0);
    let small_label = |app: &mut LineToIoApp, label: &str| {
        let out = workspace_frame_at_size(&ctx, app, small_size, vec![]);
        let pos = out.shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let text = t.galley.rect.translate(t.pos.to_vec2());
                (item.clip_rect.contains_rect(text)
                    && Rect::from_min_size(egui::Pos2::ZERO, small_size).contains_rect(text))
                .then_some(text.center())
            }
            _ => None,
        });
        out.drop_without_applying_deltas();
        pos.ok_or_else(|| format!("小窗口未完整显示 {label}"))
    };
    let small_click = |app: &mut LineToIoApp, pos| {
        for pressed in [true, false] {
            workspace_frame_at_size(
                &ctx,
                app,
                small_size,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
    };
    let save_position = small_label(&mut app, "保存设置")?;
    let mut navigation = Vec::new();
    for (page, field) in [
        ("画布", "网格间距"),
        ("箭头", "箭头头型"),
        ("文字与字体", "文字颜色"),
        ("快捷预设", "快捷字号"),
        ("快捷键", "工具切换"),
        ("图形", "描边颜色"),
    ] {
        let tab = small_label(&mut app, page)?;
        navigation.push(tab);
        small_click(&mut app, tab);
        assert!(small_label(&mut app, field)?.x > tab.x);
        let save = small_label(&mut app, "保存设置")?;
        assert!(
            save.distance(save_position) < 1.0,
            "{page}：保存按钮从 {save_position:?} 移到 {save:?}"
        );
    }
    for pair in navigation.windows(2) {
        assert!((pair[0].x - pair[1].x).abs() < 1.0);
        assert!((pair[0].y - pair[1].y).abs() >= crate::ui_style::CONTROL_HEIGHT);
    }
    small_label(&mut app, "配置版本 999 不受支持，当前支持版本 1。")?;
    small_click(&mut app, egui::pos2(2.0, 2.0));
    assert!(app.dialogs.is_open(), "点设置框外不能丢掉草稿");

    std::fs::write(
        &path,
        r#"
[canvas]
show_grid = false
grid_spacing = 32
wheel_zoom_speed = 1.5
snap_radius = 0
[shapes]
fill = [4, 5, 6, 255]
stroke_width = 2.5
[shapes.sizes]
rect = [220, 110]
[arrows]
head = "both"
line = "dotted"
[text]
font_size = 26
size = [200, 100]
horizontal = "right"
vertical = "top"
[shortcuts]
font_sizes = [18, 37]
stroke_widths = [2, 4]
colors = [[22, 34, 56, 255]]
"#,
    )?;
    let reload = small_label(&mut app, "从文件重新加载")?;
    let restore = small_label(&mut app, "恢复默认值")?;
    let open = small_label(&mut app, "打开配置文件")?;
    assert!((restore.y - reload.y).abs() < 1.0 && (reload.y - open.y).abs() < 1.0);
    assert!(((reload.x - restore.x) - (open.x - reload.x)).abs() < 1.0);
    small_click(&mut app, reload);
    assert!(!app.canvas.preferences.show_grid);
    assert_eq!(app.canvas.preferences.grid_spacing, 32.0);
    assert_eq!(app.canvas.preferences.wheel_zoom_speed, 1.5);
    assert_eq!(app.canvas.preferences.snap_radius, 0.0);
    assert_eq!(app.toolbar.arrow_head, ArrowHead::Both);
    assert_eq!(app.preferences.shortcuts.font_sizes, [18.0, 37.0]);

    std::fs::remove_file(&path)?;
    small_click(&mut app, reload);
    small_label(&mut app, "配置文件不存在。可保存当前设置来重新创建文件。")?;
    assert_eq!(app.canvas.preferences.grid_spacing, 32.0);
    small_click(&mut app, open);
    small_label(&mut app, "配置文件不存在。请先保存设置，再打开配置文件。")?;
    assert_eq!(app.canvas.preferences.grid_spacing, 32.0);

    let keys_tab = small_label(&mut app, "快捷键")?;
    small_click(&mut app, keys_tab);
    let select_key = egui::Id::new(("settings_tool_key", "选择"));
    small_label(&mut app, "工具切换")?;
    let key_rect = ctx
        .read_response(select_key)
        .ok_or("找不到选择工具的快捷键输入框")?
        .rect;
    small_click(&mut app, key_rect.center());
    let key_event = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    workspace_frame_at_size(
        &ctx,
        &mut app,
        small_size,
        vec![
            key_event(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text("j".into()),
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
        ],
    )
    .drop_without_applying_deltas();
    assert_eq!(app.toolbar.active, Tool::Select, "输入时不能切换工具");
    let canvas_tab = small_label(&mut app, "画布")?;
    small_click(&mut app, canvas_tab);
    let dock_bottom = small_label(&mut app, "底部")?;
    small_click(&mut app, dock_bottom);
    assert_eq!(
        app.preferences.canvas.brush_panel_position,
        BrushPanelPosition::Left
    );
    let save = small_label(&mut app, "保存设置")?;
    small_click(&mut app, save);
    assert!(!app.dialogs.is_open());
    let (_, restart) = SettingsEditor::load(Some(path.clone()));
    assert_eq!(restart, app.preferences);
    assert_eq!(
        restart.canvas.brush_panel_position,
        BrushPanelPosition::Bottom
    );
    assert_eq!(restart.tool_keys.select, 'J');
    let top_tools = ctx
        .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("top_tools_rect")))
        .ok_or("找不到顶栏")?;
    let mark = workspace_label(&ctx, &mut app, "J");
    assert!(top_tools.contains(mark) && mark.y > top_tools.center().y);

    app.shape_variants
        .set(ShapeGroup::Rect, ShapeKind::RoundedRect);
    for (key, expected) in [
        (egui::Key::R, Tool::Place(ShapeKind::RoundedRect)),
        (egui::Key::O, Tool::Place(ShapeKind::Ellipse)),
        (egui::Key::D, Tool::Place(ShapeKind::Diamond)),
        (egui::Key::A, Tool::Connect),
        (egui::Key::T, Tool::Text),
        (egui::Key::V, Tool::Text),
        (egui::Key::J, Tool::Select),
    ] {
        workspace_frame(&ctx, &mut app, vec![key_event(key, egui::Modifiers::NONE)])
            .drop_without_applying_deltas();
        assert_eq!(app.toolbar.active, expected, "快捷键 {key:?}");
    }

    app.toolbar.active = Tool::Place(ShapeKind::Rect);
    let pos = egui::pos2(700.0, 280.0);
    for _ in 0..2 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    workspace_click(&ctx, &mut app, pos);
    let elements = app.session.doc().elements();
    let created = elements
        .iter()
        .find(|e| e.id != existing)
        .ok_or("未创建图形")?;
    assert_eq!(created.style.fill, [4, 5, 6, 255]);
    assert_eq!(created.style.stroke_width, 2.5);
    assert_eq!(created.style.font_size, 26.0);
    assert_eq!(created.style.text_align, lineto_doc::TextAlign::Right);
    assert_eq!(created.style.vertical_align, lineto_doc::VerticalAlign::Top);
    assert_eq!(
        (created.bounds().width(), created.bounds().height()),
        (220.0, 110.0)
    );
    assert_eq!(
        elements.get(existing).ok_or("旧图形丢失")?.style,
        lineto_doc::Style::default()
    );

    std::fs::remove_file(path.with_extension("lock"))?;
    std::fs::remove_file(path)?;
    std::fs::remove_dir(folder)?;
    Ok(())
}

#[test]
fn drawing_tools_stay_active_between_workspace_creations() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    for _ in 0..3 {
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    }
    for (row, kind) in [ShapeKind::Rect, ShapeKind::Circle, ShapeKind::Diamond]
        .into_iter()
        .enumerate()
    {
        app.execute_action(&ctx, Action::Tool(Tool::Place(kind)));
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        for (col, x) in [450.0, 750.0].into_iter().enumerate() {
            workspace_click(&ctx, &mut app, egui::pos2(x, 160.0 + row as f32 * 145.0));
            assert_eq!(app.toolbar.active, Tool::Place(kind));
            assert_eq!(app.session.doc().elements().len(), row * 2 + col + 1);
            assert!(matches!(
                app.session.doc().elements().iter().last().map(|e| &e.kind),
                Some(lineto_doc::ElementKind::Shape { kind: actual, .. }) if *actual == kind
            ));
        }
    }
    app.execute_action(&ctx, Action::Tool(Tool::Text));
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    for (index, x) in [450.0, 750.0].into_iter().enumerate() {
        workspace_click(&ctx, &mut app, egui::pos2(x, 620.0));
        assert!(app.canvas.text_editor.is_open());
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Text(format!("文字{}", index + 1))],
        )
        .drop_without_applying_deltas();
        workspace_click(&ctx, &mut app, egui::pos2(960.0, 540.0));
        assert!(!app.canvas.text_editor.is_open());
        assert_eq!(app.toolbar.active, Tool::Text);
        assert_eq!(app.session.doc().elements().len(), 7 + index);
    }
    app.execute_action(&ctx, Action::Tool(Tool::Select));
    assert_eq!(app.toolbar.active, Tool::Select);
}

#[test]
fn initial_font_size_follows_text_box_and_first_shape_label() {
    use lineto_engine::Command;

    for (width, height, expected) in [
        (160.0, 80.0, 14.0),
        (304.0, 144.0, 28.0),
        (400.0, 64.0, 11.0),
        (124.0, 240.0, 11.0),
        (40.0, 40.0, 8.0),
    ] {
        for shape in [false, true] {
            let ctx = egui::Context::default();
            let mut app = LineToIoApp::new();
            let target = if shape {
                app.session.execute(Command::AddShape {
                    kind: ShapeKind::Rect,
                    bounds: lineto_geom::Rect::new(450.0, 210.0, 450.0 + width, 210.0 + height),
                    style: lineto_doc::Style::default(),
                });
                Some(app.session.selection().ids()[0])
            } else {
                app.canvas.text_size = [width, height];
                None
            };
            app.toolbar.active = Tool::Text;
            for _ in 0..3 {
                workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
            }
            let start = egui::pos2(470.0, 230.0);
            workspace_click(&ctx, &mut app, start);
            assert_eq!(
                app.canvas
                    .text_editor
                    .properties_mut()
                    .map(|(id, style)| (id, style.font_size)),
                Some((target, expected)),
                "尺寸 {width}×{height}，形状 {shape}",
            );

            if width == 304.0 {
                for _ in 0..2 {
                    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
                }
                workspace_frame(&ctx, &mut app, vec![egui::Event::Text("完成".into())])
                    .drop_without_applying_deltas();
                let manual = workspace_label(&ctx, &mut app, "36");
                workspace_click(&ctx, &mut app, manual);
                workspace_click(&ctx, &mut app, egui::pos2(920.0, 520.0));
                assert!(!app.canvas.text_editor.is_open());
                let element = app.session.doc().elements().iter().next();
                assert_eq!(element.map(|e| e.style.font_size), Some(36.0));
                app.toolbar.active = Tool::Text;
                workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
                workspace_click(&ctx, &mut app, start + egui::vec2(10.0, 10.0));
                assert_eq!(
                    app.canvas
                        .text_editor
                        .properties_mut()
                        .map(|(_, style)| style.font_size),
                    Some(36.0),
                    "重新编辑时保留手动选择的字号",
                );
            } else if shape {
                workspace_click(&ctx, &mut app, egui::pos2(920.0, 520.0));
                assert_eq!(
                    app.session
                        .doc()
                        .elements()
                        .iter()
                        .next()
                        .map(|e| e.style.font_size),
                    Some(14.0)
                );
            }
        }
    }
}

/// 全链路日志：拖动箭头线身 → 释放 → 文档变更 → 画布绘制 → 保存，用同一操作号串起来；
/// 并用实际修订号、撤销栈与保存点对账。
#[test]
fn full_chain_logging_links_arrow_drag_render_and_save() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let shape = {
        app.session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(100.0, 100.0, 240.0, 180.0),
            style: Style::default(),
        });
        app.session.selection().ids()[0]
    };
    app.session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(shape),
        end: ArrowEndpoint::Free(Point::new(500.0, 300.0)),
        style: Style::default(),
    });
    let arrow = app.session.selection().ids()[0];
    let original_endpoints = match app.session.doc().elements().get(arrow).map(|e| &e.kind) {
        Some(ElementKind::Arrow { start, end, .. }) => (*start, *end),
        _ => return Err("应有箭头".into()),
    };
    let (p0, p1) = app
        .session
        .doc()
        .elements()
        .arrow_points(original_endpoints.0, original_endpoints.1)
        .ok_or("箭头应有可见端点")?;
    let midpoint = egui::pos2(((p0.x + p1.x) * 0.5) as f32, ((p0.y + p1.y) * 0.5) as f32);
    let dst = midpoint + egui::vec2(40.0, 60.0);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, midpoint);
    assert_eq!(app.session.selection().ids(), &[arrow]);
    let before = app.session.doc_version();
    let saved_path = app_temp_save_path("full-chain-log");
    app.file_path = Some(saved_path.clone());

    let (_, events) = lineto_log::capture(|| {
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(midpoint),
                app_pointer_button(midpoint, true),
            ],
        )
        .drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(dst)])
            .drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![app_pointer_button(dst, false)])
            .drop_without_applying_deltas();
        app.execute_action(&ctx, Action::Save);
    });

    let after = app.session.doc_version();
    assert_eq!(after.generation, before.generation);
    assert_eq!(
        after.revision,
        before.revision + 1,
        "一次拖动只增加一个修订"
    );
    assert!(!app.session.has_unsaved_changes(), "保存后应更新保存点");
    // 拖动线身把两端作为自由端点整体平移（既有行为），日志记录实际修订与结果。
    assert!(
        matches!(
            app.session.doc().elements().get(arrow).map(|e| &e.kind),
            Some(ElementKind::Arrow { start: ArrowEndpoint::Free(a), end: ArrowEndpoint::Free(b), .. })
                if (a.x - (p0.x + 40.0)).abs() < 0.001 && (a.y - (p0.y + 60.0)).abs() < 0.001
                    && (b.x - (p1.x + 40.0)).abs() < 0.001 && (b.y - (p1.y + 60.0)).abs() < 0.001
        ),
        "拖动后应整体平移"
    );
    let reopened = lineto_io::open(&saved_path)?;
    assert_eq!(
        reopened.elements().get(arrow),
        app.session.doc().elements().get(arrow)
    );

    let find = |name: &str| -> Vec<&lineto_log::CapturedEvent> {
        events.iter().filter(|e| e.name() == Some(name)).collect()
    };
    let begin = find("arrow.drag.begin");
    let finished = find("arrow.drag.finished");
    let command = find("command.finished");
    let renders = find("render.queued");
    let write = find("document.write_result");
    let saved = find("document.save_finished");
    assert_eq!(begin.len(), 1, "一次手势只记一次开始");
    assert_eq!(finished.len(), 1, "一次手势只记一次终态");
    assert_eq!(command.len(), 1, "释放只提交一次命令");
    assert_eq!(write.len(), 1);
    assert_eq!(saved.len(), 1);
    let drag_op = begin[0].u64_field("op").ok_or("开始事件应带操作号")?;
    assert_eq!(finished[0].u64_field("op"), Some(drag_op));
    assert_eq!(finished[0].str_field("result"), Some("committed"));
    assert_eq!(finished[0].str_field("kind"), Some("body_drag"));
    assert_eq!(command[0].u64_field("op"), Some(drag_op));
    assert_eq!(command[0].str_field("command"), Some("set_arrow_endpoints"));
    assert_eq!(command[0].str_field("result"), Some("applied"));
    assert_eq!(command[0].doc_field("doc_before"), Some(before));
    assert_eq!(command[0].doc_field("doc"), Some(after));
    assert!(
        renders
            .iter()
            .any(|event| event.u64_field("op") == Some(drag_op)
                && event.doc_field("doc") == Some(after)
                && event.bool_field("preview") == Some(false)),
        "释放后的画布绘制应记录实际文档版本：{renders:?}"
    );
    assert!(
        renders
            .iter()
            .all(|event| event.bool_field("preview") != Some(true)
                || event.u64_field("op") == Some(drag_op)),
        "拖动预览应归属本次拖动操作，不能借用上一条操作的编号：{renders:?}"
    );
    let save_op = saved[0].u64_field("op").ok_or("保存应带操作号")?;
    assert_ne!(save_op, drag_op, "保存有独立操作号");
    assert_eq!(write[0].u64_field("op"), Some(save_op));
    assert_eq!(write[0].str_field("result"), Some("ok"));
    assert_eq!(saved[0].str_field("result"), Some("saved"));
    assert_eq!(saved[0].doc_field("doc"), Some(after));
    let mark_saved: Vec<_> = find("session.mark_saved");
    assert_eq!(mark_saved.len(), 1);
    assert_eq!(
        mark_saved[0].u64_field("op"),
        Some(save_op),
        "保存点更新应带保存操作号"
    );
    assert_eq!(app.session.history().revision(), after.revision);
    if std::env::var_os("LINETO_DUMP_CHAIN").is_some() {
        for event in &events {
            println!(
                "{}",
                lineto_log::format_text(event, "2026-12-22T00:00:00.000Z")
            );
        }
    }
    let _ = std::fs::remove_file(&saved_path);
    Ok(())
}

/// 取消手势只记一次 cancelled，不提交命令、不改变文档。
#[test]
fn full_chain_logging_records_cancelled_arrow_drag_once() {
    use lineto_doc::{ArrowEndpoint, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: Rect::new(100.0, 100.0, 240.0, 180.0),
        style: Style::default(),
    });
    let shape = app.session.selection().ids()[0];
    app.session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(shape),
        end: ArrowEndpoint::Free(Point::new(500.0, 300.0)),
        style: Style::default(),
    });
    let arrow = app.session.selection().ids()[0];
    let original_endpoints = match app.session.doc().elements().get(arrow).map(|e| &e.kind) {
        Some(lineto_doc::ElementKind::Arrow { start, end, .. }) => (*start, *end),
        _ => return,
    };
    let (p0, p1) = app
        .session
        .doc()
        .elements()
        .arrow_points(original_endpoints.0, original_endpoints.1)
        .unwrap_or((Point::new(0.0, 0.0), Point::new(0.0, 0.0)));
    let midpoint = egui::pos2(((p0.x + p1.x) * 0.5) as f32, ((p0.y + p1.y) * 0.5) as f32);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, midpoint);
    let before = app.session.doc_version();
    let (_, events) = lineto_log::capture(|| {
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(midpoint),
                app_pointer_button(midpoint, true),
            ],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(midpoint + egui::vec2(50.0, 50.0))],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            app_key(egui::Modifiers::NONE, egui::Key::Escape),
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            vec![app_pointer_button(midpoint + egui::vec2(50.0, 50.0), false)],
        )
        .drop_without_applying_deltas();
    });
    assert_eq!(app.session.doc_version(), before, "取消不改变文档");
    let finished: Vec<_> = events
        .iter()
        .filter(|e| e.name() == Some("arrow.drag.finished"))
        .collect();
    assert_eq!(finished.len(), 1, "取消只记一次终态：{finished:?}");
    assert_eq!(finished[0].str_field("result"), Some("cancelled"));
    assert!(
        events
            .iter()
            .all(|e| e.name() != Some("command.finished")
                || e.str_field("result") != Some("applied")),
        "取消不应提交生效命令"
    );
}

/// 无变化拖动记 no_change，命令层以 unchanged 拒绝且不消耗历史。
#[test]
fn full_chain_logging_records_no_change_and_save_failure() {
    use lineto_doc::{ArrowEndpoint, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: Rect::new(100.0, 100.0, 240.0, 180.0),
        style: Style::default(),
    });
    let shape = app.session.selection().ids()[0];
    app.session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(shape),
        end: ArrowEndpoint::Free(Point::new(500.0, 300.0)),
        style: Style::default(),
    });
    let arrow = app.session.selection().ids()[0];
    let original_endpoints = match app.session.doc().elements().get(arrow).map(|e| &e.kind) {
        Some(lineto_doc::ElementKind::Arrow { start, end, .. }) => (*start, *end),
        _ => return,
    };
    let (p0, p1) = app
        .session
        .doc()
        .elements()
        .arrow_points(original_endpoints.0, original_endpoints.1)
        .unwrap_or((Point::new(0.0, 0.0), Point::new(0.0, 0.0)));
    let midpoint = egui::pos2(((p0.x + p1.x) * 0.5) as f32, ((p0.y + p1.y) * 0.5) as f32);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, midpoint);
    let before = app.session.doc_version();
    let (_, events) = lineto_log::capture(|| {
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(midpoint),
                app_pointer_button(midpoint, true),
            ],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(midpoint + egui::vec2(80.0, 80.0))],
        )
        .drop_without_applying_deltas();
        // 拖回原位再释放：端点与原来相同。
        workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(midpoint)])
            .drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![app_pointer_button(midpoint, false)])
            .drop_without_applying_deltas();
    });
    assert_eq!(app.session.doc_version(), before);
    let finished: Vec<_> = events
        .iter()
        .filter(|e| e.name() == Some("arrow.drag.finished"))
        .collect();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].str_field("result"), Some("no_change"));
    assert_eq!(finished[0].str_field("reason"), Some("unchanged"));
    assert!(
        events.iter().all(|e| e.name() != Some("command.finished")),
        "拖回原位不应提交命令"
    );
    // 直接向会话提交同值命令时，引擎给出固定拒绝原因且不消耗历史。
    let before_history = app.session.history().revision();
    let (_, engine_events) = lineto_log::capture(|| {
        app.session.execute(Command::SetArrowEndpoints {
            id: arrow,
            start: original_endpoints.0,
            end: original_endpoints.1,
        });
    });
    assert!(
        engine_events
            .iter()
            .any(|e| e.name() == Some("command.finished")
                && e.str_field("result") == Some("rejected")
                && e.str_field("reason") == Some("unchanged")),
        "同值命令应记录固定原因：{engine_events:?}"
    );
    assert_eq!(app.session.history().revision(), before_history);

    // 保存失败：把目标路径指向一个目录，重命名必然失败。
    let blocked = app_temp_save_path("full-chain-blocked-dir");
    let _ = std::fs::create_dir_all(&blocked);
    app.file_path = Some(blocked.clone());
    let (saved, events) = lineto_log::capture(|| app.execute_action(&ctx, Action::Save));
    let _ = saved;
    assert!(app.session.has_unsaved_changes(), "保存失败不能更新保存点");
    let write: Vec<_> = events
        .iter()
        .filter(|e| e.name() == Some("document.write_result"))
        .collect();
    assert_eq!(write.len(), 1);
    assert_eq!(write[0].str_field("result"), Some("failed"));
    let finished: Vec<_> = events
        .iter()
        .filter(|e| e.name() == Some("document.save_finished"))
        .collect();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].str_field("result"), Some("failed"));
    assert_eq!(
        finished[0].u64_field("op"),
        write[0].u64_field("op"),
        "保存与写盘共用操作号"
    );
    let text: String = events
        .iter()
        .map(|e| lineto_log::format_text(e, "t"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !text.contains("full-chain-blocked-dir"),
        "日志不得包含路径：{text}"
    );
    let _ = std::fs::remove_dir_all(&blocked);
}

/// 隐私边界：文档文字、文件名、路径和剪贴板内容都不进入日志；两种输出格式都不泄漏。
#[test]
fn full_chain_logging_never_records_document_text_paths_or_clipboard()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};

    let secret = "机密文字-不应入日志";
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: Rect::new(100.0, 100.0, 240.0, 180.0),
        style: Style::default(),
    });
    let shape = app.session.selection().ids()[0];
    app.session.execute(Command::SetText {
        id: shape,
        text: secret.to_owned(),
    });
    app.session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(shape),
        end: ArrowEndpoint::Free(Point::new(500.0, 300.0)),
        style: Style::default(),
    });
    let arrow = app.session.selection().ids()[0];
    let (p0, p1) = app
        .session
        .doc()
        .elements()
        .arrow_points(
            ArrowEndpoint::Bound(shape),
            ArrowEndpoint::Free(Point::new(500.0, 300.0)),
        )
        .unwrap_or((Point::new(0.0, 0.0), Point::new(0.0, 0.0)));
    let midpoint = egui::pos2(((p0.x + p1.x) * 0.5) as f32, ((p0.y + p1.y) * 0.5) as f32);
    workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
    workspace_click(&ctx, &mut app, midpoint);
    app.session.selection_mut().set(vec![shape]);
    app.copy_selection(&ctx);
    assert!(!app.clipboard.is_empty(), "剪贴板应有复制内容");
    let saved_path = app_temp_save_path("secret-filename-机密");
    app.file_path = Some(saved_path.clone());

    let (_, events) = lineto_log::capture(|| {
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(midpoint),
                app_pointer_button(midpoint, true),
            ],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::PointerMoved(midpoint + egui::vec2(30.0, 40.0))],
        )
        .drop_without_applying_deltas();
        workspace_frame(
            &ctx,
            &mut app,
            vec![app_pointer_button(midpoint + egui::vec2(30.0, 40.0), false)],
        )
        .drop_without_applying_deltas();
        app.execute_action(&ctx, Action::Save);
        app.session.undo();
        app.session.redo();
    });
    assert!(
        events
            .iter()
            .any(|e| e.name() == Some("history.undo.finished")
                && e.str_field("result") == Some("applied")),
        "撤销应有结构化记录"
    );
    assert!(
        events
            .iter()
            .any(|e| e.name() == Some("history.redo.finished")
                && e.str_field("result") == Some("applied")),
        "重做应有结构化记录"
    );
    let rendered: String = events
        .iter()
        .flat_map(|e| {
            [
                lineto_log::format_text(e, "t"),
                lineto_log::format_json(e, "t"),
            ]
        })
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [secret, "secret-filename", "lineto-ui-save-tests", "机密"] {
        assert!(
            !rendered.contains(needle),
            "日志泄漏了 {needle}：\n{rendered}"
        );
    }
    assert_eq!(
        app.session
            .doc()
            .elements()
            .get(arrow)
            .map(|e| e.is_arrow()),
        Some(true)
    );
    let _ = std::fs::remove_file(&saved_path);
    Ok(())
}

/// 打开失败时旧图留存，日志记录读取阶段失败与固定原因，不记录路径。
#[test]
fn full_chain_logging_open_failure_keeps_old_document() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(100.0, 100.0, 240.0, 180.0),
        style: lineto_doc::Style::default(),
    });
    let before = app.session.doc().clone();
    let version = app.session.doc_version();
    let missing = app_temp_save_path("open-missing-机密");
    let (_, events) = lineto_log::capture(|| {
        app.apply_document_change(
            &ctx,
            lineto_log::next_op(),
            DocumentChange::Open(missing.clone()),
        );
    });
    assert_eq!(
        app.session.doc().elements().iter().collect::<Vec<_>>(),
        before.elements().iter().collect::<Vec<_>>(),
        "打开失败应保留旧图"
    );
    assert_eq!(app.session.doc_version(), version, "失败不应换代");
    let read: Vec<_> = events
        .iter()
        .filter(|e| e.name() == Some("document.read_result"))
        .collect();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].str_field("reason"), Some("not_found"));
    let finished: Vec<_> = events
        .iter()
        .filter(|e| e.name() == Some("document.open_finished"))
        .collect();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].str_field("result"), Some("failed"));
    let text: String = events
        .iter()
        .map(|e| lineto_log::format_text(e, "t"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !text.contains("open-missing") && !text.contains("lineto-ui-save-tests"),
        "{text}"
    );
}

#[test]
fn save_cancel_failure_preserve_shared_metadata_and_load_drops_runtime_relation_by_design()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{ArrowEndpoint, ElementKind, ShapeKind, Style};
    use lineto_engine::Command;
    use lineto_geom::{Point, Rect};

    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    let add_rect = |app: &mut LineToIoApp, bounds: Rect| {
        app.session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds,
            style: Style::default(),
        });
        app.session.selection().ids()[0]
    };
    let source = add_rect(&mut app, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_rect(&mut app, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_rect(&mut app, Rect::new(50.0, -200.0, 150.0, -100.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    app.session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = app.session.selection().ids()[0];
    app.session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fixed,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = app.session.selection().ids()[0];
    let assert_shared = |app: &LineToIoApp| -> Option<Point> {
        let elements = app.session.doc().elements();
        assert!(elements.arrow_start_is_shared(first));
        assert!(elements.arrow_start_is_shared(second));
        let route_start = |id| -> Option<Point> {
            let ElementKind::Arrow { start, end, .. } = &elements.get(id)?.kind else {
                return None;
            };
            elements.arrow_route_for(id, *start, *end)?.first().copied()
        };
        let left = route_start(first)?;
        let right = route_start(second)?;
        assert_eq!(left, right);
        Some(left)
    };
    let initial = assert_shared(&app).ok_or("初始共享起点应可求")?;
    assert_eq!(initial, Point::new(150.0, 0.0));

    let cancelled = app.save_with_picker(&ctx, true, |_, _| None);
    assert!(!cancelled);
    assert!(app.file_path.is_none());
    assert_eq!(assert_shared(&app), Some(initial));

    let missing_parent =
        std::env::temp_dir().join(format!("lineto-ui-missing-parent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&missing_parent);
    let failed_path = missing_parent.join("shared-members.lto");
    let failed = app.save_with_picker(&ctx, true, |_, _| Some(failed_path.clone()));
    assert!(!failed);
    assert!(app.file_path.is_none());
    assert_eq!(assert_shared(&app), Some(initial));

    let path = app_temp_save_path("shared-members");
    app.file_path = Some(path.clone());
    assert!(app.save(&ctx, false));
    assert_eq!(assert_shared(&app), Some(initial));
    let path_as = app_temp_save_path("shared-members-as");
    assert!(app.save_with_picker(&ctx, true, |_, _| Some(path_as.clone())));
    assert_eq!(app.file_path.as_deref(), Some(path_as.as_path()));
    assert_eq!(assert_shared(&app), Some(initial));

    // 保存不会破坏当前会话共享状态；按当前设计，重新加载后运行时共享关系不持久化。
    app.open_with_picker(&ctx, || Some(path_as.clone()));
    assert!(app.session.doc().elements().get(first).is_some());
    assert!(app.session.doc().elements().get(second).is_some());
    assert!(!app.session.doc().elements().arrow_start_is_shared(first));
    assert!(!app.session.doc().elements().arrow_start_is_shared(second));
    let loaded = app.session.doc().elements();
    let Some(loaded_element) = loaded.get(first) else {
        return Err("载入后应存在首根箭头".into());
    };
    let ElementKind::Arrow { start, end, .. } = &loaded_element.kind else {
        return Err("载入元素应为箭头".into());
    };
    assert_eq!(
        loaded
            .arrow_route_for(first, *start, *end)
            .and_then(|route| route.first().copied()),
        Some(Point::new(200.0, 50.0)),
        "重开文件后按普通 Fixed 静态方向显示"
    );
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&path_as);
    Ok(())
}
