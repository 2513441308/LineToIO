use super::super::tests::painted_shapes;
use super::*;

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
        out.drop_without_applying_deltas();
        bounds
    };
    let mut expanded = Rect::NOTHING;
    (0..3).for_each(|_| expanded = frame(&mut app, vec![]));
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
    let moving = (0..6).fold(expanded, |_, _| frame(&mut app, vec![]));
    assert!(moving.width() < expanded.width() && moving.width() > 80.0);
    let mut collapsed = moving;
    (0..30).for_each(|_| collapsed = frame(&mut app, vec![]));
    assert_eq!(collapsed.size(), egui::Vec2::splat(80.0));
    assert_eq!(collapsed.center(), center);
    assert!(!collapsed.contains(egui::pos2(expanded.left() + 25.0, center.y)));
    frame(&mut app, click(true));
    frame(&mut app, click(false));
    assert!(app.toolbar_expanded);
    let mut reopened = collapsed;
    (0..35).for_each(|_| reopened = frame(&mut app, vec![]));
    assert_eq!(reopened, expanded);
}
