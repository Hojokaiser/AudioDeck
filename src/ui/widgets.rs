//! Hand-drawn controls that follow the skin.

use super::theme::{Palette, body, bold, icon_font, semi};
use crate::icons;
use eframe::egui::{self, *};

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }

/// Rounded rectangle with a linear gradient along `dir`.
pub fn gradient(p: &Painter, r: Rect, radius: f32, a: Color32, b: Color32, dir: Vec2) {
    if r.width() > 0.0 && r.height() > 0.0 { p.add(gradient_shape(r, radius, a, b, dir)); }
}
fn gradient_shape(r: Rect, radius: f32, a: Color32, b: Color32, dir: Vec2) -> Shape {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let span = (r.width() * dir.x + r.height() * dir.y).max(1.0);
    let color = |q: Pos2| mix(a, b, (q - r.min).dot(dir) / span);
    let mut m = Mesh::default();
    m.colored_vertex(r.center(), color(r.center()));
    // each point twice: inside in full colour, outside transparent, for a smooth edge
    for (c, from) in [(pos2(r.right() - radius, r.bottom() - radius), 0.0), (pos2(r.left() + radius, r.bottom() - radius), 90.0), (pos2(r.left() + radius, r.top() + radius), 180.0), (pos2(r.right() - radius, r.top() + radius), 270.0)] {
        for i in 0..=12 {
            let n = Vec2::angled((from + i as f32 * 7.5_f32).to_radians());
            let q = c + n * radius;
            m.colored_vertex(q - n * 0.5, color(q));
            m.colored_vertex(q + n * 0.5, Color32::TRANSPARENT);
        }
    }
    let n = (m.vertices.len() as u32 - 1) / 2;
    for i in 0..n {
        let (x, y) = (1 + 2 * i, 1 + 2 * ((i + 1) % n));
        m.add_triangle(0, x, y);
        m.add_triangle(x, x + 1, y);
        m.add_triangle(y, x + 1, y + 1);
    }
    Shape::mesh(m)
}
pub const DIAG: Vec2 = vec2(0.7071, 0.7071);

pub fn icon_at(p: &Painter, c: Pos2, name: &str, size: f32, color: Color32) -> bool {
    let Some(g) = icons::glyph(name) else { return false };
    p.text(c, Align2::CENTER_CENTER, g, icon_font(size), color);
    true
}

pub fn label(ui: &mut Ui, t: &str, font: FontId, color: Color32) -> Response { ui.add(Label::new(RichText::new(t).font(font).color(color)).wrap()) }
pub fn caption(ui: &mut Ui, p: &Palette, t: &str) { label(ui, t, body(12.5), p.text2); }
pub fn para(ui: &mut Ui, p: &Palette, t: &str) { label(ui, t, body(13.5), p.text); }
pub fn overline(ui: &mut Ui, p: &Palette, t: &str) { label(ui, &t.to_uppercase(), semi(10.5), p.text3); }
pub fn section(ui: &mut Ui, p: &Palette, title: &str, desc: Option<&str>) {
    ui.add_space(20.0);
    if !title.is_empty() { label(ui, title, semi(14.5), p.text); }
    if let Some(d) = desc { caption(ui, p, d); }
    ui.add_space(2.0);
}

pub fn card<R>(ui: &mut Ui, p: &Palette, f: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.stroke)).corner_radius(p.radius).inner_margin(Margin::symmetric(22, 18)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui)
    }).inner
}

pub fn hero<R>(ui: &mut Ui, p: &Palette, f: impl FnOnce(&mut Ui) -> R) -> R {
    let bg = ui.painter().add(Shape::Noop);
    let r = Frame::new().inner_margin(Margin::symmetric(24, 22)).show(ui, |ui| { ui.set_width(ui.available_width()); f(ui) });
    let rect = r.response.rect;
    // gradient under the content that was just laid out
    ui.painter().set(bg, gradient_shape(rect, p.radius, p.hero, p.hero_end, vec2(1.0, 0.0)));
    ui.painter().rect_stroke(rect, p.radius, Stroke::new(1.0, p.hero_stroke), StrokeKind::Inside);
    r.inner
}
pub fn separator(ui: &mut Ui, p: &Palette) {
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.stroke));
    ui.add_space(6.0);
}

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: f32, p: &Palette) { if r.has_focus() { ui.painter().rect_stroke(rect.expand(3.0), radius + 3.0, Stroke::new(2.0, p.a), StrokeKind::Inside); } }

pub fn switch(ui: &mut Ui, p: &Palette, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(46.0, 24.0), Sense::click());
    if r.clicked() { *on = !*on; r.mark_changed(); }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, name));
    let t = ui.ctx().animate_bool_with_time(r.id, *on, 0.12);
    let q = ui.painter();
    q.rect_filled(rect, 12.0, if r.hovered() { mix(p.track, p.text3, 0.25) } else { p.track });
    if t > 0.0 { gradient(q, rect, 12.0, p.a.gamma_multiply(t), p.b.gamma_multiply(t), vec2(1.0, 0.0)); }
    q.circle_filled(pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t), rect.center().y), 8.0, Color32::WHITE);
    focus_ring(ui, &r, rect, 12.0, p);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// While the pointer drags a control, its own value wins over what the device reports back.
