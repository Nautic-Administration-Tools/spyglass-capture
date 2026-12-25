use super::*;
use Input::*;

/// A 150% monitor left of and above the primary 100% one.
fn monitors() -> Vec<Monitor> {
    vec![
        Monitor {
            id: "main".into(),
            area: Rect::new(0, 0, 1920, 1080),
            scale: 1.0,
            primary: true,
        },
        Monitor {
            id: "left".into(),
            area: Rect::new(-2880, -300, 2880, 1620),
            scale: 1.5,
            primary: false,
        },
    ]
}

fn windows() -> Vec<WindowInfo> {
    let w = |id, title: &str, area| WindowInfo {
        covered: false,
        corner: 0,
        id,
        title: title.into(),
        app: "demo.exe".into(),
        area,
    };
    vec![
        w(1, "Front", Rect::new(100, 100, 400, 300)),
        w(2, "Back", Rect::new(50, 50, 800, 600)),
        w(3, "Half outside", Rect::new(1800, 900, 500, 500)),
        w(4, "Outside", Rect::new(9000, 9000, 50, 50)),
    ]
}

fn selector(mode: Mode) -> Selector {
    Selector::new(
        Rect::new(-2880, -300, 4800, 1620),
        monitors(),
        windows(),
        mode,
    )
}

fn run(s: &mut Selector, inputs: &[Input]) -> Outcome {
    let mut last = Outcome::Continue;
    for input in inputs {
        last = s.handle(*input);
    }
    last
}

fn finished(outcome: Outcome) -> Choice {
    match outcome {
        Outcome::Finished(choice) => choice,
        other => panic!("not finished: {other:?}"),
    }
}

/// Leaves this rectangle open for adjusting.
fn adjusting(area: Rect) -> Selector {
    let mut s = selector(Mode::Region);
    let end = (area.right() - 1, area.bottom() - 1);
    run(
        &mut s,
        &[
            Pressed(area.x, area.y),
            Moved(end.0, end.1),
            Released { keep: true },
        ],
    );
    assert_eq!(s.area(), Some(area));
    s
}

#[test]
fn drag_works_in_every_direction() {
    let corners = [
        ((10, 20), (109, 69)),
        ((109, 69), (10, 20)),
        ((109, 20), (10, 69)),
    ];
    for (from, to) in corners {
        let mut s = selector(Mode::Region);
        let out = run(
            &mut s,
            &[
                Pressed(from.0, from.1),
                Moved(to.0, to.1),
                Released { keep: false },
            ],
        );
        assert_eq!(finished(out).area, Rect::new(10, 20, 100, 50));
    }
}

#[test]
fn drag_crosses_monitors_and_stops_at_the_desktop() {
    let mut s = selector(Mode::Region);
    let out = run(
        &mut s,
        &[
            Pressed(-9999, -9999),
            Moved(9999, 9999),
            Released { keep: false },
        ],
    );
    assert_eq!(finished(out).area, Rect::new(-2880, -300, 4800, 1620));
}

#[test]
fn click_takes_the_front_window_and_a_small_move_is_still_a_click() {
    let mut s = selector(Mode::Region);
    s.handle(Moved(120, 120));
    assert_eq!(s.highlight().unwrap().area, Rect::new(100, 100, 400, 300));
    let out = run(
        &mut s,
        &[Pressed(120, 120), Moved(122, 121), Released { keep: false }],
    );
    let choice = finished(out);
    assert_eq!(choice.area, Rect::new(100, 100, 400, 300));
    assert_eq!(
        choice.source,
        Source::Window {
            title: "Front".into(),
            app: "demo.exe".into()
        }
    );
}

#[test]
fn click_on_nothing_keeps_the_overlay_open() {
    let mut s = selector(Mode::Region);
    let out = run(&mut s, &[Pressed(-500, 0), Released { keep: false }]);
    assert_eq!((out, s.area()), (Outcome::Continue, None));
}

#[test]
fn window_partly_outside_is_clamped_and_one_fully_outside_is_dropped() {
    let mut s = selector(Mode::Window);
    let out = run(&mut s, &[Pressed(1850, 950), Released { keep: false }]);
    assert_eq!(finished(out).area, Rect::new(1800, 900, 120, 420));
    assert_eq!(s.windows.len(), 3);
}

#[test]
fn window_mode_ignores_dragging() {
    let mut s = selector(Mode::Window);
    let out = run(&mut s, &[Pressed(120, 120), Moved(900, 900), Moved(60, 60)]);
    assert_eq!((out, s.area()), (Outcome::Continue, None));
    let out = s.handle(Released { keep: false });
    assert_eq!(finished(out).area, Rect::new(50, 50, 800, 600));
}

