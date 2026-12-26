//! Texts, switches, choices and dialogs that every window uses.
use super::{
    color as tint, current, edge, icons, semibold,
    widgets::{chosen_mark, describe, show_focus},
    RADIUS,
};
use eframe::egui::{
    self, accesskit::Live, vec2, Align2, Color32, Context, FontId, Id, Label, Modal, Rect,
    Response, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, TextBuffer, TextEdit, Ui,
    Vec2, WidgetInfo,
};
use spyglass_ui_model::icons::Icon;

pub fn title(ui: &mut Ui, text: &str) -> Response {
    let p = current(ui.ctx());
    let rich = RichText::new(text).font(semibold(17.0)).heading();
    as_heading(ui.label(rich.color(tint(p.text))), text)
}

/// Screen readers jump from heading to heading.
fn as_heading(response: Response, text: &str) -> Response {
    describe(&response, |node| {
        node.set_role(Role::Heading);
        node.clear_value();
        node.set_label(text);
    });
    response
}

/// A screen reader says this text by itself when it appears or changes.
pub fn announce(response: &Response) {
    describe(response, |node| node.set_live(Live::Polite));
}

pub fn heading(ui: &mut Ui, text: &str) -> Response {
    let p = current(ui.ctx());
    let rich = RichText::new(text).font(semibold(13.5)).color(tint(p.text));
    as_heading(ui.label(rich), text)
}

pub fn text(ui: &mut Ui, text: &str) -> Response {
    let p = current(ui.ctx());
    ui.add(Label::new(RichText::new(text).color(tint(p.text))).wrap())
}

pub fn muted(ui: &mut Ui, text: &str) -> Response {
    let p = current(ui.ctx());
    ui.add(Label::new(RichText::new(text).size(12.0).color(tint(p.muted))).wrap())
}

/// A sentence about something that went wrong, or a warning.
pub fn trouble(ui: &mut Ui, text: &str) {
    let p = current(ui.ctx());
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        icons::paint(ui.painter(), rect, Icon::Warning, p);
        announce(&ui.add(Label::new(RichText::new(text).color(tint(p.warn))).wrap()));
    });
}

/// An on and off switch. The label stands beside it, so only the name is spoken.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let p = current(ui.ctx());
    let (rect, mut response) = ui.allocate_exact_size(vec2(36.0, 28.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let info = |on| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on, name);
    response.widget_info(|| info(*on));
    let track = Rect::from_center_size(rect.center(), vec2(34.0, 18.0));
    let (fill, line, knob) = match (*on, ui.is_enabled()) {
        (true, true) => (tint(p.accent), tint(p.accent), tint(p.on_accent)),
        (true, false) => (tint(p.muted), tint(p.muted), tint(p.window)),
        // The outline carries the shape, so it needs more contrast than a border.
        (false, _) => (tint(p.window), tint(p.muted), tint(p.muted)),
    };
    let stroke = Stroke::new(1.5, line);
    ui.painter()
        .rect(track, 9.0, fill, stroke, StrokeKind::Inside);
    let x = if *on {
        track.right() - 9.0
    } else {
        track.left() + 9.0
    };
    ui.painter()
        .circle_filled(egui::pos2(x, track.center().y), 5.5, knob);
    show_focus(ui, &response, track.expand(2.0));
    response
}

/// A button without an icon that can be chosen. `name` is what a screen reader says.
pub fn chip(ui: &mut Ui, label: &str, name: &str, on: bool) -> Response {
    chip_of(ui, label, name, on, Role::Button, None)
}

fn chip_of(
    ui: &mut Ui,
    label: &str,
    name: &str,
    on: bool,
    role: Role,
    width: Option<f32>,
) -> Response {
    let p = current(ui.ctx());
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), font, tint(p.text));
    let size = vec2(width.unwrap_or(galley.size().x + 20.0), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(role, ui.is_enabled(), name);
        info.selected = Some(on);
        info
    });
    let hot = response.hovered() || response.has_focus();
    let (fill, line) = match (on, hot) {
        (true, _) => (tint(p.hover), Stroke::new(1.5, tint(p.accent))),
        (_, true) => (tint(p.hover), Stroke::new(1.0, tint(edge(p)))),
        _ => (tint(p.surface), Stroke::new(1.0, tint(edge(p)))),
    };
    ui.painter()
        .rect(rect, RADIUS, fill, line, StrokeKind::Inside);
    let at = match width {
        Some(_) => Align2::LEFT_CENTER.align_size_within_rect(galley.size(), rect.shrink(10.0)),
        None => Align2::CENTER_CENTER.align_size_within_rect(galley.size(), rect),
    };
    ui.painter_at(rect).galley(at.min, galley, tint(p.text));
    if on {
        chosen_mark(ui, rect, p);
    }
    show_focus(ui, &response, rect);
    response
}