fn held(ui: &Ui, r: &Response, value: f64) -> f64 { if r.dragged() { ui.data(|d| d.get_temp(r.id)).unwrap_or(value) } else { value } }
fn hold(ui: &Ui, r: &Response, value: f64) { ui.data_mut(|d| d.insert_temp(r.id, value)); }

pub struct Range { pub min: f64, pub max: f64, pub step: f64 }
impl Range { pub fn snap(&self, v: f64) -> f64 { let s = if self.step > 0.0 { self.step } else { 0.01 }; (self.min + ((v - self.min) / s).round() * s).clamp(self.min, self.max) } }
pub const PERCENT: Range = Range { min: 0.0, max: 100.0, step: 1.0 };

/// Values set by a screen reader or other assistive tool.
fn assist(ui: &Ui, r: &Response, v: f64, min: f64, max: f64, step: f64) -> f64 {
    use accesskit::{Action, ActionData};
    ui.ctx().accesskit_node_builder(r.id, |b| {
        b.set_min_numeric_value(min);
        b.set_max_numeric_value(max);
        b.set_numeric_value_step(step);
        for a in [Action::SetValue, Action::Increment, Action::Decrement] { b.add_action(a); }
    });
    ui.input(|i| {
        let set = i.accesskit_action_requests(r.id, Action::SetValue).filter_map(|q| if let Some(ActionData::NumericValue(x)) = q.data { Some(x) } else { None }).last().unwrap_or(v);
        (set + step * (i.num_accesskit_action_requests(r.id, Action::Increment) as f64 - i.num_accesskit_action_requests(r.id, Action::Decrement) as f64)).clamp(min, max)
    })
}

pub fn slider(ui: &mut Ui, p: &Palette, width: f32, v: &mut f64, range: &Range, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(width.max(60.0), 24.0), Sense::click_and_drag());
    *v = held(ui, &r, *v);
    let line = Rect::from_min_max(pos2(rect.left() + 9.0, rect.center().y - 1.5), pos2(rect.right() - 9.0, rect.center().y + 1.5));
    let mut new = *v;
    if (r.dragged() || r.clicked() || r.is_pointer_button_down_on()) && let Some(m) = r.interact_pointer_pos() {
        new = range.snap(range.min + ((m.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64 * (range.max - range.min));
    }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, ..Default::default() }));
        ui.input(|i| {
            let s = range.step.max((range.max - range.min) / 100.0);
            new = range.snap(new + s * (i.num_presses(Key::ArrowRight) as f64 - i.num_presses(Key::ArrowLeft) as f64) + s * 10.0 * (i.num_presses(Key::PageUp) as f64 - i.num_presses(Key::PageDown) as f64));
        });
    }
    if ui.is_enabled() { let a = assist(ui, &r, new.clamp(range.min, range.max), range.min, range.max, range.step); if a != new.clamp(range.min, range.max) { new = range.snap(a); } }
    if (new - *v).abs() > 1e-9 { *v = new; r.mark_changed(); }
    hold(ui, &r, *v);
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *v, name));
    let t = (((*v - range.min) / (range.max - range.min)).clamp(0.0, 1.0)) as f32;
    let x = egui::lerp(line.x_range(), t);
    let q = ui.painter();
    q.rect_filled(line, 1.5, p.track);
    // scales around zero (balance, tone) fill from the middle
    let zero = if range.min < 0.0 && range.max > 0.0 { egui::lerp(line.x_range(), (-range.min / (range.max - range.min)) as f32) } else { line.left() };
    q.rect_filled(Rect::from_x_y_ranges(x.min(zero)..=x.max(zero), line.y_range()), 1.5, p.a);
    q.circle_filled(pos2(x, rect.center().y), if r.hovered() || r.dragged() { 9.0 } else { 8.0 }, p.a);
    if r.has_focus() { q.circle_stroke(pos2(x, rect.center().y), 12.0, Stroke::new(2.0, p.a)); }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A vertical slider with a scale, like a channel on a mixing desk.