#[test]
fn full_screen_takes_the_monitor_under_the_pointer() {
    let mut s = selector(Mode::FullScreen);
    let out = run(&mut s, &[Pressed(-5, 5), Released { keep: false }]);
    let choice = finished(out);
    assert_eq!(choice.area, Rect::new(-2880, -300, 2880, 1620));
    assert_eq!(choice.source, Source::Monitor { id: "left".into() });
}

#[test]
fn full_screen_finishes_at_once_with_one_monitor() {
    let one = vec![monitors().remove(0)];
    let mut s = Selector::new(one[0].area, one, vec![], Mode::Region);
    let choice = finished(s.handle(SetMode(Mode::FullScreen)));
    assert_eq!(choice.area, Rect::new(0, 0, 1920, 1080));
}

#[test]
fn every_handle_resizes_its_own_edges() {
    let start = Rect::new(200, 200, 100, 80);
    let expected = [
        Rect::new(195, 193, 105, 87),
        Rect::new(200, 193, 100, 87),
        Rect::new(200, 193, 95, 87),
        Rect::new(200, 200, 95, 80),
        Rect::new(200, 200, 95, 73),
        Rect::new(200, 200, 100, 73),
        Rect::new(195, 200, 105, 73),
        Rect::new(195, 200, 105, 80),
    ];
    for (handle, want) in HANDLES.iter().zip(expected) {
        let mut s = adjusting(start);
        let (x, y) = handle_position(start, *handle);
        // Two pixels off the handle: the rectangle must not jump.
        run(&mut s, &[Pressed(x + 2, y + 1)]);
        assert_eq!(s.area(), Some(start), "{handle:?}");
        run(&mut s, &[Moved(x - 3, y - 6), Released { keep: false }]);
        assert_eq!(s.area(), Some(want), "{handle:?}");
        assert!(
            s.is_adjusting(),
            "adjusting ends with Enter, not with a release"
        );
    }
}

#[test]
fn a_handle_can_pass_the_opposite_edge() {
    let mut s = adjusting(Rect::new(200, 200, 100, 80));
    run(&mut s, &[Pressed(300, 240), Moved(150, 240)]);
    assert_eq!(s.area(), Some(Rect::new(150, 200, 50, 80)));
    run(&mut s, &[Moved(200, 240)]);
    assert_eq!(s.area(), Some(Rect::new(200, 200, 1, 80)));
}

#[test]
fn arrows_move_by_one_or_ten_and_stop_at_the_edge() {
    let mut s = adjusting(Rect::new(5, 5, 50, 40));
    run(
        &mut s,
        &[Arrow {
            dx: arrow_step(false),
            dy: 0,
            resize: false,
        }],
    );
    run(
        &mut s,
        &[Arrow {
            dx: 0,
            dy: arrow_step(true),
            resize: false,
        }],
    );
    assert_eq!(s.area(), Some(Rect::new(6, 15, 50, 40)));
    for _ in 0..300 {
        run(
            &mut s,
            &[Arrow {
                dx: 10,
                dy: 10,
                resize: false,
            }],
        );
    }
    assert_eq!(s.area(), Some(Rect::new(1870, 1280, 50, 40)));
}

#[test]
fn arrows_can_resize_down_to_one_pixel() {
    let mut s = adjusting(Rect::new(5, 5, 12, 40));
    run(
        &mut s,
        &[Arrow {
            dx: 1,
            dy: 0,
            resize: true,
        }],
    );
    assert_eq!(s.area(), Some(Rect::new(5, 5, 13, 40)));
    for _ in 0..5 {
        run(
            &mut s,
            &[Arrow {
                dx: -10,
                dy: 0,
                resize: true,
            }],
        );
    }
    assert_eq!(s.area(), Some(Rect::new(5, 5, 1, 40)));
}

#[test]
fn arrows_nudge_the_corner_while_dragging() {
    let mut s = selector(Mode::Region);
    run(
        &mut s,
        &[
            Pressed(10, 10),
            Moved(50, 50),
            Arrow {
                dx: 1,
                dy: 0,
                resize: false,
            },
        ],
    );
    assert_eq!(s.area(), Some(Rect::new(10, 10, 42, 41)));
    // The nudge stays when the mouse moves on.
    run(&mut s, &[Moved(60, 50)]);
    assert_eq!(s.area(), Some(Rect::new(10, 10, 52, 41)));
}

