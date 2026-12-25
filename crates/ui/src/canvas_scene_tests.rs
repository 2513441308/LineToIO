use super::*;

#[test]
fn vertex_edit_drag_add_delete_cancel_and_reload() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let mut view = CanvasView::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let target = add_shape(&mut session, ShapeKind::Rect, 410.0);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(id),
        end: ArrowEndpoint::Bound(target),
        style: Style::default(),
    });
    let arrow = session.selection().ids()[0];
    session.select(vec![id]);
    let mut input =
        |session: &mut Session, events| frame(&ctx, &mut view, session, Tool::Vertices, events);
    let at = egui::pos2(240., 100.);
    let moved = egui::pos2(270., 114.);
    input(&mut session, vec![]);
    let before = session.doc_version();
    input(
        &mut session,
        vec![egui::Event::PointerMoved(at), button(at, true)],
    );
    input(&mut session, vec![egui::Event::PointerMoved(moved)]);
    assert_eq!(session.doc_version(), before, "拖动预览期间不修改正式文档");
    input(&mut session, vec![button(moved, false)]);
    let store = session.doc().elements();
    let polygon = store.custom_outline(id).ok_or("missing vertices")?;
    assert_eq!(polygon[1], Point::new(270., 114.));
    assert!(matches!(store.get(arrow).map(|e| &e.kind),
        Some(ElementKind::Arrow { start, end, .. }) if start.binding() == Some(id) && end.binding() == Some(target)));
    let route = store
        .arrow_route_for(
            arrow,
            ArrowEndpoint::Bound(id),
            ArrowEndpoint::Bound(target),
        )
        .ok_or("missing route")?;
    assert!(
        lineto_geom::polygon_edges(&polygon).any(|edge| edge.distance_to_point(route[0]) < 1e-6)
    );
    let json = lineto_io::json::to_string(session.doc())?;
    assert!(json.contains("\"version\": 10"));
    let opened = lineto_io::json::from_str(&json)?;
    assert_eq!(opened.elements().custom_outline(id), Some(polygon.clone()));
    assert_eq!(
        lineto_render::Scene::from_document(&opened)
            .geometry()
            .first(),
        Some(&SceneGeometry::Shape(
            lineto_render::ShapeGeometry::Polygon(polygon.clone())
        ))
    );

    let midpoint = egui::pos2(185., 107.);
    input(
        &mut session,
        vec![egui::Event::PointerMoved(midpoint), button(midpoint, true)],
    );
    input(&mut session, vec![button(midpoint, false)]);
    assert_eq!(
        session
            .doc()
            .elements()
            .outline_vertices(id)
            .map(<[_]>::len),
        Some(5)
    );
    let secondary = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Secondary,
        modifiers: egui::Modifiers::NONE,
    };
    input(&mut session, vec![secondary(midpoint, true)]);
    input(&mut session, vec![secondary(midpoint, false)]);
    assert_eq!(
        session.doc().elements().custom_outline(id),
        Some(polygon.clone())
    );

    let cancelled = session.doc_version();
    input(
        &mut session,
        vec![egui::Event::PointerMoved(moved), button(moved, true)],
    );
    let invalid = egui::pos2(70., 180.);
    input(
        &mut session,
        vec![
            egui::Event::PointerMoved(invalid),
            key_event(egui::Key::Escape),
        ],
    );
    input(&mut session, vec![button(invalid, false)]);
    assert_eq!(session.doc_version(), cancelled);
    let rejected = session.execute(Command::SetVertices {
        id,
        points: vec![polygon[0], polygon[2], polygon[1], polygon[3]],
    });
    assert!(matches!(
        rejected,
        lineto_engine::CommandOutcome::Rejected { .. }
    ));
    assert!(matches!(
        session.execute(Command::SetVertices {
            id,
            points: polygon[..2].to_vec()
        }),
        lineto_engine::CommandOutcome::Rejected { .. }
    ));
    session.undo();
    assert_eq!(
        session
            .doc()
            .elements()
            .outline_vertices(id)
            .map(<[_]>::len),
        Some(5)
    );
    Ok(())
}