/// Two to four choices side by side. True when the choice changed.
pub fn choices<T: PartialEq + Copy>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // As high as a chip, so that they line up with what is beside them.
        ui.spacing_mut().interact_size.y = 28.0;
        for (option, label) in options {
            let on = *value == *option;
            let spoken = format!("{name}: {label}");
            let choice = chip_of(ui, label, &spoken, on, Role::RadioButton, None);
            if choice.clicked() && !on {
                *value = *option;
                changed = true;
            }
        }
    });
    changed
}

/// A list that opens. True when the choice changed.
pub fn dropdown<T: PartialEq + Clone>(
    ui: &mut Ui,
    name: &str,
    width: f32,
    value: &mut T,
    options: &[(T, String)],
) -> bool {
    let shown = options.iter().find(|(option, _)| option == value);
    let shown = shown.map_or("", |(_, label)| label.as_str()).to_owned();
    let mut changed = false;
    // As high as the buttons beside it.
    let height = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 28.0);
    let list = egui::ComboBox::from_id_salt(name)
        .width(width)
        .truncate()
        .selected_text(&shown)
        .show_ui(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (option, label) in options {
                let on = option == value;
                let width = ui.available_width();
                let item = chip_of(ui, label, label, on, Role::Button, Some(width));
                if item.clicked() {
                    changed |= !on;
                    *value = option.clone();
                    ui.close();
                }
            }
        });
    ui.spacing_mut().interact_size.y = height;
    let list = list.response;
    let spoken = format!("{name}: {shown}");
    list.widget_info(|| WidgetInfo::labeled(Role::ComboBox, ui.is_enabled(), spoken.as_str()));
    show_focus(ui, &list, list.rect);
    changed
}

/// One line of text with a spoken name.
pub fn field(ui: &mut Ui, name: &str, value: &mut String, hint: &str, width: f32) -> Response {
    line(ui, name, value, hint, width, false)
}

/// The same for a key or password.
pub fn hidden_field(ui: &mut Ui, name: &str, value: &mut String, hint: &str, w: f32) -> Response {
    line(ui, name, value, hint, w, true)
}

/// Text to select and copy, not to change.
pub fn fixed_field(ui: &mut Ui, name: &str, value: &str, w: f32) -> Response {
    let mut shown = value;
    let response = line(ui, name, &mut shown, "", w, false);
    describe(&response, |node| node.set_read_only());
    response
}