#[test]
fn keyboard_alone_can_select() {
    let mut s = selector(Mode::Region);
    run(
        &mut s,
        &[Arrow {
            dx: 1,
            dy: 0,
            resize: false,
        }],
    );
    assert_eq!(s.area(), Some(Rect::new(720, 380, 480, 320)));
    let choice = finished(s.handle(Enter));
    assert_eq!(choice.source, Source::Region);

    let mut s = selector(Mode::Window);
    let next = Arrow {
        dx: 1,
        dy: 0,
        resize: false,
    };
    run(&mut s, &[next, next]);
    assert_eq!(finished(s.handle(Enter)).area, Rect::new(50, 50, 800, 600));

    let mut s = selector(Mode::FullScreen);
    run(&mut s, &[next, next]);
    assert_eq!(
        s.highlight().unwrap().source,
        Source::Monitor { id: "left".into() }
    );
}

#[test]
fn space_moves_the_selection_while_dragging() {
    let mut s = selector(Mode::Region);
    run(
        &mut s,
        &[Pressed(10, 10), Moved(59, 49), Space(true), Moved(79, 59)],
    );
    assert_eq!(s.area(), Some(Rect::new(30, 20, 50, 40)));
    run(&mut s, &[Space(false), Moved(89, 59)]);
    assert_eq!(s.area(), Some(Rect::new(30, 20, 60, 40)));
}

#[test]
fn space_or_a_drag_inside_moves_an_open_selection() {
    let mut s = adjusting(Rect::new(100, 100, 50, 50));
    run(
        &mut s,
        &[Pressed(120, 120), Moved(130, 125), Released { keep: false }],
    );
    assert_eq!(s.area(), Some(Rect::new(110, 105, 50, 50)));
    run(&mut s, &[Space(true), Moved(140, 125)]);
    assert_eq!(s.area(), Some(Rect::new(120, 105, 50, 50)));
}

#[test]
fn escape_cancels_from_every_state() {
    for mut s in [selector(Mode::Region), adjusting(Rect::new(1, 1, 50, 50))] {
        assert_eq!(s.handle(Cancel), Outcome::Cancelled);
    }
    let mut s = selector(Mode::Window);
    assert_eq!(
        run(&mut s, &[Pressed(120, 120), Cancel]),
        Outcome::Cancelled
    );
}

#[test]
fn enter_without_a_target_does_nothing() {
    assert_eq!(selector(Mode::Region).handle(Enter), Outcome::Continue);
}

#[test]
fn switching_between_region_and_text_keeps_the_selection() {
    let mut s = adjusting(Rect::new(10, 10, 50, 50));
    s.handle(SetMode(Mode::Text));
    let choice = finished(s.handle(Enter));
    assert_eq!(
        (choice.area, choice.mode),
        (Rect::new(10, 10, 50, 50), Mode::Text)
    );
    let mut s = adjusting(Rect::new(10, 10, 50, 50));
    s.handle(SetMode(Mode::Window));
    assert_eq!(s.area(), None);
}

#[test]
fn points_and_pixels_agree_at_every_scale() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
        let area = Rect::new(-2880, -300, 2880, 1620);
        let map = ScreenMap::new(area, area.width as f32 / scale);
        for x in (area.x..area.right())
            .step_by(7)
            .chain([area.x, area.right() - 1])
        {
            let y = area.y + (x - area.x) / 2;
            let (px, py) = map.to_points(x, y);
            assert_eq!(map.to_pixel(px, py), (x, y), "scale {scale}");
        }
    }
}

#[test]
fn points_outside_the_window_reach_the_neighbour_monitor() {
    let map = ScreenMap::new(Rect::new(-2880, -300, 2880, 1620), 1920.0);
    assert_eq!(map.to_pixel(1920.0 + 10.0, 200.0), (15, 0));
    assert_eq!(map.to_pixel(-10.0, 0.0), (-2895, -300));
}

#[test]
fn video_takes_an_area_a_window_or_with_f_a_whole_screen() {
    let mut s = selector(Mode::Video);
    s.handle(Moved(200, 200));
    s.handle(Pressed(200, 200));
    let choice = finished(s.handle(Released { keep: false }));
    assert_eq!((choice.mode, choice.window), (Mode::Video, Some(1)));

    let mut s = selector(Mode::Video);
    assert_eq!(s.handle(SetMode(Mode::FullScreen)), Outcome::Continue);
    assert_eq!(s.mode(), Mode::Video);
    s.handle(Moved(200, 200));
    s.handle(Pressed(200, 200));
    let choice = finished(s.handle(Released { keep: false }));
    assert_eq!(
        (choice.mode, choice.area),
        (Mode::Video, Rect::new(0, 0, 1920, 1080))
    );
    // Choosing Video again brings back areas and windows; R goes back to pictures.
    s.handle(SetMode(Mode::Video));
    assert!(!s.takes_screens());
    s.handle(SetMode(Mode::Region));
    assert_eq!(s.mode(), Mode::Region);
}