pub fn fader(ui: &mut Ui, p: &Palette, size: Vec2, v: &mut f64, range: &Range, active: bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    *v = held(ui, &r, *v);
    let cap = vec2(34.0, 20.0);
    let line = Rect::from_center_size(rect.center(), vec2(6.0, rect.height() - cap.y));
    let mut new = *v;
    if (r.dragged() || r.clicked() || r.is_pointer_button_down_on()) && let Some(m) = r.interact_pointer_pos() {
        new = range.snap(range.min + ((line.bottom() - m.y) / line.height()).clamp(0.0, 1.0) as f64 * (range.max - range.min));
    }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { vertical_arrows: true, ..Default::default() }));
        ui.input(|i| {
            let s = range.step.max((range.max - range.min) / 100.0);
            new = range.snap(new + s * (i.num_presses(Key::ArrowUp) as f64 - i.num_presses(Key::ArrowDown) as f64) + s * 10.0 * (i.num_presses(Key::PageUp) as f64 - i.num_presses(Key::PageDown) as f64));
        });
    }
    if ui.is_enabled() { let a = assist(ui, &r, new.clamp(range.min, range.max), range.min, range.max, range.step); if a != new.clamp(range.min, range.max) { new = range.snap(a); } }
    if (new - *v).abs() > 1e-9 { *v = new; r.mark_changed(); }
    hold(ui, &r, *v);
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *v, name));
    let t = (((*v - range.min) / (range.max - range.min)).clamp(0.0, 1.0)) as f32;
    let q = ui.painter();
    for i in 0..=10 {
        let y = egui::lerp(line.bottom()..=line.top(), i as f32 / 10.0);
        let long = if i % 5 == 0 { 9.0 } else { 5.0 };
        for x in [line.left() - 10.0 - long, line.right() + 10.0] { q.hline(x..=x + long, y, Stroke::new(1.0, p.text3.gamma_multiply(if i % 5 == 0 { 0.8 } else { 0.4 }))); }
    }
    let y = egui::lerp(line.bottom()..=line.top(), t);
    q.rect_filled(line, 3.0, p.track);
    let lit = if active { p.a } else { p.text3 };
    q.rect_filled(Rect::from_min_max(pos2(line.left(), y), line.max), 3.0, lit);
    // the cap: a small block with a line across it
    let c = Rect::from_center_size(pos2(rect.center().x, y), cap);
    q.rect_filled(c.translate(vec2(0.0, 2.0)), 5.0, Color32::from_black_alpha(45));
    q.rect_filled(c, 5.0, if r.hovered() || r.dragged() { p.control_hover } else { p.card });
    q.rect_stroke(c, 5.0, Stroke::new(1.0, mix(p.stroke, p.text3, 0.55)), StrokeKind::Inside);
    q.rect_filled(Rect::from_center_size(c.center(), vec2(22.0, 3.0)), 1.5, lit);
    focus_ring(ui, &r, c, 5.0, p);
    r.on_hover_cursor(CursorIcon::ResizeVertical)
}

pub const STRIP: f32 = 104.0;
pub struct Strip<'a> { pub icon: &'a str, pub label: &'a str, pub hint: Option<&'a str>, pub on: bool, pub enabled: bool, pub range: Range, pub unit: &'a str, pub note: Option<&'a str>,
    /// Text under the fader, whether it is lit, and whether it switches something (or only starts it).
    pub button: Option<(&'a str, bool, bool)> }

/// One channel of a mixing desk: icon, name, fader, level and a button. Returns (level changed, button clicked).
pub fn strip(ui: &mut Ui, p: &Palette, s: &Strip, v: &mut f64) -> (bool, bool) {
    let (mut changed, mut clicked) = (false, false);
    ui.allocate_ui_with_layout(vec2(STRIP, 0.0), Layout::top_down(Align::Center), |ui| {
        ui.set_width(STRIP);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (head, r) = ui.allocate_exact_size(vec2(STRIP, 62.0), Sense::hover());
        icon_at(ui.painter(), pos2(head.center().x, head.top() + 12.0), s.icon, 20.0, if s.on { p.a } else { p.text3 });
        let mut job = egui::text::LayoutJob::simple(s.label.into(), semi(12.5), if s.on { p.text } else { p.text2 }, STRIP - 10.0);
        job.halign = Align::Center;
        job.wrap.max_rows = 2;
        ui.painter().galley(pos2(head.center().x, head.top() + 28.0), ui.ctx().fonts_mut(|f| f.layout_job(job)), p.text);
        if let Some(d) = s.hint { r.on_hover_text(d); }
        ui.add_enabled_ui(s.enabled, |ui| changed = fader(ui, p, vec2(64.0, 210.0), v, &s.range, s.on, s.label).changed());
        ui.add(Label::new(RichText::new(format!("{v:.0}{}", s.unit)).font(semi(13.0)).color(p.text)));
        if let Some(n) = s.note { ui.add(Label::new(RichText::new(if n.is_empty() { " " } else { n }).font(body(11.5)).color(p.text3))); }
        let (b, r) = ui.allocate_exact_size(vec2(76.0, 28.0), if s.button.is_some() { Sense::click() } else { Sense::hover() });
        if let Some((text, lit, switch)) = s.button {
            clicked = r.clicked();
            let name = format!("{text}: {}", s.label);
            r.widget_info(|| if switch { WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), lit, s.label) } else { WidgetInfo::labeled(Role::Button, ui.is_enabled(), &name) });
            let q = ui.painter();
            if lit { gradient(q, b, 7.0, p.a, p.b, vec2(1.0, 0.0)); } else { q.rect_filled(b, 7.0, if r.hovered() { p.control_hover } else { p.control }); q.rect_stroke(b, 7.0, Stroke::new(1.0, p.stroke), StrokeKind::Inside); }
            focus_ring(ui, &r, b, 7.0, p);
            q.text(b.center(), Align2::CENTER_CENTER, text, semi(12.0), if lit { p.on_accent } else if switch { p.text2 } else { p.text });
            r.on_hover_cursor(CursorIcon::PointingHand);
        }
    });
    (changed, clicked)
}
/// Strips next to each other with thin lines between them.
pub fn strips(ui: &mut Ui, p: &Palette, count: usize, mut draw: impl FnMut(&mut Ui, usize)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for i in 0..count {
            let x = ui.cursor().min.x;
            let r = ui.push_id(i, |ui| draw(ui, i)).response.rect;
            if i > 0 { ui.painter().vline(x, r.y_range().shrink(4.0), Stroke::new(1.0, p.stroke)); }
        }
    });
}

