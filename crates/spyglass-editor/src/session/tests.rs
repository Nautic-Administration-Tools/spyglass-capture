use super::{gesture::Aim, *};

const REACH: f32 = 6.0;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn session(tool: Tool) -> Session {
    let mut s = Session::new(Document::default(), 1200, 900);
    s.set_tool(tool);
    s
}

fn drag(s: &mut Session, from: Point, to: Point) {
    s.press(from, REACH);
    s.drag(p((from.x + to.x) / 2.0, (from.y + to.y) / 2.0), false);
    s.drag(to, false);
    s.release();
}

fn click(s: &mut Session, at: Point) {
    s.press(at, REACH);
    s.release();
}

fn count(s: &Session) -> usize {
    s.document().annotations.len()
}

fn numbers(s: &Session) -> Vec<u32> {
    let all = &s.document().annotations;
    all.iter().filter_map(step_number).collect()
}

fn area(s: &Session) -> Rect {
    edit::bounds(s.selected().expect("selected")).unwrap()
}

#[test]
fn a_new_shape_is_selected_and_can_be_changed_at_once() {
    let mut s = session(Tool::Box);
    drag(&mut s, p(100.0, 100.0), p(300.0, 200.0));
    assert_eq!(area(&s), Rect::new(100, 100, 200, 100));
    assert!(s.take_change().is_some());
    assert!(s.take_change().is_none());
    // Still the box tool: the edge moves it, a corner resizes it.
    drag(&mut s, p(150.0, 100.0), p(160.0, 130.0));
    assert_eq!(area(&s), Rect::new(110, 130, 200, 100));
    drag(&mut s, p(310.0, 230.0), p(400.0, 300.0));
    assert_eq!(area(&s), Rect::new(110, 130, 290, 170));
    s.set_color([1, 2, 3, 255]);
    s.set_filled(true);
    assert_eq!(count(&s), 1);
    let a = s.selected().unwrap();
    assert_eq!(a.style.color, [1, 2, 3, 255]);
    assert!(matches!(a.shape, Shape::Box { filled: true, .. }));
    for _ in 0..5 {
        assert!(s.can_undo());
        s.undo();
    }
    assert!(!s.can_undo());
    assert_eq!(count(&s), 0);
}

#[test]
fn grabbing_beside_a_handle_does_not_make_it_jump() {
    let mut s = session(Tool::Box);
    drag(&mut s, p(100.0, 100.0), p(300.0, 200.0));
    drag(&mut s, p(303.0, 202.0), p(313.0, 212.0));
    assert_eq!(area(&s), Rect::new(100, 100, 210, 110));
}

#[test]
fn a_click_selects_and_a_drag_draws_on_top() {
    let mut s = session(Tool::Hide);
    drag(&mut s, p(100.0, 100.0), p(400.0, 300.0));
    s.set_tool(Tool::Arrow);
    assert!(s.selected().is_none());
    assert_eq!(s.aim(p(200.0, 200.0), REACH), Aim::Pick);
    click(&mut s, p(200.0, 200.0));
    assert_eq!(s.kind(), Some(Kind::Hide));
    click(&mut s, p(800.0, 800.0));
    assert!(s.selected().is_none());
    drag(&mut s, p(200.0, 200.0), p(600.0, 500.0));
    assert_eq!((count(&s), s.kind()), (2, Some(Kind::Arrow)));
}

#[test]
fn a_click_without_a_drag_leaves_nothing() {
    for tool in [Tool::Arrow, Tool::Box, Tool::Pen, Tool::Hide, Tool::Crop] {
        let mut s = session(tool);
        click(&mut s, p(50.0, 50.0));
        assert_eq!((count(&s), s.can_undo()), (0, false), "{tool:?}");
        assert!(s.take_change().is_none());
    }
}

#[test]
fn pen_strokes_can_cross_but_a_clicked_one_moves() {
    let mut s = session(Tool::Pen);
    drag(&mut s, p(100.0, 100.0), p(200.0, 200.0));
    assert!(s.handles(REACH).is_empty() && s.selected().is_some());
    drag(&mut s, p(150.0, 150.0), p(100.0, 200.0));
    assert_eq!(count(&s), 2);
    click(&mut s, p(120.0, 120.0));
    assert!(!s.handles(REACH).is_empty());
    let before = area(&s);
    drag(&mut s, p(120.0, 120.0), p(170.0, 120.0));
    assert_eq!((count(&s), area(&s).x), (2, before.x + 50));
}

#[test]
fn steps_count_and_renumber() {
    let mut s = session(Tool::Step);
    for x in [100.0, 200.0, 300.0, 400.0] {
        click(&mut s, p(x, 100.0));
    }
    assert_eq!(numbers(&s), [1, 2, 3, 4]);
    click(&mut s, p(200.0, 100.0));
    assert_eq!(count(&s), 4, "a click on a step selects it");
    assert!(s.delete());
    assert_eq!(numbers(&s), [1, 2, 3]);
    s.undo();
    assert_eq!(numbers(&s), [1, 2, 3, 4]);
    s.redo();
    click(&mut s, p(500.0, 100.0));
    assert_eq!(numbers(&s), [1, 2, 3, 4]);
    s.duplicate();
    assert_eq!(numbers(&s), [1, 2, 3, 4, 5]);
}

