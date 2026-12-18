use super::*;
#[test]
fn toolbar_uses_real_shape_outlines_not_font_symbols() {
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
    assert!(out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Ellipse(e) if e.radius.x>e.radius.y && e.stroke.width>0.0)),"椭圆图标应是矢量椭圆而非文字字符");
    assert!(
        out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Path(p) if p.points.len()==4)),
        "菱形图标应有真实四点轮廓"
    );
    assert!(!out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Text(t) if ["□","▢","▱","◇","○"].contains(&t.galley.text()))));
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
    assert_eq!(icons.len(), 3);
    assert_eq!(icons[0].corner_radius.nw, 0, "矩形必须是直角");
    assert!(
        icons[1].corner_radius.nw >= 4,
        "圆角矩形不能缩成仅 1 像素的近似直角"
    );
    assert!(
        f32::from(icons[1].corner_radius.nw) < icons[1].rect.height() / 2.0 - 1.0,
        "圆角矩形两端不能变成全圆胶囊"
    );
    assert!(
        (f32::from(icons[2].corner_radius.nw) - icons[2].rect.height() / 2.0).abs() <= 0.5,
        "起止框两端应全圆"
    );
    out.drop_without_applying_deltas();
}
#[test]
fn real_toolbar_to_drag_create_select_and_resize_workflow() {
    for kind in [
        ShapeKind::Rect,
        ShapeKind::RoundedRect,
        ShapeKind::Terminator,
        ShapeKind::Diamond,
        ShapeKind::Ellipse,
    ] {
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
        assert_eq!(centers.len(), 5);
        let index = match kind {
            ShapeKind::Rect => 0,
            ShapeKind::RoundedRect => 1,
            ShapeKind::Terminator => 2,
            ShapeKind::Diamond => 3,
            ShapeKind::Ellipse => 4,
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
        assert_eq!(app.toolbar.active, Tool::Place(kind));
        assert!(app.session.doc().is_empty(), "点击工具栏不能落下图形");
        let (a, b) = (egui::pos2(300.0, 220.0), egui::pos2(540.0, 380.0));
        run(&mut app, vec![egui::Event::PointerMoved(a), btn(a, true)])
            .drop_without_applying_deltas();
        run(&mut app, vec![egui::Event::PointerMoved(b)]).drop_without_applying_deltas();
        run(&mut app, vec![btn(b, false)]).drop_without_applying_deltas();
        assert_eq!(app.toolbar.active, Tool::Select);
        let id = app.session.selection().ids()[0];
        assert!(
            matches!(app.session.doc().elements().get(id).map(|e|&e.kind),Some(lineto_doc::ElementKind::Shape{kind:k,bounds,..}) if *k==kind && *bounds==lineto_geom::Rect::new(300.0,220.0,540.0,380.0))
        );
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
    let done = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "完成" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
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
    assert!(!app.canvas.text_editor.is_open(), "完成按钮坐标 {done:?}");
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
fn more_button_draws_three_centered_dots_with_equal_tool_size() {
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
    let dots: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if (c.radius - 1.75).abs() < 0.01 => Some(c.center),
            _ => None,
        })
        .collect();
    assert_eq!(dots.len(), 3, "更多按钮应直接画三个点，不是底部句点");
    assert_eq!(dots[0].y, dots[1].y);
    assert_eq!(dots[1].y, dots[2].y);
    assert!(((dots[0].x + dots[2].x) / 2.0 - dots[1].x).abs() < 0.01);
    assert!(
        out.shapes.iter().any(
            |c| matches!(&c.shape,egui::Shape::Ellipse(e) if (e.center.y-dots[1].y).abs()<0.01)
        ),
        "三个点应与其他图标中心处在同一水平线"
    );
    out.drop_without_applying_deltas();
}
#[test]
fn more_menu_contains_fonts_and_applies_only_the_selected_target() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.ensure_fonts(&ctx);
    app.session.execute(lineto_engine::Command::AddShape {
        kind: ShapeKind::Rect,
        bounds: lineto_geom::Rect::new(360.0, 180.0, 560.0, 320.0),
        style: lineto_doc::Style::default(),
    });
    let id = app.session.selection().ids()[0];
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
    let click = |app: &mut LineToIoApp, p: egui::Pos2| {
        for pressed in [true, false] {
            run(
                app,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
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
    assert!(
        !out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="宋体")),
        "字体不占常驻属性面板"
    );
    let dot = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Circle(c) if (c.radius - 1.75).abs() < 0.01 => Some(c.center),
            _ => None,
        })
        .unwrap_or(egui::Pos2::ZERO);
    out.drop_without_applying_deltas();
    click(&mut app, dot);
    for _ in 0..2 {
        run(&mut app, vec![]).drop_without_applying_deltas();
    }
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let category = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "字体" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    assert!(
        !out.shapes
            .iter()
            .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="宋体"))
    );
    out.drop_without_applying_deltas();
    click(&mut app, category);
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let song = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "宋体" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    click(&mut app, song);
    assert!(
        app.session
            .doc()
            .elements()
            .get(id)
            .is_some_and(|e| e.style.font_family == lineto_doc::FontFamily::Sans),
        "字体选择仍是草稿"
    );
    let mut out = run(&mut app, vec![]);
    out.textures_delta.clear();
    let apply = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "应用" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    click(&mut app, apply);
    assert!(
        app.session
            .doc()
            .elements()
            .get(id)
            .is_some_and(|e| e.style.font_family == lineto_doc::FontFamily::Song)
    );
    app.session.undo();
    assert!(
        app.session
            .doc()
            .elements()
            .get(id)
            .is_some_and(|e| e.style.font_family == lineto_doc::FontFamily::Sans)
    );
}