pub fn knob(ui: &mut Ui, p: &Palette, size: f32, v: &mut f64, active: bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    *v = held(ui, &r, *v);
    let c = rect.center();
    let mut new = *v;
    if r.is_pointer_button_down_on() && let Some(m) = r.interact_pointer_pos() && (m - c).length() > 14.0 {
        // dial from 7 o'clock (0) to 5 o'clock (100)
        let deg = (m - c).angle().to_degrees();
        let a = (deg - 135.0).rem_euclid(360.0);
        new = if a <= 270.0 { (a / 270.0 * 100.0).round() as f64 } else if a < 315.0 { 100.0 } else { 0.0 };
    }
    if r.hovered() { let s = ui.input(|i| i.smooth_scroll_delta().y); if s != 0.0 && ui.input(|i| i.modifiers.shift) { new = (new + s.signum() as f64).clamp(0.0, 100.0); } }
    if r.has_focus() { ui.input(|i| new = (new + i.num_presses(Key::ArrowUp) as f64 - i.num_presses(Key::ArrowDown) as f64).clamp(0.0, 100.0)); ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { vertical_arrows: true, ..Default::default() })); }
    if ui.is_enabled() { let a = assist(ui, &r, new.clamp(0.0, 100.0), 0.0, 100.0, 1.0); if a != new.clamp(0.0, 100.0) { new = a; } }
    if (new - *v).abs() > 1e-9 { *v = new; r.mark_changed(); }
    hold(ui, &r, *v);
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *v, name));
    let q = ui.painter();
    let rad = size / 2.0 - 8.0;
    let arc = |from: f32, to: f32| -> Vec<Pos2> { let n = ((to - from) / 4.0).ceil().max(1.0) as i32; (0..=n).map(|i| c + Vec2::angled((135.0 + from + (to - from) * i as f32 / n as f32).to_radians()) * rad).collect() };
    q.line(arc(0.0, 270.0), Stroke::new(7.0, p.track));
    let sweep = (*v as f32 / 100.0 * 270.0).clamp(0.0, 270.0);
    let col = if active { p.a } else { p.text3 };
    if sweep > 0.5 { let pts = arc(0.0, sweep); for w in pts.windows(2) { let t = (w[0] - c).angle(); let _ = t; q.line_segment([w[0], w[1]], Stroke::new(7.0, col)); } }
    q.circle_filled(c, rad - 14.0, p.control);
    q.circle_stroke(c, rad - 14.0, Stroke::new(1.0, p.stroke));
    q.circle_filled(c + Vec2::angled((135.0 + sweep).to_radians()) * rad, 8.0, if active { p.b } else { p.text3 });
    q.text(c - vec2(0.0, 3.0), Align2::CENTER_CENTER, format!("{:.0}", *v), bold(size * 0.2), p.text);
    q.text(c + vec2(0.0, size * 0.14), Align2::CENTER_CENTER, "%", body(11.5), p.text3);
    if r.has_focus() { q.circle_stroke(c, rad + 8.0, Stroke::new(1.5, p.a)); }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn button(ui: &mut Ui, p: &Palette, text: &str, icon: Option<&str>, accent: bool) -> Response { button_w(ui, p, text, icon, accent, None) }