#[test]
fn escape_ends_one_thing_at_a_time() {
    let mut s = session(Tool::Box);
    drag(&mut s, p(100.0, 100.0), p(300.0, 200.0));
    s.press(p(150.0, 100.0), REACH);
    s.drag(p(500.0, 500.0), false);
    assert!(s.escape(), "the drag");
    assert_eq!(area(&s), Rect::new(100, 100, 200, 100));
    s.drag(p(600.0, 600.0), false);
    assert_eq!(area(&s).x, 100, "the rest of the drag is ignored");
    assert!(s.escape(), "the selection");
    assert!(s.selected().is_none());
    assert!(s.escape(), "the tool");
    assert_eq!(s.tool(), Tool::Select);
    assert!(!s.escape());
    assert_eq!(count(&s), 1);
    // A shape that is being drawn disappears.
    s.set_tool(Tool::Arrow);
    s.press(p(10.0, 10.0), REACH);
    s.drag(p(500.0, 500.0), false);
    assert_eq!(count(&s), 2);
    s.escape();
    assert_eq!(count(&s), 1);
}

#[test]
fn text_is_one_step_and_an_empty_one_disappears() {
    let mut s = session(Tool::Text);
    s.press(p(100.0, 100.0), REACH);
    assert!(s.typing().is_some());
    s.set_text("Wrong");
    s.set_text("Wrong berth\nÅngström 船");
    let saved = s.take_change().expect("saved while typing");
    assert_eq!(saved.annotations.len(), 1);
    s.set_color([5, 5, 5, 255]);
    s.escape();
    assert!(s.typing().is_none() && s.selected().is_some());
    s.undo();
    assert_eq!((count(&s), s.can_undo()), (0, false));
    s.redo();
    let id = s.document().annotations[0].id;
    assert_eq!(s.document().annotations[0].style.color, [5, 5, 5, 255]);

    assert!(s.edit_text(id));
    s.set_text("  ");
    assert_eq!(s.take_change().unwrap().annotations.len(), 0);
    s.finish_action();
    assert_eq!(count(&s), 0);
    s.undo();
    assert_eq!(count(&s), 1, "removing the letters can be undone");

    s.press(p(500.0, 500.0), REACH);
    s.finish_action();
    assert_eq!((count(&s), s.can_redo()), (1, true), "no empty step");
}

#[test]
fn a_click_on_text_with_the_text_tool_edits_it() {
    let mut s = session(Tool::Text);
    s.press(p(100.0, 100.0), REACH);
    s.set_text("Berth 4");
    s.finish_action();
    s.select(None);
    s.press(p(110.0, 100.0), REACH);
    assert_eq!((count(&s), s.typing().is_some()), (1, true));
}

#[test]
fn copies_are_moved_a_little_and_stay_on_the_picture() {
    let mut s = session(Tool::Box);
    drag(&mut s, p(1000.0, 700.0), p(1190.0, 890.0));
    assert!(!s.can_paste() && s.copy_shape());
    for _ in 0..30 {
        assert!(s.paste());
    }
    assert_eq!(count(&s), 31);
    let whole = s.whole();
    for a in &s.document().annotations {
        assert!(edit::bounds(a).unwrap().intersect(&whole).is_some());
    }
    let mut ids: Vec<_> = s.document().annotations.iter().map(|a| a.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 31);
    drag(&mut s, p(1100.0, 820.0), p(1100.0, 820.0));
    s.nudge(9000.0, 0.0);
    assert!(edit::bounds(s.document().annotations.last().unwrap()).is_some());
}

#[test]
fn a_shape_cannot_be_lost_outside_the_picture() {
    let mut s = session(Tool::Hide);
    drag(&mut s, p(100.0, 100.0), p(200.0, 200.0));
    drag(&mut s, p(150.0, 150.0), p(-5000.0, 9000.0));
    let left = area(&s);
    assert!(left.right() >= 5 && left.y <= 895, "{left:?}");
}

#[test]
fn nudges_are_one_step() {
    let mut s = session(Tool::Hide);
    drag(&mut s, p(100.0, 100.0), p(200.0, 200.0));
    for _ in 0..5 {
        s.nudge(1.0, 0.0);
    }
    assert_eq!(area(&s).x, 105);
    s.stretch(10.0, 0.0);
    assert_eq!(area(&s).width, 110);
    s.undo();
    s.undo();
    assert_eq!(area(&s), Rect::new(100, 100, 100, 100));
}