fn line(
    ui: &mut Ui,
    name: &str,
    value: &mut dyn TextBuffer,
    hint: &str,
    w: f32,
    hide: bool,
) -> Response {
    let p = current(ui.ctx());
    let field = TextEdit::singleline(value)
        .hint_text(RichText::new(hint).color(tint(p.muted)))
        .password(hide)
        .margin(egui::Margin::symmetric(8, 5))
        .desired_width(w);
    let response = ui.add(field);
    let role = match hide {
        true => Role::PasswordInput,
        false => Role::TextInput,
    };
    let typed = if hide { "" } else { value.as_str() }.to_owned();
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(role, ui.is_enabled(), name);
        info.current_text_value = Some(typed.clone());
        info
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

/// Escape in a search field takes the search away. True when it did.
pub fn escape_clears(field: &Response, text: &mut String) -> bool {
    let left = field.lost_focus() && field.ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if !left || text.is_empty() {
        return false;
    }
    text.clear();
    field.request_focus();
    true
}

/// Remembers who had the keyboard before a question came in front.
#[derive(Clone, Copy)]
struct Front {
    before: Option<Id>,
    pass: u64,
}

fn front_of(ctx: &Context) -> Id {
    Id::unique(("question in front", ctx.viewport_id()))
}

/// The keyboard leaves what is behind the question.
fn take_focus(ctx: &Context) {
    let (id, pass) = (front_of(ctx), ctx.cumulative_pass_nr());
    let known = ctx.data(|d| d.get_temp::<Front>(id));
    let focused = ctx.memory(|m| m.focused());
    // One question can follow another.
    let before = match known.filter(|front| front.pass + 1 >= pass) {
        Some(front) => front.before,
        None => {
            if let Some(focused) = focused {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
            focused
        }
    };
    ctx.data_mut(|d| d.insert_temp(id, Front { before, pass }));
}

/// Gives the keyboard back when the question is gone. Every window calls it after drawing.
pub fn return_focus(ctx: &Context) {
    let id = front_of(ctx);
    let Some(front) = ctx.data(|d| d.get_temp::<Front>(id)) else {
        return;
    };
    let since = ctx.cumulative_pass_nr() - front.pass;
    if since == 0 {
        return;
    }
    // Twice, because after Tab on the only button of a question egui gives the keyboard to the
    // first control of the window in the next pass.
    if since > 1 {
        keep_focus_here(ctx);
    }
    if let Some(before) = front.before {
        ctx.memory_mut(|m| m.request_focus(before));
    }
}

/// The window moves the keyboard itself after this question.
pub fn keep_focus_here(ctx: &Context) {
    let id = front_of(ctx);
    ctx.data_mut(|d| d.remove::<Front>(id));
}

/// The keyboard starts here in a new question. Choose what is safe when somebody presses Enter.
pub fn start_here(response: &Response) {
    if response.enabled() && response.ctx.memory(|m| m.focused().is_none()) {
        response.request_focus();
    }
}

/// Shows a question over the window. Returns true in the second place when the user pressed
/// Escape or clicked beside it.
pub fn dialog<T>(
    ctx: &Context,
    name: &str,
    heading: &str,
    content: impl FnOnce(&mut Ui) -> T,
) -> (T, bool) {
    let content = |ui: &mut Ui, (): &mut ()| content(ui);
    let (answer, _, closed) = dialog_with(
        ctx,
        name,
        heading,
        &mut (),
        content,
        None::<fn(&mut Ui, &mut ())>,
    );
    (answer, closed)
}

/// The same with buttons that stay in view, however low the window is: only what is above them
/// scrolls. Both parts work on `state`.
pub fn dialog_with<S, T, B>(
    ctx: &Context,
    name: &str,
    heading: &str,
    state: &mut S,
    content: impl FnOnce(&mut Ui, &mut S) -> T,
    buttons: Option<impl FnOnce(&mut Ui, &mut S) -> B>,
) -> (T, Option<B>, bool) {
    let p = current(ctx);
    take_focus(ctx);
    let space = ctx.content_rect().size() - vec2(40.0, 40.0);
    let frame = egui::Frame::new()
        .fill(tint(p.window))
        .stroke(Stroke::new(1.0, tint(p.border)))
        .corner_radius(8)
        .shadow(super::shadow(p))
        .inner_margin(16);
    let modal = Modal::new(Id::unique(name))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(if p.dark { 140 } else { 80 }));
    let answer = modal.show(ctx, |ui| {
        ui.set_width(space.x.min(500.0) - 32.0);
        // egui makes the node for the dialog and gives it no name.
        let mut around = ui.stack().iter();
        if let Some(front) = around.find(|s| s.kind() == Some(egui::UiKind::Modal)) {
            ui.ctx().accesskit_node_builder(front.unique_id, |node| {
                node.set_label(heading);
                node.set_modal();
            });
        }
        title(ui, heading);
        ui.add_space(4.0);
        // As high as the buttons were in the pass before.
        let foot = Id::unique((name, "buttons", ctx.viewport_id()));
        let low = buttons.is_some().then(|| ctx.data(|d| d.get_temp(foot)));
        let low = low.map_or(0.0, |known| known.unwrap_or(34.0_f32));
        let mut area = ScrollArea::vertical()
            .max_height((space.y - 70.0 - low).max(if low > 0.0 { 36.0 } else { 80.0 }));
        let wanted = Id::unique((name, "offset", ctx.viewport_id()));
        if let Some(offset) = ctx.data_mut(|d| d.remove_temp::<f32>(wanted)) {
            area = area.vertical_scroll_offset(offset);
        }
        let output = area.show(ui, |ui| {
            let inner = content(ui, state);
            // Room for the ring around the last button.
            ui.add_space(3.0);
            inner
        });
        let Some(buttons) = buttons else {
            return (output.inner, None);
        };
        scroll_with_keys(ui, heading, &output, wanted);
        let below = ui.scope(|ui| {
            ui.add_space(6.0);
            buttons(ui, state)
        });
        let height = below.response.rect.height() + ui.spacing().item_spacing.y;
        if (height - low).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(foot, height));
            ctx.request_discard("the buttons of a question have another height");
        }
        (output.inner, Some(below.inner))
    });
    let closed = answer.should_close();
    (answer.inner.0, answer.inner.1, closed)
}