#[test]
fn fill_region_shares_edges_ignores_zoom_and_preserves_open_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let corners = [
        Point::new(100., 100.),
        Point::new(300., 100.),
        Point::new(300., 200.),
        Point::new(100., 200.),
    ];
    for (a, b) in corners.windows(2).map(|pair| (pair[0], pair[1])) {
        session.execute(Command::AddStroke {
            points: vec![a, b],
            style: Style::default(),
        });
    }
    let mut view = CanvasView::new();
    let color = [78, 104, 220, 220];
    view.new_style.fill = color;
    let click = |view: &mut CanvasView, session: &mut Session, point: Point| {
        let (x, y) = view.to_screen(point.x, point.y);
        let pos = egui::pos2(x as f32, y as f32);
        frame(
            &ctx,
            view,
            session,
            Tool::Fill,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        frame(&ctx, view, session, Tool::Fill, vec![button(pos, false)]);
    };
    frame(&ctx, &mut view, &mut session, Tool::Fill, vec![]);
    let left = Point::new(150., 150.);
    let version = session.doc_version();
    click(&mut view, &mut session, left);
    assert_eq!(session.doc_version(), version, "开放边界不能提交");

    for points in [
        vec![corners[3], corners[0]],
        vec![Point::new(200., 100.), Point::new(200., 200.)],
    ] {
        session.execute(Command::AddStroke {
            points,
            style: Style::default(),
        });
    }
    click(&mut view, &mut session, left);
    let fill = session
        .doc()
        .elements()
        .iter()
        .last()
        .ok_or("missing fill")?
        .clone();
    assert_eq!(fill.style.fill, color);
    assert_eq!(fill.bounds(), Rect::new(100., 100., 200., 200.));
    session.undo();
    assert_eq!(session.doc().elements().len(), 5);
    view.nudge_zoom(1.25);
    click(&mut view, &mut session, left);
    assert_eq!(session.doc().elements().iter().last(), Some(&fill));

    let reopened = lineto_io::json::from_str(&lineto_io::json::to_string(session.doc())?)?;
    assert_eq!(reopened.elements().get(fill.id), Some(&fill));
    click(&mut view, &mut session, Point::new(250., 150.));
    assert_eq!(
        session
            .doc()
            .elements()
            .iter()
            .last()
            .ok_or("missing right fill")?
            .bounds(),
        Rect::new(200., 100., 300., 200.)
    );
    Ok(())
}

#[test]
fn fill_region_leaves_a_hole_around_a_nested_shape() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let mut view = CanvasView::new();
    let gap = egui::pos2(150., 185.);
    let island = egui::pos2(231., 191.);
    let island_color = [35, 94, 220, 255];
    for (kind, bounds, fill) in [
        (
            ShapeKind::Ellipse,
            Rect::new(100., 100., 360., 280.),
            [0; 4],
        ),
        (
            ShapeKind::Rect,
            Rect::new(190., 160., 280., 225.),
            island_color,
        ),
    ] {
        session.execute(Command::AddShape {
            kind,
            bounds,
            style: Style {
                fill,
                ..Style::default()
            },
        });
    }
    let before = session.doc().clone();
    let color = [214, 84, 31, 220];
    view.new_style.fill = color;
    frame(&ctx, &mut view, &mut session, Tool::Fill, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Fill,
        vec![egui::Event::PointerMoved(gap), button(gap, true)],
    );
    let output = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Fill,
        vec![button(gap, false)],
    );
    assert_eq!(session.doc().elements().len(), 3, "应填充椭圆和矩形之间");
    let fill = session
        .doc()
        .elements()
        .iter()
        .last()
        .ok_or("missing fill")?;
    assert_eq!(fill.style.fill, color);
    let ElementKind::Stroke { points } = &fill.kind else {
        return Err("missing fill geometry".into());
    };
    assert!(lineto_geom::polygon_contains(
        points,
        Point::new(150., 185.)
    ));
    assert!(!lineto_geom::polygon_contains(
        points,
        Point::new(231., 191.)
    ));
    let ink = egui::Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]);
    let painted = |point| {
        output.shapes.iter().any(|shape| {
            let egui::Shape::Mesh(mesh) = &shape.shape else {
                return false;
            };
            mesh.vertices.chunks_exact(4).any(|quad| {
                quad[0].color == ink
                    && egui::Rect::from_two_pos(quad[0].pos, quad[3].pos).contains(point)
            })
        })
    };
    assert!(painted(gap));
    assert!(!painted(island));
    assert_eq!(output.platform_output.cursor_icon, egui::CursorIcon::None);
    output.drop_without_applying_deltas();
    let reopened = lineto_io::json::from_str(&lineto_io::json::to_string(session.doc())?)?;
    assert_eq!(reopened.elements().get(fill.id), Some(fill));
    session.undo();
    assert_eq!(
        session.doc().elements().iter().collect::<Vec<_>>(),
        before.elements().iter().collect::<Vec<_>>()
    );
    let output = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Fill,
        vec![egui::Event::PointerGone],
    );
    assert_eq!(
        output.platform_output.cursor_icon,
        egui::CursorIcon::Default
    );
    output.drop_without_applying_deltas();
    Ok(())
}