pub fn button_w(ui: &mut Ui, p: &Palette, text: &str, icon: Option<&str>, accent: bool, width: Option<f32>) -> Response {
    let fg = if accent { p.on_accent } else { p.text };
    let g = ui.painter().layout_no_wrap(text.into(), semi(13.0), fg);
    let iw = if icon.is_some() { 23.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(width.unwrap_or(g.size().x + iw + 28.0), 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let rad = p.radius * 0.66;
    let q = ui.painter();
    let o = if ui.is_enabled() { 1.0 } else { 0.5 };
    if accent { let k = if r.hovered() { 0.88 } else { 1.0 } * o; gradient(q, rect, rad, p.a.gamma_multiply(k), p.b.gamma_multiply(k), vec2(1.0, 0.0)); }
    else { q.rect(rect, rad, if r.hovered() { p.control_hover } else { p.control }, Stroke::new(1.0, p.stroke), StrokeKind::Inside); }
    let x = rect.center().x - (g.size().x + iw) / 2.0;
    if let Some(i) = icon { icon_at(q, pos2(x + 8.0, rect.center().y), i, 17.0, fg); }
    q.galley(pos2(x + iw, rect.center().y - g.size().y / 2.0), g, fg);
    focus_ring(ui, &r, rect, rad, p);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn badge(ui: &mut Ui, p: &Palette, text: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(text.into(), semi(11.5), color);
    let (rect, _) = ui.allocate_exact_size(g.size() + vec2(18.0, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, rect.height() / 2.0, if color == p.text2 { p.control } else { color.gamma_multiply(0.14) });
    ui.painter().galley(rect.min + vec2(9.0, 3.0), g, color);
}

pub struct Seg<'a> { pub label: &'a str, pub icon: Option<&'a str>, pub on: bool }

pub fn segmented_width(ui: &Ui, items: &[Seg]) -> f32 {
    let w = items.iter().map(|s| ui.painter().layout_no_wrap(s.label.into(), semi(13.0), Color32::WHITE).size().x + if s.icon.is_some() { 21.0 } else { 0.0 }).fold(0.0, f32::max);
    (w + 28.0).max(72.0) * items.len() as f32 + 8.0
}

pub fn segmented(ui: &mut Ui, p: &Palette, width: f32, items: &[Seg]) -> Option<usize> {
    let mut hit = None;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let rad = p.radius * 0.75;
    ui.painter().rect(rect, rad, p.control, Stroke::new(1.0, p.stroke), StrokeKind::Inside);
    let inner = rect.shrink(4.0);
    let w = inner.width() / items.len().max(1) as f32;
    for (i, s) in items.iter().enumerate() {
        let c = Rect::from_min_size(pos2(inner.left() + w * i as f32, inner.top()), vec2(w, inner.height()));
        let r = ui.interact(c, ui.scope_id().with(("seg", i, s.label, rect.min.x as i32, rect.min.y as i32)), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), s.on, s.label));
        if r.clicked() { hit = Some(i); }
        let q = ui.painter().with_clip_rect(c.intersect(ui.clip_rect()));
        if s.on { q.rect(c, rad * 0.8, if p.dark { mix(p.control_hover, p.text3, 0.25) } else { p.card }, Stroke::new(1.0, p.stroke), StrokeKind::Inside); }
        else if r.hovered() { q.rect_filled(c, rad * 0.8, p.control_hover); }
        let fg = if s.on { p.text } else { p.text2 };
        let g = q.layout_no_wrap(s.label.into(), if s.on { semi(13.0) } else { body(13.0) }, fg);
        let iw = if s.icon.is_some() { 21.0 } else { 0.0 };
        let x = c.center().x - (g.size().x + iw) / 2.0;
        if let Some(ic) = s.icon { icon_at(&q, pos2(x + 7.0, c.center().y), ic, 15.0, if s.on { p.a } else { fg }); }
        q.galley(pos2(x + iw, c.center().y - g.size().y / 2.0), g, fg);
        focus_ring(ui, &r, c.shrink(2.0), rad * 0.8, p);
        r.on_hover_cursor(CursorIcon::PointingHand);
    }
    hit
}

/// Drop-down list. Returns the new index.
pub fn dropdown(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, width: f32, current: &str, items: &[(String, bool)]) -> Option<usize> {
    let mut hit = None;
    let c = ComboBox::from_id_salt(id).width(width).height(340.0).truncate().selected_text(current).show_ui(ui, |ui| {
        ui.spacing_mut().interact_size.y = 26.0;
        for (i, (t, ok)) in items.iter().enumerate() {
            let r = ui.add_enabled(*ok, Button::selectable(t == current, t.as_str()).wrap_mode(TextWrapMode::Extend));
            if r.clicked() { hit = Some(i); }
        }
    });
    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, current));
    hit
}

pub const ICON_BOX: f32 = 52.0;

/// Icon, title and description on the left; `right_w` points for a control on the right.
pub fn row<R>(ui: &mut Ui, p: &Palette, icon: Option<&str>, title: &str, desc: Option<&str>, right_w: f32, right: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width();
    let icon = icon.filter(|i| icons::glyph(i).is_some());
    let left = if icon.is_some() { ICON_BOX } else { 0.0 };
    // too narrow for both: put the control on its own line
    let stacked = right_w > 0.0 && w - left - right_w < if right_w > 60.0 { 190.0 } else { 90.0 };
    let tw = (w - left - if right_w > 0.0 && !stacked { right_w + 20.0 } else { 0.0 }).max(80.0);
    let g1 = ui.painter().layout(title.into(), semi(14.0), p.text, tw);
    let g2 = desc.filter(|d| !d.is_empty()).map(|d| ui.painter().layout(d.into(), body(12.5), p.text2, tw));
    let th = g1.size().y + g2.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    let h = th.max(if left > 0.0 { 38.0 } else { 24.0 }).max(if right_w > 0.0 && !stacked { 34.0 } else { 0.0 });
    let (rect, r) = ui.allocate_exact_size(vec2(w, h + if stacked { 44.0 } else { 0.0 }), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, title));
    let top = Rect::from_min_size(rect.min, vec2(w, h));
    let q = ui.painter();
    if let Some(i) = icon {
        let b = Rect::from_center_size(pos2(rect.left() + 19.0, top.center().y), Vec2::splat(38.0));
        q.rect_filled(b, p.radius * 0.66, p.control);
        icon_at(q, b.center(), i, 20.0, p.a);
    }
    let y = top.center().y - th / 2.0;
    let dy = g1.size().y + 3.0;
    q.galley(pos2(rect.left() + left, y), g1, p.text);
    if let Some(g) = g2 { q.galley(pos2(rect.left() + left, y + dy), g, p.text2); }
    let area = if stacked { Rect::from_min_size(pos2(rect.left() + left, top.bottom() + 8.0), vec2(w - left, 36.0)) } else { Rect::from_min_max(pos2(rect.right() - right_w, top.top()), top.max) };
    ui.scope_builder(UiBuilder::new().max_rect(area).layout(if stacked { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }), right).inner
}

// ------------------------------------------------------------------ equalizer curve

