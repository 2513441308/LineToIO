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
    let mut left = LEFT_TOOLS.to_vec();
    let mut right = RIGHT_TOOLS.to_vec();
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
    let (base, ..) = frame(&mut app, 1100.0, [LEFT_TOOLS, RIGHT_TOOLS], vec![]);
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