/// Text without a control in it cannot be reached with Tab, so when it does not fit it becomes a
/// stop of its own, where the arrow keys scroll.
/// `wanted` is where the next pass finds the new place.
fn scroll_with_keys<T>(
    ui: &mut Ui,
    heading: &str,
    area: &egui::scroll_area::ScrollAreaOutput<T>,
    wanted: Id,
) {
    let hidden = area.content_size.y - area.inner_rect.height();
    if hidden < 1.0 {
        return;
    }
    let id = area.id.with("keys");
    let response = ui.interact(area.inner_rect, id, Sense::FOCUSABLE);
    let name = format!("{heading}, scroll with the arrow keys");
    response.widget_info(|| WidgetInfo::labeled(Role::ScrollView, true, &name));
    if !response.has_focus() {
        return;
    }
    super::widgets::focus_ring(ui, area.inner_rect, current(ui.ctx()));
    let filter = egui::EventFilter {
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    let pressed = |key| ui.input(|i| i.key_pressed(key));
    let page = area.inner_rect.height();
    let by = match () {
        _ if pressed(egui::Key::ArrowDown) => 40.0,
        _ if pressed(egui::Key::ArrowUp) => -40.0,
        _ if pressed(egui::Key::PageDown) => page,
        _ if pressed(egui::Key::PageUp) => -page,
        _ => return,
    };
    let offset = (area.state.clamped_offset().y + by).clamp(0.0, hidden);
    ui.data_mut(|d| d.insert_temp(wanted, offset));
    ui.ctx().request_repaint();
}

/// A bar for work that takes a while. Without a percentage it only moves.
pub fn progress(ui: &mut Ui, name: &str, percent: u8) {
    let p = current(ui.ctx());
    let width = ui.available_width().min(360.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    let known = (percent > 0).then_some(f64::from(percent));
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ProgressIndicator, true, name);
        info.value = known;
        info
    });
    describe(&response, |node| {
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_live(Live::Polite);
    });
    let line = Stroke::new(1.0, tint(edge(p)));
    ui.painter()
        .rect(rect, 4.0, tint(p.window), line, StrokeKind::Inside);
    let mut part = rect;
    if percent == 0 {
        let time = ui.input(|i| i.time) as f32;
        let at = (time * 0.7).fract();
        part.set_left(rect.left() + rect.width() * (at - 0.15).max(0.0));
        part.set_right(rect.left() + rect.width() * (at + 0.15).min(1.0));
    } else {
        part.set_width(rect.width() * f32::from(percent) / 100.0);
    }
    ui.painter().rect_filled(part, 4.0, tint(p.accent));
    ui.ctx().request_repaint_after_secs(0.05);
}

/// Text that ends in dots when it does not fit. The whole text shows on hover.
pub fn one_line(ui: &mut Ui, text: &str, strong: bool) -> Response {
    let p = current(ui.ctx());
    let rich = match strong {
        true => RichText::new(text).font(semibold(13.5)).color(tint(p.text)),
        false => RichText::new(text).size(12.0).color(tint(p.muted)),
    };
    ui.add(Label::new(rich).truncate())
}

/// Groups what belongs together.
pub fn card<T>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> T) -> T {
    let p = current(ui.ctx());
    egui::Frame::new()
        .fill(tint(p.surface))
        .stroke(Stroke::new(1.0, tint(p.border)))
        .corner_radius(RADIUS)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}