/// Draggable curve. Returns the band that changed.
pub fn eq_graph(ui: &mut Ui, p: &Palette, height: f32, gains: &mut [f64], labels: &[String], range: f64, active: bool) -> Option<usize> {
    let n = gains.len();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    // keyboard and screen readers: one band at a time, chosen with left and right
    let key = r.id.with("band");
    let mut kb: usize = ui.data(|d| d.get_temp(key)).unwrap_or(0).min(n - 1);
    let plot = Rect::from_min_max(rect.min + vec2(46.0, 14.0), rect.max - vec2(14.0, 32.0));
    let band = |x: f32| (((x - plot.left()) / (plot.width() / n as f32)).floor().max(0.0) as usize).min(n - 1);
    let mut changed = None;
    let mut hot = r.hover_pos().filter(|m| plot.expand(10.0).contains(*m)).map(|m| band(m.x));
    if r.is_pointer_button_down_on() && let Some(m) = r.interact_pointer_pos() {
        // stay on the band where the drag began
        let i = if ui.input(|i| i.pointer.any_pressed()) { let i = band(m.x); ui.data_mut(|d| d.insert_temp(key, i)); i } else { ui.data(|d| d.get_temp(key)).unwrap_or_else(|| band(m.x)).min(n - 1) };
        let v = ((range - ((m.y - plot.top()) / plot.height()) as f64 * 2.0 * range) * 2.0).round() / 2.0;
        let v = v.clamp(-range, range);
        if v != gains[i] { gains[i] = v; changed = Some(i); }
        hot = Some(i);
    }
    if r.double_clicked() && let Some(i) = hot && gains[i] != 0.0 { gains[i] = 0.0; changed = Some(i); }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let count = |k| ui.input(|i| i.num_presses(k)) as i32;
        kb = (kb as i32 + count(Key::ArrowRight) - count(Key::ArrowLeft)).clamp(0, n as i32 - 1) as usize;
        ui.data_mut(|d| d.insert_temp(key, kb));
        let v = (gains[kb] + 0.5 * (count(Key::ArrowUp) - count(Key::ArrowDown)) as f64).clamp(-range, range);
        if v != gains[kb] { gains[kb] = v; changed = Some(kb); }
        hot = hot.or(Some(kb));
    }
    let a = assist(ui, &r, gains[kb], -range, range, 0.5);
    if a != gains[kb] { gains[kb] = (a * 2.0).round() / 2.0; changed = Some(kb); }
    r.widget_info(|| WidgetInfo::slider(true, gains[kb], format!("Equalizer, {} Hz", labels.get(kb).map_or("", |s| s))));
    let q = ui.painter_at(rect);
    let x = |i: usize| plot.left() + plot.width() * (i as f32 + 0.5) / n as f32;
    let y = |v: f64| plot.top() + plot.height() * ((range - v.clamp(-range, range)) / (2.0 * range)) as f32;
    q.rect_filled(plot, p.radius, p.plot);
    for k in -2..=2 {
        let db = k as f64 * range / 2.0;
        q.hline(plot.left() + 8.0..=plot.right() - 8.0, y(db), Stroke::new(1.0, if k == 0 { p.track } else { p.grid }));
        q.text(pos2(plot.left() - 10.0, y(db)), Align2::RIGHT_CENTER, if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") }, body(11.0), p.text3);
    }
    for i in 0..n {
        q.vline(x(i), plot.top() + 8.0..=plot.bottom() - 8.0, Stroke::new(1.0, p.grid));
        q.text(pos2(x(i), plot.bottom() + 16.0), Align2::CENTER_CENTER, labels.get(i).map_or("", |s| s), body(11.5), if hot == Some(i) { p.text } else { p.text3 });
    }
    // Catmull-Rom curve through the points, flat to the edges
    let pts: Vec<Pos2> = (0..n).map(|i| pos2(x(i), y(gains[i]))).collect();
    let mut curve = vec![pos2(plot.left(), pts[0].y)];
    for i in 0..n - 1 {
        let (a, b, c, d) = (pts[i.saturating_sub(1)], pts[i], pts[i + 1], pts[(i + 2).min(n - 1)]);
        for s in 0..16 {
            let t = s as f32 / 16.0;
            let h = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            curve.push(pos2(h(a.x, b.x, c.x, d.x), h(a.y, b.y, c.y, d.y).clamp(plot.top(), plot.bottom())));
        }
    }
    curve.push(pts[n - 1]);
    curve.push(pos2(plot.right(), pts[n - 1].y));
    let o = if active { 1.0 } else { 0.35 };
    let mut m = Mesh::default();
    for (i, c) in curve.iter().enumerate() {
        let t = 1.0 - (c.y - plot.top()) / plot.height();
        m.colored_vertex(*c, p.a.gamma_multiply((0.10 + 0.28 * t) * o));
        m.colored_vertex(pos2(c.x, plot.bottom()), p.a.gamma_multiply(0.0));
        if i > 0 { let k = i as u32 * 2; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1); }
    }
    q.add(Shape::mesh(m));
    q.line(curve.clone(), Stroke::new(8.0, p.a.gamma_multiply(0.18 * o)));
    q.line(curve, Stroke::new(3.0, p.a.gamma_multiply(o)));
    for (i, c) in pts.iter().enumerate() {
        if hot != Some(i) { q.circle(*c, 6.0, p.card, Stroke::new(2.5, p.a.gamma_multiply(o))); continue; }
        q.circle_filled(*c, 9.0, p.a);
        let g = q.layout_no_wrap(if gains[i] == 0.0 { "0 dB".into() } else { format!("{:+} dB", gains[i]) }, semi(12.0), p.card);
        let mut b = Rect::from_center_size(*c - vec2(0.0, 27.0), g.size() + vec2(16.0, 7.0));
        if b.top() < plot.top() { b = b.translate(vec2(0.0, 54.0)); }
        q.rect_filled(b, 6.0, p.text);
        q.galley(b.min + vec2(8.0, 3.5), g, p.card);
    }
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_at_pointer("Drag up or down. Double-click to reset a band.");
    changed
}