#[test]
fn fill_region_uses_only_the_overlap_of_intersecting_shapes()
-> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let mut view = CanvasView::new();
    view.new_style.fill = [200, 90, 30, 255];
    for (kind, bounds) in [
        (ShapeKind::Rect, Rect::new(160., 120., 300., 220.)),
        (ShapeKind::Ellipse, Rect::new(85., 130., 240., 290.)),
    ] {
        session.execute(Command::AddShape {
            kind,
            bounds,
            style: Style::default(),
        });
    }
    let click = egui::pos2(192., 185.);
    frame(&ctx, &mut view, &mut session, Tool::Fill, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Fill,
        vec![egui::Event::PointerMoved(click), button(click, true)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Fill,
        vec![button(click, false)],
    );
    let fill = session
        .doc()
        .elements()
        .iter()
        .last()
        .ok_or("missing fill")?;
    let ElementKind::Stroke { points } = &fill.kind else {
        return Err("missing fill geometry".into());
    };
    assert!(lineto_geom::polygon_contains(
        points,
        Point::new(192., 185.)
    ));
    assert!(!lineto_geom::polygon_contains(
        points,
        Point::new(120., 200.)
    ));
    assert!(!lineto_geom::polygon_contains(
        points,
        Point::new(270., 190.)
    ));
    Ok(())
}

#[test]
fn canvas_group_marquee_click_drag_reopen_and_undo() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 310.0);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(a),
        end: ArrowEndpoint::Bound(b),
        style: Style::default(),
    });
    let arrow = session.selection().ids()[0];
    let mut input = |session: &mut Session, events| {
        frame(&ctx, &mut view, session, Tool::Select, events);
    };
    let start = egui::pos2(80.0, 80.0);
    let end = egui::pos2(470.0, 185.0);
    input(&mut session, vec![]);
    input(
        &mut session,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    input(&mut session, vec![egui::Event::PointerMoved(end)]);
    input(&mut session, vec![button(end, false)]);
    let ids = session.selection().ids().to_vec();
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&arrow));
    assert!(matches!(
        session.execute(Command::Group { ids }),
        lineto_engine::CommandOutcome::Applied { .. }
    ));

    let before = session.doc().elements().bounds().ok_or("missing bounds")?;
    let grab = egui::pos2(160.0, 129.0);
    input(
        &mut session,
        vec![egui::Event::PointerMoved(grab), button(grab, true)],
    );
    input(&mut session, vec![button(grab, false)]);
    assert_eq!(session.selection().ids().len(), 3);
    input(&mut session, vec![button(grab, true)]);
    let middle = grab + egui::vec2(20.0, 12.0);
    let moved = grab + egui::vec2(40.0, 24.0);
    input(&mut session, vec![egui::Event::PointerMoved(middle)]);
    input(&mut session, vec![egui::Event::PointerMoved(moved)]);
    input(&mut session, vec![button(moved, false)]);
    let after = session.doc().elements().bounds().ok_or("missing bounds")?;
    assert_eq!(
        after,
        Rect::new(
            before.min_x + 40.,
            before.min_y + 24.,
            before.max_x + 40.,
            before.max_y + 24.
        )
    );
    session.undo();
    assert_eq!(session.doc().elements().bounds(), Some(before));
    assert_eq!(
        session.doc().elements().group_of(b).map(<[_]>::len),
        Some(3)
    );
    session.redo();

    let reopened = lineto_io::json::from_str(&lineto_io::json::to_string(session.doc())?)?;
    session.load(reopened);
    assert_eq!(
        session.doc().elements().group_of(a).map(<[_]>::len),
        Some(3)
    );
    input(&mut session, vec![]);
    input(
        &mut session,
        vec![egui::Event::PointerMoved(moved), button(moved, true)],
    );
    input(&mut session, vec![button(moved, false)]);
    assert_eq!(session.selection().ids().len(), 3);
    session.execute(Command::Ungroup { ids: vec![a] });
    assert!(session.doc().elements().group_of(a).is_none());
    session.undo();
    let store = session.doc().elements();
    assert_eq!(store.group_of(a).map(<[_]>::len), Some(3));
    assert!(matches!(store.get(arrow).map(|e| &e.kind),
        Some(ElementKind::Arrow { start, end, .. }) if start.binding() == Some(a) && end.binding() == Some(b)));
    Ok(())
}