#[test]
fn a_large_cover_is_simplified_only_while_it_is_dragged() {
    let mut s = session(Tool::Hide);
    s.press(p(100.0, 100.0), REACH);
    s.drag(p(300.0, 300.0), false);
    assert!(s.dragged_cover().is_none(), "small ones are quick");
    s.drag(p(900.0, 700.0), false);
    assert!(matches!(
        s.dragged_cover(),
        Some((_, _, Cover::Solid, [0, 0, 0, 255]))
    ));
    s.release();
    assert!(s.dragged_cover().is_none());
}

#[test]
fn order_changes_what_is_on_top() {
    let mut s = session(Tool::Highlight);
    for x in [100.0, 150.0, 300.0] {
        let (from, to) = (p(x, 100.0), p(x + 100.0, 200.0));
        s.select(None);
        drag(&mut s, from, to);
    }
    let ids = |s: &Session| -> Vec<u64> { s.document().annotations.iter().map(|a| a.id).collect() };
    assert_eq!(ids(&s), [1, 2, 3]);
    assert!(!s.can_order(true) && s.can_order(false));
    s.order(false);
    assert_eq!(ids(&s), [3, 1, 2]);
    s.order(true);
    assert_eq!(ids(&s), [1, 2, 3]);
    s.undo();
    assert_eq!(ids(&s), [3, 1, 2]);
}

#[test]
fn crop_can_be_drawn_moved_resized_and_removed() {
    let mut s = session(Tool::Crop);
    drag(&mut s, p(300.0, 200.0), p(900.0, 700.0));
    assert_eq!(s.document().crop, Some(Rect::new(300, 200, 600, 500)));
    drag(&mut s, p(500.0, 400.0), p(5000.0, 410.0));
    assert_eq!(s.document().crop, Some(Rect::new(600, 210, 600, 500)));
    drag(&mut s, p(600.0, 300.0), p(700.0, 300.0));
    assert_eq!(s.document().crop, Some(Rect::new(700, 210, 500, 500)));
    s.nudge(-10.0, 0.0);
    s.stretch(0.0, 5.0);
    assert_eq!(s.document().crop, Some(Rect::new(690, 210, 500, 505)));
    s.remove_crop();
    assert_eq!(s.document().crop, None);
    s.undo();
    assert!(s.document().crop.is_some());
    // Dragging the edges back out also removes it.
    s.remove_crop();
    drag(&mut s, p(0.0, 450.0), p(100.0, 450.0));
    assert_eq!(s.document().crop, Some(Rect::new(100, 0, 1100, 900)));
    drag(&mut s, p(100.0, 450.0), p(-50.0, 450.0));
    assert_eq!(s.document().crop, None);
}

#[test]
fn shift_draws_squares_and_straight_lines() {
    let mut s = session(Tool::Box);
    s.press(p(100.0, 100.0), REACH);
    s.drag(p(300.0, 160.0), true);
    s.release();
    assert_eq!(area(&s), Rect::new(100, 100, 200, 200));
    s.set_tool(Tool::Line);
    s.press(p(500.0, 500.0), REACH);
    s.drag(p(700.0, 510.0), true);
    s.release();
    assert!(matches!(s.selected().unwrap().shape, Shape::Line { to, .. } if to.y == 500.0));
}

#[test]
fn settings_are_remembered_per_kind() {
    let mut s = session(Tool::Arrow);
    s.set_color([0, 0, 255, 255]);
    let thick = s.sizes().widths[2];
    s.set_thickness(thick);
    assert!(!s.can_undo(), "settings alone are no edit");
    s.set_tool(Tool::Highlight);
    assert_eq!(s.color(), Some(Kind::Highlight.colors()[0].1));
    s.set_tool(Tool::Box);
    drag(&mut s, p(10.0, 10.0), p(90.0, 90.0));
    let style = &s.selected().unwrap().style;
    assert_eq!((style.color, style.width), ([0, 0, 255, 255], thick));
    s.set_tool(Tool::Hide);
    assert_eq!((s.cover(), s.color()), (Cover::Solid, Some([0, 0, 0, 255])));
}

#[test]
fn the_keyboard_can_place_and_select() {
    let mut s = session(Tool::Arrow);
    s.place(p(600.0, 450.0));
    s.set_tool(Tool::Step);
    s.place(p(600.0, 450.0));
    assert_eq!(count(&s), 2);
    s.select_next(true);
    assert_eq!(s.kind(), Some(Kind::Arrow));
    s.select_next(false);
    assert_eq!(s.kind(), Some(Kind::Step));
    s.set_tool(Tool::Text);
    s.place(p(600.0, 450.0));
    assert!(s.typing().is_some());
}

#[test]
fn an_opened_document_never_reuses_an_id() {
    let mut d = Document::default();
    d.annotations.push(Annotation {
        id: 41,
        ..as_box(Rect::new(0, 0, 9, 9))
    });
    let mut s = Session::new(d, 1200, 900);
    s.set_tool(Tool::Step);
    s.place(p(600.0, 450.0));
    assert_eq!(s.selected().unwrap().id, 42);
}