// ------------------------------------------------------------------ speakers

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spk { FL, FR, C, Sub, RL, RR, SL, SR }
pub const SPOTS: [(Spk, f32, f32, &str, &str, &str); 8] = [
    (Spk::FL, -0.34, -0.30, "Front L", "Front left", "FL"), (Spk::FR, 0.34, -0.30, "Front R", "Front right", "FR"), (Spk::C, 0.0, -0.38, "Centre", "Centre", "C"),
    (Spk::Sub, 0.40, 0.02, "Sub", "Subwoofer", "Sub"), (Spk::RL, -0.36, 0.30, "Rear L", "Rear left", "RL"), (Spk::RR, 0.36, 0.30, "Rear R", "Rear right", "RR"),
    (Spk::SL, -0.46, 0.0, "Side L", "Side left", "SL"), (Spk::SR, 0.46, 0.0, "Side R", "Side right", "SR"),
];
impl Spk { pub fn bit(self) -> u32 { match self { Spk::FL | Spk::FR => 0, Spk::Sub => 1, Spk::C => 2, Spk::RL | Spk::RR => 4, _ => 8 } } }
/// Layout number = 1 + sub + 2×centre + 4×rear + 8×side.
pub fn present(layout: u32, s: Spk) -> bool { s.bit() == 0 || (layout.clamp(1, 16) - 1) & s.bit() != 0 }
pub fn layout_name(l: u32) -> String { let h = |s| present(l, s) as u32; format!("{}.{}", 2 + h(Spk::C) + 2 * h(Spk::RL) + 2 * h(Spk::SL), h(Spk::Sub)) }
pub fn layout_text(l: u32) -> &'static str {
    match l { 1 => "Stereo", 2 => "Stereo with subwoofer", 3 => "Front three", 4 => "Front three with subwoofer", 5 => "Quadraphonic", 6 => "Quad with subwoofer", 7 => "Surround", 16 => "Full surround with subwoofer", _ => "Surround with subwoofer" }
}

/// Top-down room. `offer`: which extra speakers can be added (bits as in `Spk::bit`).
/// Returns the speaker that was clicked to add or remove it.
pub fn speaker_map(ui: &mut Ui, p: &Palette, width: f32, layout: u32, offer: u32, selected: &mut Option<Spk>) -> Option<Spk> {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 360.0), Sense::click());
    let c = rect.center() - vec2(0.0, 4.0);
    let sc = (rect.width() * 0.9).min(rect.height() * 0.92);
    let pos = |x: f32, y: f32| c + vec2(x, y) * sc;
    // the side speakers take the subwoofer's place on the right, so it moves behind the listener
    let spots: Vec<_> = SPOTS.iter().filter(|s| present(layout, s.0) || offer & s.0.bit() != 0).map(|s| if s.0 == Spk::Sub && offer & 8 != 0 { (s.0, 0.0, 0.34, s.3, s.4, s.5) } else { *s }).collect();
    let hit = |m: Pos2| spots.iter().find(|s| { let d = m - pos(s.1, s.2); d.x.abs() < 34.0 && d.y.abs() < 40.0 }).map(|s| s.0);
    let hover = r.hover_pos().and_then(hit);
    let mut out = None;
    if let Some(s) = r.interact_pointer_pos().and_then(hit) {
        let on = present(layout, s);
        if r.secondary_clicked() || (r.clicked() && (s.bit() == 0 || offer == 0)) { if on { *selected = if *selected == Some(s) { None } else { Some(s) }; } }
        else if r.clicked() {
            out = Some(s);
            *selected = if on { None } else { Some(s) };
        }
    }
    let q = ui.painter_at(rect);
    let mut m = Mesh::default();
    m.colored_vertex(c, p.a.gamma_multiply(0.35));
    for i in 0..48 { m.colored_vertex(c + vec2((i as f32 / 48.0 * std::f32::consts::TAU).cos() * sc * 0.42, (i as f32 / 48.0 * std::f32::consts::TAU).sin() * sc * 0.36), p.a.gamma_multiply(0.0)); m.add_triangle(0, 1 + i, 1 + (i + 1) % 48); }
    q.add(Shape::mesh(m));
    for i in 1..=3 { q.add(epaint::EllipseShape::stroke(c, vec2(sc * 0.16, sc * 0.135) * i as f32, Stroke::new(if i == 3 { 2.0 } else { 1.2 }, p.a.gamma_multiply(0.42 - i as f32 * 0.1)))); }
    for s in spots.iter().filter(|s| present(layout, s.0) && s.0 != Spk::Sub) { q.extend(Shape::dashed_line(&[pos(s.1, s.2), c], Stroke::new(1.5, p.a.gamma_multiply(0.25)), 4.5, 6.0)); }
    let head = Color32::from_rgb(0x3A, 0x3D, 0x46);
    q.add(epaint::EllipseShape::filled(c + vec2(0.0, 16.0), vec2(30.0, 14.0), head));
    q.add(epaint::EllipseShape::filled(c, vec2(15.0, 17.0), Color32::from_rgb(0x52, 0x56, 0x61)));
    q.add(epaint::EllipseShape::filled(c - vec2(0.0, 13.0), vec2(5.0, 4.0), head));
    for s in &spots {
        let (at, on, hv) = (pos(s.1, s.2), present(layout, s.0), hover == Some(s.0));
        let b = Rect::from_center_size(at, if s.0 == Spk::Sub { vec2(50.0, 46.0) } else { vec2(40.0, 56.0) });
        if on {
            if *selected == Some(s.0) { q.rect_stroke(b.expand(5.0), 13.0, Stroke::new(2.5, p.a), StrokeKind::Middle); }
            gradient(&q, b, 8.0, Color32::from_rgb(0x3C, 0x3F, 0x48), Color32::from_rgb(0x1C, 0x1D, 0x22), vec2(0.0, 1.0));
            q.rect_stroke(b, 8.0, Stroke::new(1.2, if hv { p.a } else { Color32::from_rgb(0x55, 0x58, 0x62) }), StrokeKind::Middle);
            let black = Color32::from_rgb(0x10, 0x10, 0x13);
            if s.0 == Spk::Sub { q.circle(at, 15.0, black, Stroke::new(2.0, p.a)); q.circle_filled(at, 5.0, p.a); }
            else { q.circle_filled(at - vec2(0.0, 13.5), 4.0, p.a); q.circle(at + vec2(0.0, 6.7), 12.0, black, Stroke::new(2.0, p.a)); q.circle_filled(at + vec2(0.0, 6.7), 4.0, p.a); }
        } else {
            let col = if hv { p.a } else { p.text3 };
            let pts = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
            q.extend(Shape::dashed_line(&pts, Stroke::new(1.5, col), 5.0, 4.0));
            q.hline(at.x - 7.0..=at.x + 7.0, at.y, Stroke::new(2.0, col));
            q.vline(at.x, at.y - 7.0..=at.y + 7.0, Stroke::new(2.0, col));
        }
        q.text(pos2(at.x, b.bottom() + 13.0), Align2::CENTER_CENTER, s.3, if on { semi(12.0) } else { body(12.0) }, if on { p.text } else { p.text3 });
    }
    if hover.is_some() { r.on_hover_cursor(CursorIcon::PointingHand); }
    out
}