#[test]
fn scene_cache_matches_full_walk_across_edits_history_and_document_identity() -> Result<(), String>
{
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Diamond, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 475.0);
    let spare = add_shape(&mut session, ShapeKind::Ellipse, 700.0);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(a),
        end: ArrowEndpoint::Bound(b),
        style: Style::default(),
    });
    let arrow = session.selection().ids()[0];
    let mut cache = ScreenSceneCache::default();
    let compare = |cache: &mut ScreenSceneCache, session: &Session| {
        let mode = cache.refresh(session);
        assert_eq!(cache.scene, Scene::from_document(session.doc()), "{mode:?}");
        mode
    };
    assert_eq!(compare(&mut cache, &session), SceneUpdate::Full);
    let route = |scene: &Scene| {
        scene
            .ids()
            .iter()
            .zip(&scene.display().items)
            .find_map(|(&id, item)| match item {
                DisplayItem::Arrow(a) if id == arrow => Some(a.route.clone()),
                _ => None,
            })
    };
    let old_route = route(&cache.scene).ok_or("missing route")?;
    session.selection_mut().set(vec![a, b]);
    assert_eq!(compare(&mut cache, &session), SceneUpdate::Hit);
    session.execute(Command::Translate {
        ids: vec![a],
        dx: 30.0,
        dy: 16.0,
    });
    assert_eq!(
        compare(&mut cache, &session),
        SceneUpdate::Incremental { compiled: 2 }
    );
    assert_ne!(route(&cache.scene), Some(old_route));
    session.undo();
    assert_eq!(
        compare(&mut cache, &session),
        SceneUpdate::Incremental { compiled: 2 }
    );
    session.redo();
    assert_eq!(
        compare(&mut cache, &session),
        SceneUpdate::Incremental { compiled: 2 }
    );
    session.undo();
    compare(&mut cache, &session);
    session.execute(Command::AddFrame {
        bounds: Rect::new(90.0, 80.0, 625.0, 178.0),
    });
    let frame = session.selection().ids()[0];
    compare(&mut cache, &session);
    assert!(!session.history().can_redo());
    let clip = |scene: &Scene| {
        scene
            .ids()
            .iter()
            .position(|&id| id == a)
            .and_then(|i| scene.display().clips[i])
    };
    let before = clip(&cache.scene).ok_or("missing frame clip")?;
    session.execute(Command::Translate {
        ids: vec![frame],
        dx: 10.0,
        dy: 10.0,
    });
    compare(&mut cache, &session);
    assert_ne!(clip(&cache.scene), Some(before));
    session.execute(Command::CreateDocumentLayer {
        name: "覆盖层".into(),
    });
    let layer = session
        .last_change()
        .ok_or("missing layer receipt")?
        .layers_changed[0];
    compare(&mut cache, &session);
    session.execute(Command::MoveToDocumentLayer {
        ids: vec![spare],
        layer,
    });
    compare(&mut cache, &session);
    session.execute(Command::ReorderDocumentLayer { id: layer, to: 0 });
    compare(&mut cache, &session);
    assert_eq!(cache.scene.ids().first(), Some(&spare));
    let mut state = session
        .doc()
        .elements()
        .layer(layer)
        .ok_or("missing layer")?
        .clone();
    state.visible = false;
    session.execute(Command::UpdateDocumentLayer(state));
    compare(&mut cache, &session);
    assert!(!cache.scene.ids().contains(&spare));

    session.execute(Command::SetText {
        id: a,
        text: "one unseen revision".into(),
    });
    session.execute(Command::SetText {
        id: b,
        text: "another revision".into(),
    });
    assert_eq!(compare(&mut cache, &session), SceneUpdate::Full);
    session.load(Document::new());
    assert_eq!(compare(&mut cache, &session), SceneUpdate::Full);
    let other = Session::new();
    assert_eq!(compare(&mut cache, &other), SceneUpdate::Full);
    Ok(())
}