#[test]
fn property_footer_remains_visible_at_minimum_window_size() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.toolbar.active = Tool::Place(ShapeKind::Rect);
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 400.0));
    for _ in 0..3 {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| app.show_contents(ui),
        )
        .drop_without_applying_deltas();
    }
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| app.show_contents(ui),
    );
    out.textures_delta.clear();
    for text in ["应用", "取消"] {
        let r = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        });
        assert!(
            r.is_some_and(|r| screen.contains_rect(r) && r.max.y < 360.0),
            "最小窗口不能把 {text} 藏在滚动区外: {r:?}"
        );
        // 面板底边必须停在底部工具条预留带之上，否则会盖住缩放胶囊与撤销按钮。
        let bottom_limit = screen.height() - crate::style_editor::BOTTOM_BAR_RESERVE;
        assert!(
            r.is_some_and(|r| r.max.y < bottom_limit),
            "{text} 压到了底部工具条上: {r:?}"
        );
    }
    out.drop_without_applying_deltas();
}
#[test]
fn inline_editing_keeps_more_font_menu_accessible() {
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
    let dot = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Circle(c) if (c.radius - 1.75).abs() < 0.01 => Some(c.center),
            _ => None,
        })
        .unwrap_or(egui::Pos2::ZERO);
    out.drop_without_applying_deltas();
    for pressed in [true, false] {
        run(
            &mut app,
            vec![
                egui::Event::PointerMoved(dot),
                egui::Event::PointerButton {
                    pos: dot,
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
    let category = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "字体" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
    for pressed in [true, false] {
        run(
            &mut app,
            vec![
                egui::Event::PointerMoved(category),
                egui::Event::PointerButton {
                    pos: category,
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
            .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="宋体")),
        "原位编辑期间仍应能打开字体菜单"
    );
    assert!(app.canvas.text_editor.is_open());
    assert!(app.session.doc().is_empty());
    out.drop_without_applying_deltas();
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
        app.session.doc().elements().get(id).map(|e| e.style),
        Some(lineto_doc::Style::default())
    );
}

#[test]
fn more_menu_opens_categories_before_font_choices() {
    let ctx = egui::Context::default();
    let mut app = LineToIoApp::new();
    app.toolbar.active = Tool::Text;
    app.ensure_fonts(&ctx);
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
    let dot = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Circle(c) if (c.radius - 1.75).abs() < 0.01 => Some(c.center),
            _ => None,
        })
        .unwrap_or(egui::Pos2::ZERO);
    out.drop_without_applying_deltas();
    for pressed in [true, false] {
        run(
            &mut app,
            vec![
                egui::Event::PointerMoved(dot),
                egui::Event::PointerButton {
                    pos: dot,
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
    let labels: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"字体"));
    assert!(
        !labels.contains(&"宋体"),
        "只有点选字体分类后才能展开具体字体"
    );
    out.drop_without_applying_deltas();
}

pub(super) fn workspace_frame(
    ctx: &egui::Context,
    app: &mut LineToIoApp,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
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
    let apply = workspace_label(&ctx, &mut app, "应用");
    workspace_click(&ctx, &mut app, apply);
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
    let mut out = workspace_frame(&ctx, &mut app, vec![]);
    out.textures_delta.clear();
    let arrow = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::LineSegment { points, stroke }
                if stroke.width == 1.5
                    && points[0].y < 60.0
                    && (points[1].x - points[0].x - 21.0).abs() < 0.01 =>
            {
                Some(points[0].lerp(points[1], 0.5))
            }
            _ => None,
        })
        .unwrap_or(egui::pos2(-100.0, -100.0));
    out.drop_without_applying_deltas();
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
        for (label, size) in [("命令查找", 16.0), ("Ctrl+K", 13.0)] {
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