/// One socket: its colour, name and whether something is plugged in.
pub fn socket(ui: &mut Ui, p: &Palette, j: &crate::jacks::Jack) {
    let (rect, r) = ui.allocate_exact_size(vec2(150.0, 124.0), Sense::hover());
    let on = j.plugged == Some(true);
    let state = match j.plugged { Some(true) => "Plugged in", Some(false) => "Empty", None => "No sensor" };
    let q = ui.painter_at(rect);
    q.rect(rect.shrink(1.0), 10.0, if on { p.a.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::new(if on { 1.8 } else { 1.0 }, if on { p.a } else { p.text3.gamma_multiply(0.5) }), StrokeKind::Inside);
    let c = pos2(rect.center().x, rect.top() + 34.0);
    let col = j.color.map_or(Color32::from_rgb(0x8A, 0x8F, 0x9A), |c| Color32::from_rgb(c[0], c[1], c[2]));
    let hole = Color32::from_rgb(0x10, 0x10, 0x13);
    if j.digital {
        let b = Rect::from_center_size(c, vec2(38.0, 26.0));
        q.rect(b, 5.0, hole, Stroke::new(3.0, col), StrokeKind::Middle);
        q.rect_filled(b.shrink(8.0), 2.0, if on { p.a } else { Color32::from_rgb(0x40, 0x43, 0x4C) });
    } else {
        q.circle(c, 17.0, hole, Stroke::new(6.0, col));
        q.circle_stroke(c, 20.5, Stroke::new(1.0, p.text3)); // keeps a black or white ring visible on any skin
        if on { q.circle(c, 9.0, Color32::from_rgb(0xD8, 0xDB, 0xE2), Stroke::new(2.0, p.a)); }
    }
    let line = |y: f32, t: &str, f: FontId, col: Color32| {
        let g = q.layout(t.into(), f, col, rect.width() - 12.0);
        let h = g.size().y;
        q.galley(pos2(rect.center().x - g.size().x / 2.0, y), g, col);
        h
    };
    let h = line(rect.top() + 62.0, &j.name, semi(12.5), p.text);
    line(rect.top() + 64.0 + h, state, body(12.0), if on { p.good } else { p.text3 });
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{}, {}: {state}", j.name, j.place)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts() {
        let names: Vec<_> = (1..=8).map(layout_name).collect();
        assert_eq!(names, ["2.0", "2.1", "3.0", "3.1", "4.0", "4.1", "5.0", "5.1"]);
        assert_eq!(layout_name(16), "7.1");
    }
    #[test]
    fn snapping() {
        assert_eq!(Range { min: 10.0, max: 500.0, step: 10.0 }.snap(87.0), 90.0);
        assert_eq!(PERCENT.snap(140.0), 100.0);
    }
}