#[test]
fn formal_scene_svg_excludes_interaction_layers() -> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::{FontWeight, RasterImage, StrokeStyle, TextRun, TextStyle, WebpageSource};

    let mut session = Session::new();
    let mut view = CanvasView::new();
    let id = add_shape(&mut session, ShapeKind::Diamond, 100.);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(id),
        end: ArrowEndpoint::Free(Point::new(360., 132.)),
        style: Style {
            stroke_style: StrokeStyle::Dashed,
            ..Style::default()
        },
    });
    let arrow = session.selection().ids()[0];
    let runs = vec![TextRun {
        start: 0,
        end: 2,
        style: TextStyle {
            font_weight: Some(FontWeight::Bold),
            ..Default::default()
        },
    }];
    session.execute(Command::AddText {
        bounds: Rect::new(360., 100., 540., 164.),
        text: "中文 & <SVG>\n第二行".into(),
        text_runs: runs.clone(),
        style: Style::default(),
    });
    let text = session.selection().ids()[0];
    let ink = Style {
        stroke: [16, 80, 192, 128],
        fill: [32, 96, 128, 80],
        stroke_width: 4.,
        ..Style::default()
    };
    let points = vec![
        Point::new(120., 200.),
        Point::new(170., 190.),
        Point::new(230., 210.),
    ];
    let stroke_ids = add_brushes(&mut session, &points, &ink)?;
    // A real two-pixel PNG: one half-transparent colored pixel and one transparent pixel.
    let rgba = [192, 48, 16, 128, 0, 0, 0, 0];
    let data = RasterImage::new(
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEUlEQVR4nGM4YCDQwMDAwAAACjkBgY3ZqkAAAAAASUVORK5CYII=".into(),
        2, 1, rgba.to_vec(),
    ).ok_or("invalid PNG fixture")?;
    let image_bounds = Rect::new(120., 250., 220., 300.);
    session.execute(Command::AddImage {
        bounds: image_bounds,
        data: std::sync::Arc::new(data),
    });
    let image = session.selection().ids()[0];
    session.execute(Command::AddWebpage {
        bounds: Rect::new(280., 240., 520., 355.),
        source: WebpageSource::Html(
            "<script src='https://example.invalid/should-not-export.js'></script>".into(),
        ),
    });
    let webpage = session.selection().ids()[0];
    session.execute(Command::AddFrame {
        bounds: Rect::new(80., 80., 680., 370.),
    });
    let frame = session.selection().ids()[0];
    let cropped = Rect::new(80., 80., 680., 278.);
    session.execute(Command::Resize {
        id: frame,
        bounds: cropped,
    });
    session.execute(Command::MoveLayer { id: frame, to: 0 });
    session.selection_mut().set(vec![]);
    let scene = Scene::from_document(session.doc());
    assert_eq!(
        scene.ids(),
        &[
            frame,
            id,
            arrow,
            text,
            stroke_ids[0],
            stroke_ids[1],
            stroke_ids[2],
            stroke_ids[3],
            image,
            webpage
        ]
    );
    assert_eq!(
        scene.display().clips,
        [vec![None], vec![Some(cropped); 9]].concat()
    );
    assert!(
        matches!(&scene.display().items[3], DisplayItem::Text { text_runs, .. } if *text_runs == runs)
    );
    assert!(
        matches!(&scene.display().items[8], DisplayItem::Image { data, .. } if data.rgba() == rgba)
    );
    for (index, is_closed) in [false, true, false, true].into_iter().enumerate() {
        assert!(
            matches!(&scene.geometry()[4 + index], SceneGeometry::Brush(trace)
            if trace.is_closed() == is_closed && trace.samples().len() >= 3)
        );
    }
    let ctx = egui::Context::default();
    let output = ctx.run_ui(raw_input(vec![]), |ui| {
        view.draw_elements(ui.painter(), Pos2::ZERO, &session, None);
    });
    assert_eq!(view.scene_cache.scene, scene);
    let image_rect = view.screen_rect(Pos2::ZERO, image_bounds);
    let clip_rect = view.screen_rect(Pos2::ZERO, cropped);
    let image_paint = output
        .shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Mesh(mesh)
                if mesh.texture_id != egui::TextureId::default()
                    && mesh.calc_bounds() == image_rect =>
            {
                Some((item.clip_rect, mesh.texture_id))
            }
            _ => None,
        })
        .ok_or("image was not painted")?;
    assert_eq!(image_paint.0, clip_rect);
    let texture = output
        .textures_delta
        .set
        .get(&image_paint.1)
        .and_then(|deltas| deltas.first())
        .ok_or("missing image texture")?;
    let egui::ImageData::Color(pixels) = &texture.image;
    assert_eq!(pixels.size, [2, 1]);
    assert_eq!(
        pixels.pixels,
        [brush::color([192, 48, 16, 128]), Color32::TRANSPARENT]
    );
    output.drop_without_applying_deltas();
    let svg = scene.svg_sample()?;
    assert!(svg.contains("中文 &amp; &lt;SVG&gt;"));
    assert!(svg.contains("240,132 360,132"));
    assert!(svg.contains("第二行"));
    assert!(svg.contains(r#"stroke-dasharray="8 5""#));
    assert!(svg.contains(r#"stroke-opacity="0.5019608""#));
    assert_eq!(svg.matches("<g class=").count(), 7);
    assert_eq!(svg.matches("<clipPath ").count(), 9);
    assert!(svg.contains(r#"<rect x="80" y="80" width="600" height="198"/>"#));
    assert!(svg.contains("静态 HTML"));
    assert!(!svg.contains("<script") && !svg.contains("example.invalid"));
    session.selection_mut().set(vec![id]);
    view.style_preview = Some((
        id,
        Style {
            fill: [255, 0, 0, 255],
            ..Style::default()
        },
    ));
    view.ink = PenGesture::begin(&session, points[0], ink.clone()).map(InkGesture::Pen);
    let mut laser = ink;
    laser.brush.kind = BrushKind::Laser;
    view.laser.push_back(LaserTrail {
        points,
        style: laser,
        released_at: 0.,
    });
    let (preview, active) = view.screen_display(&session, None);
    assert!(active);
    assert!(
        matches!(&preview.items[1],DisplayItem::Shape(s) if s.selected && s.style.fill==[255,0,0,255])
    );
    assert_eq!(
        svg,
        lineto_render::Scene::from_document(session.doc()).svg_sample()?
    );
    let path = std::env::temp_dir().join(format!("scene-{}.lto", std::process::id()));
    lineto_io::save(&path, session.doc())?;
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(&path)?;
    let restored = lineto_render::Scene::from_document(&reopened);
    assert_eq!(restored, scene);
    assert_eq!(restored.svg_sample()?, svg);
    if std::env::var_os("LINETO_WRITE_SVG_SAMPLE").is_some() {
        std::fs::write(std::env::temp_dir().join("architecture-stage5.svg"), svg)?;
    }
    Ok(())
}

fn add_brushes(
    session: &mut Session,
    points: &[Point],
    ink: &Style,
) -> Result<Vec<ElementId>, Box<dyn std::error::Error>> {
    use lineto_doc::BrushFill;
    let mut stroke_ids = Vec::new();
    for (i, (kind, fill)) in [
        (BrushKind::Ballpoint, BrushFill::None),
        (BrushKind::Fountain, BrushFill::Solid),
        (BrushKind::Highlighter, BrushFill::None),
        (BrushKind::Crayon, BrushFill::Hatch),
    ]
    .into_iter()
    .enumerate()
    {
        let mut stroke_points: Vec<_> = points
            .iter()
            .map(|p| Point::new(p.x + 140.0 * i as f64, p.y))
            .collect();
        if fill != BrushFill::None {
            stroke_points.push(stroke_points[0]);
        }
        let mut style = ink.clone();
        style.brush.kind = kind;
        style.brush.fill = fill;
        let CommandOutcome::Applied { changed } = session.execute(Command::AddStroke {
            points: stroke_points,
            style,
        }) else {
            return Err(format!("could not add {kind:?} stroke").into());
        };
        let [id] = changed.as_slice() else {
            return Err("expected one new stroke".into());
        };
        stroke_ids.push(*id);
    }
    Ok(stroke_ids)
}
