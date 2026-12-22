//! Hand-drawn controls that follow the skin.

use super::theme::{Look, Palette, body, icon_font, semi};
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
    if p.tick {
        // a tick box, in the same place a switch would be
        let b = Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(22.0, 22.0));
        let rad = (p.radius * 0.4).min(6.0);
        q.rect(b, rad, if *on { p.a } else if r.hovered() { p.control_hover } else { p.control }, Stroke::new(1.5, if *on { p.a } else { p.text3 }), StrokeKind::Inside);
        if t > 0.0 {
            let c = p.on_accent.gamma_multiply(t);
            q.line(vec![b.lerp_inside(vec2(0.24, 0.52)), b.lerp_inside(vec2(0.43, 0.70)), b.lerp_inside(vec2(0.77, 0.32))], Stroke::new(2.4, c));
        }
        focus_ring(ui, &r, b, rad, p);
        return r.on_hover_cursor(CursorIcon::PointingHand);
    }
    q.rect_filled(rect, 12.0, if r.hovered() { mix(p.track, p.text3, 0.25) } else { p.track });
    if t > 0.0 { gradient(q, rect, 12.0, p.a.gamma_multiply(t), p.b.gamma_multiply(t), vec2(1.0, 0.0)); }
    q.circle_filled(pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t), rect.center().y), 8.0, Color32::WHITE);
    focus_ring(ui, &r, rect, 12.0, p);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// While the pointer drags a control, its own value wins over what the device reports back.
fn held(ui: &Ui, r: &Response, value: f64) -> f64 { if r.dragged() { ui.data(|d| d.get_temp(r.id)).unwrap_or(value) } else { value } }
fn hold(ui: &Ui, r: &Response, value: f64) { ui.data_mut(|d| d.insert_temp(r.id, value)); }

#[derive(Clone, Copy)]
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

pub fn slider(ui: &mut Ui, p: &Palette, width: f32, v: &mut f64, range: &Range, active: bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(width.max(60.0), 24.0 * p.scale.max(1.0)), Sense::click_and_drag());
    let k = p.scale;
    *v = held(ui, &r, *v);
    let line = Rect::from_min_max(pos2(rect.left() + 9.0 * k, rect.center().y - 1.5 * k), pos2(rect.right() - 9.0 * k, rect.center().y + 1.5 * k));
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
    let lit = if active { p.a } else { p.text3 };
    let q = ui.painter();
    q.rect_filled(line, 1.5 * k, p.track);
    // scales around zero (balance, tone) fill from the middle
    let zero = if range.min < 0.0 && range.max > 0.0 { egui::lerp(line.x_range(), (-range.min / (range.max - range.min)) as f32) } else { line.left() };
    q.rect_filled(Rect::from_x_y_ranges(x.min(zero)..=x.max(zero), line.y_range()), 1.5 * k, lit);
    q.circle_filled(pos2(x, rect.center().y), k * if r.hovered() || r.dragged() { 9.0 } else { 8.0 }, lit);
    if r.has_focus() { q.circle_stroke(pos2(x, rect.center().y), 12.0 * k, Stroke::new(2.0, p.a)); }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Green over yellow to red, as on a mixing desk: 1 is 0 dB.
fn heat(p: &Palette, t: f32) -> Color32 {
    let c = if p.dark { [(0.0, 0x2BD67B), (0.40, 0x8FE36A), (0.62, 0xE9E04F), (0.78, 0xFFC04A), (0.90, 0xFF9340), (0.99, 0xFF4B4B)] } else { [(0.0, 0x12A960), (0.40, 0x6DBB2E), (0.62, 0xC9BB10), (0.78, 0xEFA50A), (0.90, 0xEE7B12), (0.99, 0xE03038)] };
    let rgb = |x: u32| Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8);
    c.windows(2).find(|w| t < w[1].0).map_or(rgb(c[5].1), |w| mix(rgb(w[0].1), rgb(w[1].1), (t - w[0].0) / (w[1].0 - w[0].0)))
}
fn recess(p: &Palette) -> Color32 { if p.dark { mix(p.card, Color32::BLACK, 0.6) } else { mix(p.track, Color32::WHITE, 0.35) } }
/// Shades of the handles: dark edge, middle, light edge.
fn metal(p: &Palette, hot: bool) -> [Color32; 3] {
    let up = if hot { 0.07 } else { 0.0 };
    if p.dark { [0x24262B, 0x3B3E45, 0x646871].map(|x| mix(Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8), Color32::WHITE, up)) } else { [0xB9BFC9, 0xE4E7EC, 0xFFFFFF].map(|x| mix(Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8), Color32::BLACK, up * 0.5)) }
}
/// A slow glow, 0.4 to 1, for a mark that shines.
fn pulse(ui: &Ui) -> f32 { ui.ctx().request_repaint_after(std::time::Duration::from_millis(50)); 0.7 + 0.3 * (ui.input(|i| i.time) as f32 * 4.0).sin() }
/// The bright mark on a handle.
fn glow(p: &Palette, active: bool) -> Color32 { if !active { p.text3 } else if p.dark { mix(p.a, Color32::WHITE, 0.45) } else { p.a } }

/// What a level shows besides its own value.
#[derive(Clone, Copy, Default)]
pub struct Sound { /// The scale is in decibels: 100 % is 0 dB, and halving the percentage takes off 18 dB, as the sound server does it.
    pub decibels: bool,
    /// Now, and the loudest of the last moments. 1 is the end of the scale.
    pub now: Option<(f32, f32)>,
    /// The mark on the handle shines.
    pub shine: bool }
/// The decibels at a place on a scale of which 1 is 0 dB.
fn decibels(x: f32) -> f32 { 60.0 * x.max(1e-6).log10() }
fn decibel_text(x: f32) -> String { let d = decibels(x); if d <= -59.5 { "−∞ dB".into() } else { let d = if d.abs() < 0.05 { 0.0 } else { d }; format!("{}{:.*} dB", if d < 0.0 { "−" } else if d > 0.0 { "+" } else { "" }, if d != 0.0 && d.abs() < 9.95 { 1 } else { 0 }, d.abs()) } }

/// Numbers on a scale (the most important first) and the small lines between them, each with its place from 0 to 1.
fn marks(range: &Range, db: bool) -> (Vec<(f32, String, bool)>, Vec<f32>) {
    let mut v: Vec<(f32, String, bool)> = if db {
        let top = range.max as f32 / 100.0;
        [0, -100, 10, 6, 3, -3, -6, -10, -18, -24, -36, -48].into_iter().map(|d| (if d == -100 { 0.0 } else { 10f32.powf(d as f32 / 60.0) / top }, if d == -100 { "-∞".into() } else if d > 0 { format!("+{d}") } else { d.to_string() }, d == 0)).filter(|m| m.0 < 1.005).collect()
    } else {
        let span = range.max - range.min;
        let ten = 10f64.powf((span / 5.0).log10().floor());
        let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|x| x * ten).find(|s| span / s <= 5.5).unwrap_or(span);
        let mut at = vec![range.min, range.max];
        let mut x = (range.min / step).ceil() * step;
        while x < range.max - step * 0.01 { if x > range.min + step * 0.01 { at.push(x); } x += step; }
        at.into_iter().map(|x| { let x = if x.abs() < step * 1e-6 { 0.0 } else { x }; (((x - range.min) / span) as f32, if step >= 1.0 && x.fract().abs() < 1e-6 { format!("{x:.0}") } else { format!("{x:.1}") }, x == 0.0 && range.min < 0.0) }).collect()
    };
    v.dedup_by(|a, b| a.1 == b.1);
    let mut at: Vec<f32> = v.iter().map(|m| m.0).collect();
    at.sort_by(f32::total_cmp);
    (v, at.windows(2).flat_map(|w| (1..4).map(|i| w[0] + (w[1] - w[0]) * i as f32 / 4.0)).collect())
}

/// The lights in the track of a level: colour, and whether lit. Sound lights them from the start, and the loudest moment stays lit a little longer.
/// What has no sound of its own lights up to where it is set.
fn lights(p: &Palette, range: &Range, t: f32, n: usize, active: bool, s: &Sound) -> Vec<(Color32, bool)> {
    let zero = if range.min < 0.0 && range.max > 0.0 { (-range.min / (range.max - range.min)) as f32 } else { 0.0 };
    let count = |x: f32| (x * n as f32).round() as usize;
    (0..n).map(|i| {
        let x = (i as f32 + 0.5) / n as f32;
        let c = if !active { p.text3 } else if s.now.is_some() { heat(p, x * range.max as f32 / 100.0) } else { mix(p.a, p.b, x) };
        let on = match s.now { Some((now, peak)) => active && (i < count(now) || peak > 0.0 && count(peak) == i + 1), None => x >= zero.min(t) && x <= zero.max(t) };
        (if on { if active { c } else { c.gamma_multiply(0.7) } } else { mix(recess(p), c, if s.now.is_some() { 0.22 } else { 0.14 }) }, on)
    }).collect()
}

/// New value from keys, mouse and screen readers, the same for every kind of level. `to` is the place the mouse points at.
fn moved(ui: &Ui, r: &mut Response, v: &mut f64, range: &Range, name: &str, to: Option<f32>) {
    let mut new = to.map_or(*v, |t| range.snap(range.min + t.clamp(0.0, 1.0) as f64 * (range.max - range.min)));
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { vertical_arrows: true, horizontal_arrows: true, ..Default::default() }));
        ui.input(|i| {
            let (s, n) = (range.step.max((range.max - range.min) / 100.0), |k| i.num_presses(k) as f64);
            new = range.snap(new + s * (n(Key::ArrowUp) + n(Key::ArrowRight) - n(Key::ArrowDown) - n(Key::ArrowLeft)) + s * 10.0 * (n(Key::PageUp) - n(Key::PageDown)));
        });
    }
    if ui.is_enabled() { let a = assist(ui, r, new.clamp(range.min, range.max), range.min, range.max, range.step); if a != new.clamp(range.min, range.max) { new = range.snap(a); } }
    if (new - *v).abs() > 1e-9 { *v = new; r.mark_changed(); }
    hold(ui, r, *v);
    r.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *v, name));
}

/// Space a level takes across its track, for size 1.
const ROW: f32 = 60.0;
/// The middle of a lying track, from the top of its row.
const MIDDLE: f32 = 20.0;
/// The fader of a mixing desk, with its scale and the sound as lights in the track. Lying, it is the same turned by 90°.
#[allow(clippy::too_many_arguments)]
fn track(ui: &mut Ui, p: &Palette, size: Vec2, up: bool, v: &mut f64, range: &Range, active: bool, name: &str, s: &Sound) -> Response {
    let k = p.scale;
    let (rect, mut r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    *v = held(ui, &r, *v);
    let inset = 25.0 * k;
    let long = if up { rect.height() } else { rect.width() } - 2.0 * inset;
    let mid = if up { rect.center().x } else { rect.top() + MIDDLE * k };
    // from a place on the track (0 to 1) and beside it to the screen
    let at = |t: f32, side: f32| if up { pos2(mid + side, rect.bottom() - inset - t * long) } else { pos2(rect.left() + inset + t * long, mid + side) };
    let bar = |t: f32, along: f32, across: f32| Rect::from_center_size(at(t, 0.0), if up { vec2(across, along) } else { vec2(along, across) });
    let to = (r.dragged() || r.clicked() || r.is_pointer_button_down_on()).then(|| r.interact_pointer_pos()).flatten().map(|m| if up { (rect.bottom() - inset - m.y) / long } else { (m.x - rect.left() - inset) / long });
    moved(ui, &mut r, v, range, name, to);
    let t = (((*v - range.min) / (range.max - range.min)).clamp(0.0, 1.0)) as f32;
    let q = ui.painter();

    // scale: on both sides of a standing fader, below a lying one
    let (numbers, small) = marks(range, s.decibels);
    let font = body((9.5 * k).clamp(8.5, 15.0));
    let sides: &[f32] = if up { &[-1.0, 1.0] } else { &[1.0] };
    let line = |t: f32, len: f32, c: Color32| for x in sides { q.line_segment([at(t, x * 21.0 * k), at(t, x * (21.0 + len) * k)], Stroke::new(1.0, c)); };
    for t in small { line(t, 5.0, p.text3.gamma_multiply(0.45)); }
    let mut taken: Vec<(f32, f32)> = vec![];
    for (t, text, zero) in numbers {
        let col = if zero && active && s.decibels { heat(p, 0.8) } else { p.text2 };
        let g = q.layout_no_wrap(text, font.clone(), col);
        line(t, 8.0, if zero { col } else { p.text3 });
        let half = if up { g.size().y * 0.42 } else { g.size().x / 2.0 + 2.5 };
        let place = t * long;
        if taken.iter().any(|(x, h)| (x - place).abs() < h + half) { continue; }
        taken.push((place, half));
        for x in sides {
            let c = at(t, x * if up { 32.0 } else { 36.0 } * k);
            q.galley(if up { pos2(if *x < 0.0 { c.x - g.size().x } else { c.x }, c.y - g.size().y / 2.0) } else { c - g.size() / 2.0 }, g.clone(), col);
        }
    }

    // the groove, its edge shining in the colour of the lights next to it
    let groove = Rect::from_two_pos(at(0.0, 0.0), at(1.0, 0.0)).expand2(if up { vec2(14.0, 15.0) } else { vec2(15.0, 14.0) } * k);
    let round = 14.0 * k;
    let n = (long / (6.2 * k)).round().clamp(10.0, 160.0) as usize;
    let lamps = lights(p, range, t, n, active, s);
    let edge = mix(p.stroke, p.text3, 0.45);
    let slices = 24;
    let part = |i: usize| { // a piece of the groove with the space around it; the first and last take the round ends
        let (a, b) = (if i == 0 { -1.0 } else { i as f32 / slices as f32 }, if i == slices - 1 { 2.0 } else { (i + 1) as f32 / slices as f32 });
        q.with_clip_rect(Rect::from_two_pos(at(a, -40.0 * k), at(b, 40.0 * k)).intersect(q.clip_rect()))
    };
    let shine: Vec<Option<Color32>> = (0..slices).map(|i| { let l = &lamps[(i * n / slices)..((i + 1) * n / slices).max(i * n / slices + 1)]; let on = l.iter().filter(|x| x.1).count(); (active && on > 0).then(|| l.iter().find(|x| x.1).unwrap().0.gamma_multiply(on as f32 / l.len() as f32)) }).collect();
    let shine: Vec<Option<Color32>> = (0..slices).map(|i| shine[i].or_else(|| { let near = |d: usize, a: f32| i.checked_sub(d).and_then(|j| shine[j]).or_else(|| shine.get(i + d).copied().flatten()).map(|c| c.gamma_multiply(a)); near(1, 0.45).or_else(|| near(2, 0.15)) })).collect();
    for (i, c) in shine.iter().enumerate() { if let Some(c) = c { part(i).add(epaint::RectShape::filled(groove.expand(3.0 * k), round + 3.0 * k, c.gamma_multiply(if p.dark { 0.42 } else { 0.3 })).with_blur_width(13.0 * k)); } }
    q.rect_filled(groove, round, recess(p));
    q.rect_stroke(groove, round, Stroke::new(1.5, edge), StrokeKind::Inside);
    for (i, c) in shine.iter().enumerate() { if let Some(c) = c { part(i).rect_stroke(groove, round, Stroke::new(1.5, c.gamma_multiply(0.65)), StrokeKind::Inside); } }
    for (i, (c, on)) in lamps.into_iter().enumerate() {
        let b = bar((i as f32 + 0.5) / n as f32, (long / n as f32) * 0.6, 15.0 * k);
        if on && active { q.rect_filled(b.expand(1.6 * k), 3.5 * k, c.gamma_multiply(0.28)); }
        q.rect_filled(b, 2.0 * k, c);
    }

    // the handle: two halves that slope towards the bright line in the middle
    let hot = r.hovered() || r.dragged();
    let [dark, middle, bright] = metal(p, hot);
    let c = bar(t, 46.0 * k, 37.0 * k);
    q.add(epaint::RectShape::filled(c.translate(vec2(0.0, 3.0 * k)), 9.0 * k, Color32::from_black_alpha(if p.dark { 170 } else { 70 })).with_blur_width(8.0 * k));
    let dir = if up { vec2(0.0, 1.0) } else { vec2(1.0, 0.0) };
    gradient(q, c, 9.0 * k, middle, dark, dir);
    let inner = c.shrink(2.5 * k);
    let (first, second) = if up { inner.split_top_bottom_at_fraction(0.5) } else { inner.split_left_right_at_fraction(0.5) };
    gradient(q, first, 7.0 * k, middle, bright, dir);
    gradient(q, second, 7.0 * k, bright, dark, dir);
    q.rect_stroke(c, 9.0 * k, Stroke::new(1.0, if p.dark { mix(bright, Color32::BLACK, 0.25) } else { mix(dark, Color32::BLACK, 0.15) }), StrokeKind::Inside);
    let groove_on = |d: f32, wide: f32, s: Stroke| { let m = c.center(); let (x, y) = (wide / 2.0 * k, d * k); if up { q.line_segment([m + vec2(-x, y), m + vec2(x, y)], s); } else { q.line_segment([m + vec2(y, -x), m + vec2(y, x)], s); } };
    for d in [-14.0, -8.5, 8.5, 14.0] { groove_on(d, 24.0, Stroke::new(1.3 * k, mix(dark, Color32::BLACK, if p.dark { 0.45 } else { 0.12 }))); }
    groove_on(0.0, 37.0, Stroke::new(1.5 * k, mix(dark, Color32::BLACK, if p.dark { 0.6 } else { 0.2 })));
    let mark = glow(p, active);
    if active { groove_on(0.0, 27.0, Stroke::new(6.5 * k, mark.gamma_multiply(0.25))); }
    if s.shine { let a = pulse(ui); groove_on(0.0, 33.0, Stroke::new(13.0 * k, mark.gamma_multiply(0.30 * a))); groove_on(0.0, 29.0, Stroke::new(7.0 * k, mark.gamma_multiply(0.5 * a))); }
    groove_on(0.0, 25.0, Stroke::new(3.0 * k, if s.shine { mix(mark, Color32::WHITE, 0.45) } else { mark }));
    focus_ring(ui, &r, c, 9.0 * k, p);
    r.on_hover_cursor(if up { CursorIcon::ResizeVertical } else { CursorIcon::ResizeHorizontal })
}

/// "72%", "+3.5 dB"
pub fn shown(v: f64, r: &Range, unit: &str) -> String {
    let v = if v.abs() < 0.005 { 0.0 } else { v };
    let n = if r.step < 1.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    let n = if r.min < 0.0 && r.max > 0.0 && v > 0.0 { format!("+{n}") } else { n };
    match unit { "" => n, "%" | "°" => n + unit, _ => format!("{n} {unit}") }
}

pub struct Strip<'a> { pub icon: &'a str, pub label: &'a str, pub hint: Option<&'a str>, pub on: bool, pub enabled: bool, pub range: Range, pub unit: &'a str, pub note: Option<&'a str>,
    /// How loud it is right now, on the scale of the volume (1 is 0 dB); None where no sound can be measured.
    pub level: Option<f32>,
    /// The scale is in decibels, for volumes.
    pub decibels: bool,
    /// The mark on the handle shines: this one is picked, or plays a test sound.
    pub shine: bool,
    /// Text of the button, whether it is lit, and whether it switches something (or only starts it).
    pub button: Option<(&'a str, bool, bool)> }

/// Width of one level next to others. Sliders lie below each other, so they take the whole width.
pub fn strip_width(p: &Palette) -> Option<f32> { match p.look { Look::Fader => Some((116.0 * p.scale).max(90.0)), Look::Knob => Some((154.0 * p.scale).max(90.0)), Look::Slider => None } }

impl Strip<'_> {
    /// Live sound with the loudest moment, which stays for a while.
    fn sound(&self, ui: &Ui) -> Sound {
        let Some(level) = self.level else { return Sound { decibels: self.decibels, now: None, shine: self.shine } };
        // below −59 dB is silence
        let level = if self.on && level > 0.104 { (level * 100.0 / self.range.max as f32).clamp(0.0, 1.0) } else { 0.0 };
        let (id, time) = (ui.scope_id().with((self.label, "peak")), ui.input(|i| i.time));
        let (mut peak, mut since) = ui.data(|d| d.get_temp::<(f32, f64)>(id)).unwrap_or((0.0, time));
        if level >= peak || !self.on || time - since > 1.5 { (peak, since) = (level, time); }
        ui.data_mut(|d| d.insert_temp(id, (peak, since)));
        if peak > 0.0 { ui.ctx().request_repaint_after(std::time::Duration::from_millis(80)); }
        Sound { decibels: self.decibels, now: Some((level, peak)), shine: self.shine }
    }
    fn value(&self, v: f64) -> String {
        let t = shown(v, &self.range, self.unit);
        match self.note { Some(n) if !n.is_empty() => format!("{t} · {n}"), _ if self.decibels => format!("{t} · {}", decibel_text(v as f32 / 100.0)), _ => t }
    }
    /// The loudest moment in numbers, in a small frame. Returns its width.
    fn peak(&self, q: &Painter, p: &Palette, at: Pos2, align: Align2, s: &Sound) -> f32 {
        let Some((_, peak)) = s.now else { return 0.0 };
        let peak = peak * self.range.max as f32 / 100.0;
        let mut job = egui::text::LayoutJob::default();
        job.append("PEAK ", 0.0, TextFormat::simple(semi(9.0), p.text3));
        job.append(&decibel_text(peak), 0.0, TextFormat::simple(semi(9.5), if peak > 0.0 { if p.dark { heat(p, peak.max(0.7)) } else { mix(heat(p, peak.max(0.7)), Color32::BLACK, 0.35) } } else { p.text3 }));
        let g = q.layout_job(job);
        // as wide as it can get, so it doesn't jump
        let r = align.anchor_size(at, vec2(g.size().x.max(76.0) + 12.0, 18.0));
        q.rect(r, 5.0, recess(p), Stroke::new(1.0, p.stroke), StrokeKind::Inside);
        q.galley(r.center() - g.size() / 2.0, g, p.text3);
        r.width()
    }
}

fn strip_button(ui: &mut Ui, p: &Palette, s: &Strip) -> bool {
    let (b, r) = ui.allocate_exact_size(vec2(76.0, 28.0), if s.button.is_some() { Sense::click() } else { Sense::hover() });
    let Some((text, lit, switch)) = s.button else { return false };
    let name = format!("{text}: {}", s.label);
    r.widget_info(|| if switch { WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), lit, s.label) } else { WidgetInfo::labeled(Role::Button, ui.is_enabled(), &name) });
    let q = ui.painter();
    if lit { gradient(q, b, 7.0, p.a, p.b, vec2(1.0, 0.0)); } else { q.rect_filled(b, 7.0, if r.hovered() { p.control_hover } else { p.control }); q.rect_stroke(b, 7.0, Stroke::new(1.0, p.stroke), StrokeKind::Inside); }
    focus_ring(ui, &r, b, 7.0, p);
    q.text(b.center(), Align2::CENTER_CENTER, text, semi(12.0), if lit { p.on_accent } else if switch { p.text2 } else { p.text });
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// One level with its icon, name, value and button: as a fader, a knob or a slider, whatever the user likes. Every level in the app is drawn here.
/// Returns (level changed, button clicked).
pub fn strip(ui: &mut Ui, p: &Palette, s: &Strip, v: &mut f64) -> (bool, bool) {
    let Some(width) = strip_width(p) else { return strip_row(ui, p, s, v) };
    let (mut changed, mut clicked) = (false, false);
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Center), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (head, r) = ui.allocate_exact_size(vec2(width, 62.0), Sense::hover());
        icon_at(ui.painter(), pos2(head.center().x, head.top() + 12.0), s.icon, 20.0, if s.on { p.a } else { p.text3 });
        let mut job = egui::text::LayoutJob::simple(s.label.into(), semi(12.5), if s.on { p.text } else { p.text2 }, width - 10.0);
        job.halign = Align::Center;
        job.wrap.max_rows = 2;
        ui.painter().galley(pos2(head.center().x, head.top() + 28.0), ui.ctx().fonts_mut(|f| f.layout_job(job)), p.text);
        if let Some(d) = s.hint { r.on_hover_text(d); }
        let sound = s.sound(ui);
        if sound.now.is_some() { let (r, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover()); s.peak(ui.painter(), p, r.center(), Align2::CENTER_CENTER, &sound); }
        ui.add_enabled_ui(s.enabled, |ui| changed = if p.look == Look::Knob { knob(ui, p, v, &s.range, s.on, s.label, &sound) } else { track(ui, p, vec2(114.0, 270.0) * p.scale, true, v, &s.range, s.on, s.label, &sound) }.changed());
        ui.add(Label::new(RichText::new(if s.decibels { s.value(*v) } else { shown(*v, &s.range, s.unit) }).font(semi(13.0)).color(p.text)));
        if let Some(n) = s.note { ui.add(Label::new(RichText::new(if n.is_empty() { " " } else { n }).font(body(11.5)).color(p.text3))); }
        clicked = strip_button(ui, p, s);
    });
    (changed, clicked)
}
/// A slider smaller than normal is also shorter, and keeps its place.
fn short<R>(ui: &mut Ui, p: &Palette, width: f32, f: impl FnOnce(&mut Ui, f32) -> R) -> R {
    let w = width * p.scale.min(1.0);
    let x = ui.spacing().item_spacing.x;
    let r = f(ui, w);
    if width - w > x { ui.add_space(width - w - x); }
    r
}
fn strip_row(ui: &mut Ui, p: &Palette, s: &Strip, v: &mut f64) -> (bool, bool) {
    let (mut changed, mut clicked) = (false, false);
    let wide = ui.available_width() >= 560.0;
    let button = if s.button.is_some() { 84.0 } else { 0.0 };
    let sound = s.sound(ui);
    // everything is centred on the track, which has its scale below it
    let line = 2.0 * MIDDLE * p.scale.max(0.8);
    let name = |ui: &mut Ui, width: f32, high: f32| {
        let g = ui.painter().layout(s.label.into(), semi(13.5), if s.on { p.text } else { p.text2 }, width - 32.0);
        let hint = s.hint.filter(|_| wide).map(|h| ui.painter().layout(h.into(), body(12.0), p.text2, width - 32.0));
        let beside = sound.now.is_some() && 32.0 + g.size().x + 10.0 + 92.0 <= width;
        let below_it = sound.now.is_some() && !beside;
        let h = g.size().y + hint.as_ref().map_or(0.0, |x| x.size().y + 2.0) + if below_it { 20.0 } else { 0.0 };
        let (r, _) = ui.allocate_exact_size(vec2(width, h.max(high)), Sense::hover());
        icon_at(ui.painter(), pos2(r.left() + 11.0, r.center().y), s.icon, 20.0, if s.on { p.a } else { p.text3 });
        let y = r.center().y - h / 2.0;
        let (end, below) = (r.left() + 32.0 + g.size().x, y + g.size().y + 2.0);
        ui.painter().galley(pos2(r.left() + 32.0, y), g, p.text);
        if beside { s.peak(ui.painter(), p, pos2(end + 10.0, r.center().y), Align2::LEFT_CENTER, &sound); }
        if below_it { s.peak(ui.painter(), p, pos2(r.left() + 32.0, below), Align2::LEFT_TOP, &sound); }
        if let Some(x) = hint { ui.painter().galley(pos2(r.left() + 32.0, below), x, p.text2); }
    };
    let text = |ui: &mut Ui, v: f64, width: f32, high: f32| { let (r, _) = ui.allocate_exact_size(vec2(width, high), Sense::hover()); ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, s.value(v), body(12.5), p.text2); };
    let press = |ui: &mut Ui| button > 0.0 && ui.vertical(|ui| { ui.add_space((line - 28.0).max(0.0) / 2.0); strip_button(ui, p, s) }).inner;
    let val = if s.decibels || s.note.is_some_and(|n| !n.is_empty()) { 106.0 } else { 62.0 };
    let mut level = |ui: &mut Ui, width: f32, v: &mut f64| ui.add_enabled_ui(s.enabled, |ui| changed = short(ui, p, width, |ui, w| track(ui, p, vec2(w, ROW * p.scale), false, v, &s.range, s.on, s.label, &sound).changed()));
    if wide {
        ui.horizontal_top(|ui| {
            let left = (ui.available_width() * 0.32).min(260.0);
            name(ui, left, line);
            let width = ui.available_width() - val - button - ui.spacing().item_spacing.x * if button > 0.0 { 2.0 } else { 1.0 };
            level(ui, width, v);
            text(ui, *v, val, line);
            clicked = press(ui);
        });
    } else {
        ui.horizontal(|ui| { let w = ui.available_width() - val - ui.spacing().item_spacing.x; name(ui, w, 30.0); text(ui, *v, val, 24.0); });
        ui.horizontal_top(|ui| {
            let width = ui.available_width() - button;
            level(ui, width, v);
            clicked = press(ui);
        });
    }
    (changed, clicked)
}

/// Levels next to each other, as many as fit (sliders: below each other), with thin lines between them.
pub fn strips(ui: &mut Ui, p: &Palette, count: usize, draw: impl FnMut(&mut Ui, usize)) { mixed(ui, p, &vec![(p.clone(), 1); count], draw) }
/// How wide one thing made of `n` levels is: levels that belong together are one thing, in a frame.
fn unit_width((p, n): &(Palette, usize)) -> Option<f32> { strip_width(p).map(|w| if *n > 1 { w * *n as f32 + 2.0 * UNIT } else { w }) }
const UNIT: f32 = 6.0;
/// The same for things that don't all look alike: a palette and the number of levels of each.
pub fn mixed(ui: &mut Ui, p: &Palette, each: &[(Palette, usize)], draw: impl FnMut(&mut Ui, usize)) { mixed_tagged(ui, p, each, &[], draw) }
/// The same, with a small heading over the first of each group: `tags[i]` names the group of thing `i`.
pub fn mixed_tagged(ui: &mut Ui, p: &Palette, each: &[(Palette, usize)], tags: &[&str], mut draw: impl FnMut(&mut Ui, usize)) {
    let starts = |i: usize| -> Option<&str> { let t = *tags.get(i)?; (!t.is_empty() && (i == 0 || tags.get(i - 1) != Some(&t))).then_some(t) };
    let tagged = tags.iter().any(|t| !t.is_empty());
    let room = ui.available_width() + 0.5;
    let mut rows: Vec<Vec<usize>> = vec![];
    let mut left = 0.0;
    for (i, x) in each.iter().enumerate() {
        let width = unit_width(x);
        match width { Some(w) if w <= left && !rows.is_empty() => left -= w, _ => { rows.push(vec![]); left = width.map_or(0.0, |w| room - w); } }
        rows.last_mut().unwrap().push(i);
    }
    for (n, row) in rows.iter().enumerate() {
        if n > 0 { separator(ui, p); }
        if let [i] = row[..] && unit_width(&each[i]).is_none() {
            if let Some(t) = starts(i) { if i > 0 { ui.add_space(8.0); } overline(ui, p, t); ui.add_space(2.0); }
            ui.push_id(i, |ui| draw(ui, i));
            continue;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for i in row {
                let x = ui.cursor().min.x;
                let group = starts(*i);
                let r = ui.push_id(i, |ui| ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if tagged {
                        let width = unit_width(&each[*i]).unwrap_or(80.0);
                        let (t, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
                        if let Some(g) = group {
                            ui.painter().text(pos2(t.left() + 8.0, t.center().y), Align2::LEFT_CENTER, g.to_uppercase(), semi(10.5), p.a);
                            ui.painter().hline(t.left() + 8.0..=t.right() - 4.0, t.bottom() - 1.0, Stroke::new(1.0, p.stroke));
                        } else if starts_before(tags, *i) { ui.painter().hline(t.left()..=t.right() - 4.0, t.bottom() - 1.0, Stroke::new(1.0, p.stroke)); }
                    }
                    draw(ui, *i)
                })).response.rect;
                let line = if group.is_some() && i != &row[0] { Stroke::new(1.5, p.text3) } else { Stroke::new(1.0, p.stroke) };
                if i != &row[0] && (group.is_some() || each[*i].1 == 1 && each[*i - 1].1 == 1) { ui.painter().vline(x, r.y_range().shrink(4.0), line); }
            }
        });
    }
}
/// Levels that belong together, like an effect and its frequency: one frame around them.
pub fn unit(ui: &mut Ui, p: &Palette, count: usize, mut draw: impl FnMut(&mut Ui, usize)) {
    let edge = ui.painter().add(Shape::Noop);
    let rows = strip_width(p).is_none();
    let r = Frame::new().inner_margin(Margin::symmetric(if rows { 12 } else { UNIT as i8 }, if rows { 8 } else { 6 })).show(ui, |ui| {
        if rows { ui.set_width(ui.available_width()); for i in 0..count { ui.push_id(i, |ui| if i > 0 { ui.horizontal(|ui| { ui.add_space(22.0); ui.vertical(|ui| draw(ui, i)); }); } else { draw(ui, i) }); } }
        else { ui.horizontal_top(|ui| { ui.spacing_mut().item_spacing.x = 0.0; for i in 0..count { ui.push_id(i, |ui| draw(ui, i)); } }); }
    }).response.rect;
    ui.painter().set(edge, epaint::RectShape::new(r, p.radius * 0.8, p.bg.gamma_multiply(0.35), Stroke::new(1.0, mix(p.stroke, p.a, 0.35)), StrokeKind::Inside));
}
/// A choice and the level it belongs to, as one: the choice above a slider, or beside a fader or knob.
pub fn linked(ui: &mut Ui, p: &Palette, mut draw: impl FnMut(&mut Ui, bool)) {
    let Some(w) = strip_width(p) else { draw(ui, false); ui.add_space(4.0); draw(ui, true); return };
    let side = (ui.available_width() - w - 14.0).max(120.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| { ui.set_width(w); draw(ui, true); });
        ui.add_space(6.0);
        ui.vertical(|ui| { ui.set_width(side); draw(ui, false); });
    });
}
/// Cards next to each other where there is room for two, else below each other.
pub fn in_pairs(ui: &mut Ui, p: &Palette, count: usize, mut draw: impl FnMut(&mut Ui, usize)) {
    let gap = 12.0;
    let two = ui.available_width() >= 700.0 && count > 1;
    let width = if two { (ui.available_width() - gap) / 2.0 } else { ui.available_width() };
    for i in (0..count).step_by(if two { 2 } else { 1 }) {
        if i > 0 { ui.add_space(gap); }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for n in i..(i + if two { 2 } else { 1 }).min(count) {
                ui.push_id(n, |ui| ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| { ui.spacing_mut().item_spacing.x = 8.0; ui.set_width(width); card(ui, p, |ui| draw(ui, n)); }));
            }
        });
    }
}

/// Levels with other settings (asked for as None) next to them when there is room, else below.
pub fn strips_and(ui: &mut Ui, p: &Palette, count: usize, draw: impl FnMut(&mut Ui, Option<usize>)) { mixed_and(ui, p, &vec![(p.clone(), 1); count], draw) }
/// Whether thing `i` belongs to a named group: the group's line runs on over it.
fn starts_before(tags: &[&str], i: usize) -> bool { tags.get(i).is_some_and(|t| !t.is_empty()) }
pub fn mixed_and(ui: &mut Ui, p: &Palette, each: &[(Palette, usize)], draw: impl FnMut(&mut Ui, Option<usize>)) { mixed_and_tagged(ui, p, each, &[], draw) }
pub fn mixed_and_tagged(ui: &mut Ui, p: &Palette, each: &[(Palette, usize)], tags: &[&str], mut draw: impl FnMut(&mut Ui, Option<usize>)) {
    let taken: Option<f32> = each.iter().map(unit_width).sum();
    if let Some(w) = taken.filter(|w| ui.available_width() - w - 24.0 >= 430.0) {
        let side = ui.available_width() - w - 24.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| { ui.set_width(w); mixed_tagged(ui, p, each, tags, |ui, i| draw(ui, Some(i))); });
            ui.add_space(16.0);
            ui.vertical(|ui| { ui.set_width(side); draw(ui, None); });
        });
        return;
    }
    mixed_tagged(ui, p, each, tags, |ui, i| draw(ui, Some(i)));
    // the line only when something follows it
    let (line, from) = (ui.painter().add(Shape::Noop), ui.cursor().min);
    if !each.is_empty() { ui.add_space(17.0); }
    let start = ui.cursor().min.y;
    draw(ui, None);
    if !each.is_empty() && ui.cursor().min.y > start + 1.0 { let y = from.y + 8.0; ui.painter().set(line, Shape::line_segment([pos2(from.x, y), pos2(ui.max_rect().right(), y)], Stroke::new(1.0, p.stroke))); }
}

/// The knob of a mixing desk in a ring of lights, with its scale around it.
#[allow(clippy::too_many_arguments)]
fn knob(ui: &mut Ui, p: &Palette, v: &mut f64, range: &Range, active: bool, name: &str, s: &Sound) -> Response {
    let k = p.scale;
    let (rect, mut r) = ui.allocate_exact_size(vec2(138.0, 124.0) * k, Sense::click_and_drag());
    *v = held(ui, &r, *v);
    let c = pos2(rect.center().x, rect.top() + 69.0 * k);
    let mut to = None;
    if r.is_pointer_button_down_on() && let Some(m) = r.interact_pointer_pos() && (m - c).length() > 8.0 * k {
        // dial from 7 o'clock (0) to 5 o'clock (100)
        let a = ((m - c).angle().to_degrees() - 135.0).rem_euclid(360.0);
        to = Some(if a <= 270.0 { a / 270.0 } else if a < 315.0 { 1.0 } else { 0.0 });
    }
    if r.hovered() { let w = ui.input(|i| i.smooth_scroll_delta().y); if w != 0.0 && ui.input(|i| i.modifiers.shift) { to = Some(((*v - range.min) / (range.max - range.min)) as f32 + w.signum() * (range.step / (range.max - range.min)).max(0.01) as f32); } }
    moved(ui, &mut r, v, range, name, to);
    let t = (((*v - range.min) / (range.max - range.min)).clamp(0.0, 1.0)) as f32;
    let q = ui.painter();
    let at = |t: f32, d: f32| c + Vec2::angled((135.0 + 270.0 * t).to_radians()) * (d * k);
    let arc = |a: f32, b: f32, d: f32| -> Vec<Pos2> { let n = ((b - a) * 90.0).ceil().max(1.0) as i32; (0..=n).map(|i| at(a + (b - a) * i as f32 / n as f32, d)).collect() };

    let (numbers, small) = marks(range, s.decibels);
    for t in small { q.line_segment([at(t, 52.5), at(t, 54.5)], Stroke::new(1.0, p.text3.gamma_multiply(0.55))); }
    let font = body((9.0 * k).clamp(8.5, 15.0));
    let mut taken: Vec<Rect> = vec![];
    for (t, text, zero) in numbers {
        let col = if zero && active && s.decibels { heat(p, 0.8) } else { p.text2 };
        q.line_segment([at(t, 52.5), at(t, 55.5)], Stroke::new(1.0, if zero { col } else { p.text3 }));
        let g = q.layout_no_wrap(text, font.clone(), col);
        let b = Rect::from_center_size(at(t, 62.5), g.size());
        if taken.iter().any(|x| x.expand(0.5).intersects(b)) { continue; }
        taken.push(b);
        q.galley(b.min, g, col);
    }

    const RING: f32 = 42.5;
    let n = (64.0 * k).clamp(30.0, 64.0).min(46.0) as usize;
    let lamps = lights(p, range, t, n, active, s);
    let ring = |width: f32, col: Color32| { q.line(arc(0.0, 1.0, RING), Stroke::new(width * k, col)); for (e, x) in [(0.0, 1.0), (1.0, -1.0)] { let m = at(e, RING); let out = (at(e, RING) - at(e + 0.01 * x, RING)).normalized(); // round ends, only outwards so nothing is painted twice
        q.add(Shape::convex_polygon((0..=12).map(|i| m + Vec2::angled(out.angle() + (i as f32 * 15.0 - 90.0).to_radians()) * (width / 2.0 * k)).collect(), col, Stroke::NONE)); } };
    for (i, (col, on)) in lamps.iter().enumerate() { if *on && active { for (w, a) in [(25.0, 0.07), (21.0, 0.10)] { q.line(arc(i as f32 / n as f32, (i + 1) as f32 / n as f32, RING), Stroke::new(w * k, col.gamma_multiply(a))); } } }
    ring(17.0, mix(p.stroke, p.text3, 0.45));
    ring(14.5, recess(p));
    for (i, (col, on)) in lamps.into_iter().enumerate() {
        let x = (i as f32 + 0.5) / n as f32;
        if on && active {
            for d in [RING - 7.9, RING + 7.9] { q.line(arc(i as f32 / n as f32, (i + 1) as f32 / n as f32, d), Stroke::new(1.3 * k, col.gamma_multiply(0.6))); }
            q.line_segment([at(x, RING - 5.2), at(x, RING + 5.2)], Stroke::new(5.0 * k, col.gamma_multiply(0.25)));
        }
        q.line_segment([at(x, RING - 4.2), at(x, RING + 4.2)], Stroke::new(2.7 * k, col));
    }

    // the knob: a wide foot and the cap on it
    let [dark, middle, bright] = metal(p, r.hovered() || r.dragged());
    let disc = |d: f32| Rect::from_center_size(c, Vec2::splat(d * 2.0 * k));
    q.add(epaint::RectShape::filled(disc(30.0).translate(vec2(0.0, 3.0 * k)), 30.0 * k, Color32::from_black_alpha(if p.dark { 190 } else { 80 })).with_blur_width(9.0 * k));
    gradient(q, disc(30.0), 30.0 * k, middle, mix(dark, Color32::BLACK, if p.dark { 0.35 } else { 0.0 }), vec2(0.0, 1.0));
    q.circle_stroke(c, 29.5 * k, Stroke::new(1.0, mix(bright, if p.dark { Color32::BLACK } else { p.text3 }, 0.35)));
    gradient(q, disc(23.5), 23.5 * k, mix(middle, bright, 0.35), mix(dark, middle, 0.45), vec2(0.0, 1.0));
    q.circle_stroke(c, 23.2 * k, Stroke::new(1.2, mix(bright, if p.dark { Color32::BLACK } else { p.text3 }, 0.12)));
    let mark = glow(p, active);
    for (a, b) in [(11.5, 19.5), (24.5, 28.5)] {
        if active { q.line_segment([at(t, a - 1.0), at(t, b + 1.0)], Stroke::new(6.0 * k, mark.gamma_multiply(0.22))); }
        if s.shine { let x = pulse(ui); q.line_segment([at(t, a - 2.5), at(t, b + 2.5)], Stroke::new(12.0 * k, mark.gamma_multiply(0.35 * x))); }
        q.line_segment([at(t, a), at(t, b)], Stroke::new(2.8 * k, if s.shine { mix(mark, Color32::WHITE, 0.45) } else { mark }));
    }
    if r.has_focus() { q.circle_stroke(c, 32.5 * k, Stroke::new(1.5, p.a)); }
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
    let width = width.min(ui.available_width());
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

/// Two things next to each other, or below each other when there is no room.
pub fn beside<R>(ui: &mut Ui, narrow: bool, f: impl FnOnce(&mut Ui) -> R) -> R { if narrow { ui.vertical(f).inner } else { ui.horizontal_top(f).inner } }

/// Drop-down list. Returns the new index.
pub fn dropdown(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, width: f32, current: &str, items: &[(String, bool)]) -> Option<usize> {
    let mut hit = None;
    let width = width.min(ui.available_width()).max(60.0);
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
    // beside the text, so what comes next starts below the whole row
    let mut side = ui.new_child(UiBuilder::new().max_rect(area).layout(if stacked { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) }));
    let x = right(&mut side);
    let used = side.min_rect();
    if right_w > 0.0 && used.bottom() > rect.bottom() { ui.advance_cursor_after_rect(used.union(rect)); }
    x
}

// ------------------------------------------------------------------ equalizer curve

/// Draggable curve. Returns the band that changed.
/// What plays right now, behind an equalizer: levels (dB) at frequencies spread evenly on a log scale from 20 Hz to 20 kHz.
/// `x` places a frequency on the graph. Drawn like eqMac: a soft filled shape with a bright edge.
/// `tint` gives a frequency the colour of the band that shapes it most, like eqMac.
pub fn spectrum(q: &Painter, p: &Palette, plot: Rect, levels: &[f32], x: impl Fn(f32) -> f32, tint: impl Fn(f32) -> Option<Color32>) {
    if levels.len() < 2 { return; }
    let n = levels.len() as f32;
    let pts: Vec<(Pos2, Color32)> = levels.iter().enumerate().map(|(i, db)| {
        let f = 20.0 * 1000f32.powf((i as f32 + 0.5) / n);
        (pos2(x(f), plot.bottom() - plot.height() * ((db + 84.0) / 84.0).clamp(0.0, 1.0)), tint(f).unwrap_or(p.text))
    }).filter(|(pt, _)| pt.x >= plot.left() && pt.x <= plot.right()).collect();
    let (pts, cols): (Vec<Pos2>, Vec<Color32>) = pts.into_iter().unzip();
    if pts.len() < 2 { return; }
    // a little smoothing, so it reads as a shape and not as noise
    let smooth: Vec<Pos2> = (0..pts.len()).map(|i| { let a = pts[i.saturating_sub(1)].y; let c = pts[(i + 1).min(pts.len() - 1)].y; pos2(pts[i].x, (a + 2.0 * pts[i].y + c) / 4.0) }).collect();
    let mut m = Mesh::default();
    for (i, pt) in smooth.iter().enumerate() {
        let t = 1.0 - (pt.y - plot.top()) / plot.height();
        m.colored_vertex(*pt, cols[i].gamma_multiply(0.14 + 0.30 * t));
        m.colored_vertex(pos2(pt.x, plot.bottom()), cols[i].gamma_multiply(0.03));
        if i > 0 { let k = i as u32 * 2; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1); }
    }
    q.add(Shape::mesh(m));
    for (k, w) in smooth.windows(2).enumerate() { q.line_segment([w[0], w[1]], Stroke::new(1.4, cols[k].gamma_multiply(0.6))); }
}

/// The band that changes a frequency most, by its colour; none where all are near flat.
/// The colour of the band that shapes a frequency most; where no band changes anything (a flat equalizer), the band
/// nearest to it, so the sound always shows in the colours of the bands that would move it.
pub fn tint(bands: &[crate::effects::Band], f: f32) -> Option<Color32> {
    let shaping = bands.iter().enumerate().filter(|(_, b)| b.on).map(|(i, b)| (i, b.response(f).abs())).filter(|x| x.1 > 0.4).max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
    let nearest = || bands.iter().enumerate().filter(|(_, b)| b.freq > 0.0).min_by(|a, b| (f / a.1.freq).log2().abs().total_cmp(&(f / b.1.freq).log2().abs())).map(|x| x.0);
    shaping.or_else(nearest).map(|i| crate::ui::eq::band_color(i, bands.len()))
}
pub fn eq_graph(ui: &mut Ui, p: &Palette, height: f32, gains: &mut [f64], labels: &[String], range: f64, active: bool) -> Option<usize> { eq_graph_over(ui, p, height, gains, labels, range, active, &[]) }
/// The equalizer with what plays drawn behind it. The bands are taken to be octaves from 31 Hz, as the usual ten are.
#[allow(clippy::too_many_arguments)]
pub fn eq_graph_over(ui: &mut Ui, p: &Palette, height: f32, gains: &mut [f64], labels: &[String], range: f64, active: bool, live: &[f32]) -> Option<usize> {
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
    let shaped: Vec<crate::effects::Band> = (0..n).map(|i| crate::effects::Band { freq: 31.25 * 2f32.powi(i as i32), gain: gains[i] as f32, q: 1.41, ..Default::default() }).collect();
    spectrum(&q, p, plot, live, |f| plot.left() + plot.width() * (((f / 31.25).log2() + 0.5) / n as f32), |f| tint(&shaped, f));
    for k in -2..=2 {
        let db = k as f64 * range / 2.0;
        q.hline(plot.left() + 8.0..=plot.right() - 8.0, y(db), Stroke::new(1.0, if k == 0 { p.track } else { p.grid }));
        q.text(pos2(plot.left() - 10.0, y(db)), Align2::RIGHT_CENTER, if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") }, body(11.0), p.text3);
    }
    for i in 0..n {
        q.vline(x(i), plot.top() + 8.0..=plot.bottom() - 8.0, Stroke::new(1.0, p.grid));
        q.text(pos2(x(i), plot.bottom() + 16.0), Align2::CENTER_CENTER, labels.get(i).map_or("", |s| s), body(11.5), if hot == Some(i) { p.text } else { p.text3 });
    }
    // like eqMac: every band its own coloured shape, the sum as a white line on top
    let xf = |f: f32| plot.left() + plot.width() * (((f / 31.25).log2() + 0.5) / n as f32);
    let fx = |x: f32| 31.25 * 2f32.powf((x - plot.left()) / plot.width() * n as f32 - 0.5);
    let bands: Vec<crate::effects::Band> = (0..n).map(|i| crate::effects::Band { freq: 31.25 * 2f32.powi(i as i32), gain: gains[i] as f32, q: 1.41, ..Default::default() }).collect();
    let o = if active { 1.0 } else { 0.35 };
    let steps = 220;
    let xs: Vec<f32> = (0..=steps).map(|k| plot.left() + plot.width() * k as f32 / steps as f32).collect();
    let zero = y(0.0);
    for (i, b) in bands.iter().enumerate() {
        if b.gain == 0.0 { continue; }
        let col = crate::ui::eq::band_color(i, n);
        let line: Vec<Pos2> = xs.iter().map(|x| pos2(*x, y(b.response(fx(*x)) as f64))).collect();
        let mut m = Mesh::default();
        for (k, pt) in line.iter().enumerate() {
            m.colored_vertex(*pt, col.gamma_multiply(0.42 * o));
            m.colored_vertex(pos2(pt.x, zero), col.gamma_multiply(0.06 * o));
            if k > 0 { let j = k as u32 * 2; m.add_triangle(j - 2, j - 1, j); m.add_triangle(j - 1, j, j + 1); }
        }
        q.add(Shape::mesh(m));
        q.line(line, Stroke::new(1.5, col.gamma_multiply(0.8 * o)));
    }
    let total: Vec<Pos2> = xs.iter().map(|x| { let f = fx(*x); pos2(*x, y(bands.iter().map(|b| b.response(f)).sum::<f32>() as f64)) }).collect();
    q.line(total.clone(), Stroke::new(6.0, p.text.gamma_multiply(0.10 * o)));
    q.line(total, Stroke::new(2.4, p.text.gamma_multiply(0.95 * o)));
    let pts: Vec<Pos2> = (0..n).map(|i| pos2(x(i), y(gains[i]))).collect();
    let _ = xf;
    for (i, c) in pts.iter().enumerate() {
        let col = crate::ui::eq::band_color(i, n);
        if hot != Some(i) { q.circle(*c, 6.5, col.gamma_multiply(o), Stroke::new(2.0, p.card)); continue; }
        q.circle(*c, 9.0, col, Stroke::new(2.0, p.text));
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
/// One speaker, drawn to fit: a bookshelf speaker or a subwoofer.
fn speaker_art(q: &Painter, p: &Palette, r: Rect, sub: bool, hover: bool) {
    let (light, dark, black) = (Color32::from_rgb(0x3C, 0x3F, 0x48), Color32::from_rgb(0x1C, 0x1D, 0x22), Color32::from_rgb(0x10, 0x10, 0x13));
    let edge = Stroke::new(1.2, if hover { p.a } else { Color32::from_rgb(0x55, 0x58, 0x62) });
    let cone = |at: Pos2, size: f32| { q.circle(at, size, black, Stroke::new(2.0, p.a)); q.circle_filled(at, size / 3.0, p.a); };
    let c = r.center();
    let k = r.height() / if sub { 46.0 } else { 56.0 };
    gradient(q, r, 8.0, light, dark, vec2(0.0, 1.0));
    q.rect_stroke(r, 8.0, edge, StrokeKind::Middle);
    if sub { cone(c, 15.0 * k); } else { q.circle_filled(c - vec2(0.0, 13.5) * k, 4.0 * k, p.a); cone(c + vec2(0.0, 6.7) * k, 12.0 * k); }
}

/// Layout number = 1 + sub + 2×centre + 4×rear + 8×side.
pub fn present(layout: u32, s: Spk) -> bool { s.bit() == 0 || (layout.clamp(1, 16) - 1) & s.bit() != 0 }
pub fn layout_name(l: u32) -> String { let h = |s| present(l, s) as u32; format!("{}.{}", 2 + h(Spk::C) + 2 * h(Spk::RL) + 2 * h(Spk::SL), h(Spk::Sub)) }
pub fn layout_text(l: u32) -> &'static str {
    match l { 1 => "Stereo", 2 => "Stereo with subwoofer", 3 => "Front three", 4 => "Front three with subwoofer", 5 => "Quadraphonic", 6 => "Quad with subwoofer", 7 => "Surround", 16 => "Full surround with subwoofer", _ => "Surround with subwoofer" }
}

/// Height of the speaker and headphone pictures. Wider than the room there is, a bigger one wouldn't get.
pub fn map_height(p: &Palette, width: f32) -> f32 { (360.0 * p.scale).min(width.max(360.0)) }

/// A speaker's usual place in metres from the listener (x right, y front), as the room view starts it.
pub fn usual_place(name: &str) -> crate::effects::Spot {
    SPOTS.iter().find(|s| s.4 == name).map_or(crate::effects::Spot { x: 0.0, y: 2.0 }, |s| crate::effects::Spot { x: s.1 * METRES, y: -s.2 * METRES })
}
/// The picture's scale: its width is this many metres.
const METRES: f32 = 7.0;

/// Top-down room. `offer`: which extra speakers can be added (bits as in `Spk::bit`).
/// `places`: where the speakers stand, by name ("Front left"), in metres; they can be dragged there. Without it they stand in their usual places.
/// Returns the speaker that was clicked to add or remove it, and whether one was moved.
pub fn speaker_map(ui: &mut Ui, p: &Palette, width: f32, layout: u32, offer: u32, selected: &mut Option<Spk>, mut places: Option<&mut std::collections::BTreeMap<String, crate::effects::Spot>>) -> (Option<Spk>, bool) {
    let height = if places.is_some() { (width * 0.85).clamp(map_height(p, width), 560.0 * p.scale.max(1.0)) } else { map_height(p, width) };
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), if places.is_some() { Sense::click_and_drag() } else { Sense::click() });
    let k = map_height(p, width) / 360.0;
    let c = rect.center() - vec2(0.0, 4.0);
    let sc = (rect.width() * 0.9).min(rect.height() * 0.92);
    let pos = |x: f32, y: f32| c + vec2(x, y) * sc;
    // the side speakers take the subwoofer's place on the right, so it moves behind the listener
    let mut spots: Vec<_> = SPOTS.iter().filter(|s| present(layout, s.0) || offer & s.0.bit() != 0).map(|s| if s.0 == Spk::Sub && offer & 8 != 0 { (s.0, 0.0, 0.34, s.3, s.4, s.5) } else { *s }).collect();
    // where the speakers really stand
    if let Some(pl) = &places { for s in spots.iter_mut().filter(|s| present(layout, s.0)) { if let Some(at) = pl.get(s.4) { s.1 = at.x / METRES; s.2 = -at.y / METRES; } } }
    let hit = |spots: &[(Spk, f32, f32, &str, &str, &str)], m: Pos2| spots.iter().find(|s| { let d = m - pos(s.1, s.2); d.x.abs() < 34.0 * k && d.y.abs() < 40.0 * k }).map(|s| s.0);
    let mut hover = r.hover_pos().and_then(|m| hit(&spots, m));
    let mut out = None;
    let mut moved = false;
    // dragging a speaker that plays moves it
    let key = r.id.with("dragged");
    if r.drag_started() { let s = ui.input(|i| i.pointer.press_origin()).and_then(|m| hit(&spots, m)).filter(|s| present(layout, *s)); ui.data_mut(|d| d.insert_temp(key, s)); }
    let held: Option<Spk> = if r.dragged() { ui.data(|d| d.get_temp(key)).flatten() } else { None };
    if let (Some(s), Some(m), Some(pl)) = (held, r.interact_pointer_pos(), places.as_mut()) && let Some(spot) = spots.iter_mut().find(|x| x.0 == s) {
        // the whole speaker and its name stay on the plan
        let v = (m.clamp(rect.min + vec2(26.0, 32.0) * k, rect.max - vec2(26.0, 46.0) * k) - c) / sc;
        let mut at = crate::effects::Spot { x: (v.x * METRES * 10.0).round() / 10.0, y: (-v.y * METRES * 10.0).round() / 10.0 };
        if at.distance() < 0.4 { at = crate::effects::Spot { x: 0.0, y: 0.4 }; }
        // the others keep their places as shown
        for x in SPOTS.iter().filter(|x| present(layout, x.0)) { pl.entry(x.4.to_string()).or_insert_with(|| usual_place(x.4)); }
        pl.insert(spot.4.to_string(), at);
        (spot.1, spot.2) = (at.x / METRES, -at.y / METRES);
        moved = true;
        hover = Some(s);
    }
    if !r.dragged() && let Some(s) = r.interact_pointer_pos().and_then(|m| hit(&spots, m)) {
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
    if places.is_some() {
        // a metre grid, so places can be read off
        let step = sc / METRES;
        let mut x = c.x - (((c.x - rect.left()) / step).floor()) * step;
        while x < rect.right() { q.vline(x, rect.y_range(), Stroke::new(1.0, p.grid.gamma_multiply(0.7))); x += step; }
        let mut y = c.y - (((c.y - rect.top()) / step).floor()) * step;
        while y < rect.bottom() { q.hline(rect.x_range(), y, Stroke::new(1.0, p.grid.gamma_multiply(0.7))); y += step; }
        q.text(rect.left_bottom() + vec2(6.0, -6.0), Align2::LEFT_BOTTOM, "1 square = 1 m", body(11.0), p.text3);
        for i in 1..=3 { q.circle_stroke(c, step * i as f32, Stroke::new(1.0, p.a.gamma_multiply(0.30 - i as f32 * 0.06))); }
    } else {
        for i in 1..=3 { q.add(epaint::EllipseShape::stroke(c, vec2(sc * 0.16, sc * 0.135) * i as f32, Stroke::new(if i == 3 { 2.0 } else { 1.2 }, p.a.gamma_multiply(0.42 - i as f32 * 0.1)))); }
    }
    for s in spots.iter().filter(|s| present(layout, s.0) && s.0 != Spk::Sub) { q.extend(Shape::dashed_line(&[pos(s.1, s.2), c], Stroke::new(1.5, p.a.gamma_multiply(0.25)), 4.5, 6.0)); }
    let head = Color32::from_rgb(0x3A, 0x3D, 0x46);
    q.add(epaint::EllipseShape::filled(c + vec2(0.0, 16.0) * k, vec2(30.0, 14.0) * k, head));
    q.add(epaint::EllipseShape::filled(c, vec2(15.0, 17.0) * k, Color32::from_rgb(0x52, 0x56, 0x61)));
    q.add(epaint::EllipseShape::filled(c - vec2(0.0, 13.0) * k, vec2(5.0, 4.0) * k, head));
    for s in &spots {
        let (at, on, hv) = (pos(s.1, s.2), present(layout, s.0), hover == Some(s.0));
        let b = Rect::from_center_size(at, k * if s.0 == Spk::Sub { vec2(50.0, 46.0) } else { vec2(40.0, 56.0) });
        if on {
            if *selected == Some(s.0) { q.rect_stroke(b.expand(5.0), 13.0, Stroke::new(2.5, p.a), StrokeKind::Middle); }
            speaker_art(&q, p, b, s.0 == Spk::Sub, hv);
        } else {
            let col = if hv { p.a } else { p.text3 };
            let pts = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
            q.extend(Shape::dashed_line(&pts, Stroke::new(1.5, col), 5.0, 4.0));
            q.hline(at.x - 7.0..=at.x + 7.0, at.y, Stroke::new(2.0, col));
            q.vline(at.x, at.y - 7.0..=at.y + 7.0, Stroke::new(2.0, col));
        }
        q.text(pos2(at.x, b.bottom() + 13.0), Align2::CENTER_CENTER, s.3, if on { semi(12.0) } else { body(12.0) }, if on { p.text } else { p.text3 });
    }
    if hover.is_some() { r.on_hover_cursor(if places.is_some() && hover.is_some_and(|s| present(layout, s)) { CursorIcon::Grab } else { CursorIcon::PointingHand }); }
    (out, moved)
}

/// One socket: its colour, name and whether something is plugged in.
pub fn socket(ui: &mut Ui, p: &Palette, j: &crate::jacks::Jack) -> Rect {
    let state = match j.plugged { Some(true) => "Plugged in", Some(false) => "Empty", None => "No sensor" };
    let r = draw_socket(ui, p, j, state, j.plugged == Some(true), j.plugged == Some(true), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{}, {}: {state}", j.name, j.place)));
    r.rect
}
/// A socket that can be picked, with a line of text under its name.
pub fn socket_tile(ui: &mut Ui, p: &Palette, j: &crate::jacks::Jack, text: &str, picked: bool) -> Response {
    let r = draw_socket(ui, p, j, text, picked, false, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, picked, format!("{}, {text}", j.name)));
    if r.hovered() || r.has_focus() { ui.painter().rect_stroke(r.rect.shrink(1.0), 10.0, Stroke::new(1.8, p.a), StrokeKind::Inside); }
    r.on_hover_cursor(CursorIcon::PointingHand)
}
/// One of several big choices: an icon with its name.
pub fn tile(ui: &mut Ui, p: &Palette, icon: &str, text: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(150.0, 100.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, text));
    let strong = on || r.hovered() || r.has_focus();
    ui.painter().rect(rect.shrink(1.0), 10.0, if on { p.a.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::new(if strong { 1.8 } else { 1.0 }, if strong { p.a } else { p.text3.gamma_multiply(0.5) }), StrokeKind::Inside);
    icon_at(ui.painter(), pos2(rect.center().x, rect.top() + 34.0), icon, 32.0, if on { p.a } else { p.text2 });
    tile_name(ui, p, rect, text);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
/// A choice shown as a picture; `draw` paints it.
pub fn picture_tile(ui: &mut Ui, p: &Palette, text: &str, on: bool, draw: impl FnOnce(&mut Ui, Rect)) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(170.0, 130.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text));
    let strong = on || r.hovered() || r.has_focus();
    ui.painter().rect(rect.shrink(1.0), 10.0, if on { p.a.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::new(if strong { 1.8 } else { 1.0 }, if strong { p.a } else { p.text3.gamma_multiply(0.5) }), StrokeKind::Inside);
    draw(ui, Rect::from_min_max(rect.min + vec2(12.0, 12.0), rect.max - vec2(12.0, 42.0)));
    tile_name(ui, p, Rect::from_min_max(pos2(rect.left(), rect.bottom() - 94.0), rect.max), text);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
/// How a level looks in each style, small.
pub fn look_sample(ui: &mut Ui, p: &Palette, r: Rect, look: Look) {
    let (q, c) = (ui.painter(), r.center());
    let [dark, middle, bright] = metal(p, false);
    let fader = |m: Pos2, long: f32, up: bool, t: f32| {
        let turn = |along: f32, across: f32| if up { vec2(across, along) } else { vec2(along, across) };
        let at = |t: f32| m + if up { vec2(0.0, (0.5 - t) * long) } else { vec2((t - 0.5) * long, 0.0) };
        let g = Rect::from_center_size(m, turn(long + 10.0, 11.0));
        q.rect(g, 5.5, recess(p), Stroke::new(1.0, mix(p.stroke, p.text3, 0.45)), StrokeKind::Inside);
        let n = (long / 4.0) as usize;
        for i in 0..n { let x = (i as f32 + 0.5) / n as f32; q.rect_filled(Rect::from_center_size(at(x), turn(2.2, 6.0)), 1.0, if x <= t + 0.12 { heat(p, x) } else { mix(recess(p), heat(p, x), 0.22) }); }
        let h = Rect::from_center_size(at(t), turn(13.0, 17.0));
        gradient(q, h, 3.5, bright, middle, if up { vec2(0.0, 1.0) } else { vec2(1.0, 0.0) });
        q.rect_stroke(h, 3.5, Stroke::new(1.0, dark), StrokeKind::Inside);
        q.rect_filled(Rect::from_center_size(h.center(), turn(2.0, 11.0)), 1.0, glow(p, true));
    };
    match look {
        Look::Fader => for (dx, t) in [(-34.0, 0.65), (0.0, 0.35), (34.0, 0.75)] { fader(c + vec2(dx, 0.0), r.height() - 10.0, true, t); },
        Look::Slider => for (dy, t) in [(-22.0, 0.65), (0.0, 0.35), (22.0, 0.75)] { fader(c + vec2(0.0, dy), r.width() - 36.0, false, t); },
        Look::Knob => for (dx, t) in [(-34.0, 0.65_f32), (34.0, 0.35)] {
            let m = c + vec2(dx, 3.0);
            let at = |t: f32, d: f32| m + Vec2::angled((135.0 + 270.0 * t).to_radians()) * d;
            q.line((0..=40).map(|i| at(i as f32 / 40.0, 24.0)).collect::<Vec<_>>(), Stroke::new(9.0, recess(p)));
            for i in 0..26 { let x = (i as f32 + 0.5) / 26.0; q.line_segment([at(x, 21.5), at(x, 26.5)], Stroke::new(2.0, if x <= t + 0.1 { heat(p, x) } else { mix(recess(p), heat(p, x), 0.22) })); }
            gradient(q, Rect::from_center_size(m, Vec2::splat(32.0)), 16.0, bright, dark, vec2(0.0, 1.0));
            gradient(q, Rect::from_center_size(m, Vec2::splat(24.0)), 12.0, middle, dark, vec2(0.0, 1.0));
            q.line_segment([at(t, 5.0), at(t, 11.0)], Stroke::new(2.2, glow(p, true)));
        },
    }
}
fn tile_name(ui: &mut Ui, p: &Palette, rect: Rect, text: &str) {
    let mut job = text::LayoutJob::simple(text.into(), semi(12.5), p.text, rect.width() - 16.0);
    job.halign = Align::Center;
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.center().x, rect.top() + 72.0 - g.size().y / 2.0), g, p.text);
}
fn draw_socket(ui: &mut Ui, p: &Palette, j: &crate::jacks::Jack, state: &str, on: bool, plugged: bool, sense: Sense) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(150.0, 124.0), sense);
    let q = ui.painter_at(rect);
    q.rect(rect.shrink(1.0), 10.0, if on { p.a.gamma_multiply(0.14) } else { Color32::TRANSPARENT }, Stroke::new(if on { 1.8 } else { 1.0 }, if on { p.a } else { p.text3.gamma_multiply(0.5) }), StrokeKind::Inside);
    let c = pos2(rect.center().x, rect.top() + 34.0);
    let col = j.color.map_or(Color32::from_rgb(0x8A, 0x8F, 0x9A), |c| Color32::from_rgb(c[0], c[1], c[2]));
    let hole = Color32::from_rgb(0x10, 0x10, 0x13);
    let (metal, edge, lit) = (Color32::from_rgb(0xC9, 0xB0, 0x6A), Stroke::new(1.0, p.text3), if plugged { p.a } else { Color32::from_rgb(0x40, 0x43, 0x4C) });
    // each kind as it looks on the device
    let shape = j.shape();
    let ring = |r: f32| { if plugged { q.circle_stroke(c, r, Stroke::new(2.0, p.a)); } };
    let pins = |n: usize, r: f32, start: f32, size: f32| for k in 0..n { q.circle_filled(c + Vec2::angled((start + 360.0 / n as f32 * k as f32).to_radians()) * r, size, hole); };
    match shape {
        "optical" | "hdmi" | "dp" | "usb" | "usb-a" | "usb-b" | "ethernet" => {
            let (size, round) = match shape { "hdmi" | "dp" => (vec2(42.0, 18.0), 3.0), "usb" => (vec2(36.0, 14.0), 7.0), "usb-a" => (vec2(40.0, 16.0), 2.0), "usb-b" => (vec2(26.0, 26.0), 3.0), "ethernet" => (vec2(34.0, 30.0), 2.0), _ => (vec2(38.0, 26.0), 5.0) };
            let b = Rect::from_center_size(c, size);
            q.rect(b, round, hole, Stroke::new(3.0, col), StrokeKind::Middle);
            match shape {
                "hdmi" => { q.line_segment([b.left_bottom(), b.left_bottom() + vec2(5.0, 5.0)], Stroke::new(3.0, col)); q.line_segment([b.right_bottom(), b.right_bottom() + vec2(-5.0, 5.0)], Stroke::new(3.0, col)); }
                "dp" => { q.line_segment([b.right_bottom() + vec2(-9.0, 0.0), b.right_bottom() + vec2(0.0, -8.0)], Stroke::new(3.0, col)); }
                "usb-b" => { q.line_segment([b.left_top() + vec2(0.0, 7.0), b.left_top() + vec2(7.0, 0.0)], Stroke::new(3.0, col)); q.line_segment([b.right_top() + vec2(0.0, 7.0), b.right_top() + vec2(-7.0, 0.0)], Stroke::new(3.0, col)); }
                "ethernet" => { q.rect_filled(Rect::from_center_size(b.center_bottom() + vec2(0.0, 3.0), vec2(12.0, 6.0)), 1.0, hole); for k in 0..8 { q.line_segment([b.left_top() + vec2(5.0 + k as f32 * 3.5, 4.0), b.left_top() + vec2(5.0 + k as f32 * 3.5, 10.0)], Stroke::new(1.5, metal)); } }
                _ => {}
            }
            if shape == "usb-a" { q.rect_filled(Rect::from_min_size(b.min + vec2(5.0, 4.0), vec2(size.x - 10.0, 5.0)), 1.0, lit); }
            else if shape != "ethernet" { q.rect_filled(b.shrink2(vec2(9.0, size.y * 0.32)), 2.0, lit); }
        }
        "rca" | "coax" | "bnc" => {
            // a sleeve, the coloured ring and the hole for the pin; BNC has its locking pins
            q.circle(c, 19.0, if shape == "bnc" { Color32::from_rgb(0xB8, 0xBC, 0xC4) } else { metal }, edge);
            if shape == "bnc" { for a in [0.0_f32, 180.0] { q.circle_filled(c + Vec2::angled(a.to_radians()) * 20.0, 3.0, Color32::from_rgb(0xB8, 0xBC, 0xC4)); } q.circle(c, 12.0, hole, Stroke::NONE); q.circle_filled(c, 3.0, metal); }
            else { q.circle(c, 13.0, col, Stroke::new(1.0, Color32::from_black_alpha(90))); q.circle(c, 5.0, hole, Stroke::NONE); }
            ring(22.0);
        }
        "post" => {
            // a binding post: a coloured knob that screws down on the wire, with a hole for a banana plug
            q.circle(c, 18.0, col, edge);
            q.circle_stroke(c, 13.0, Stroke::new(1.5, Color32::from_white_alpha(60)));
            q.circle(c, 4.5, metal, Stroke::new(1.0, hole));
            ring(21.0);
        }
        "clip" => {
            // a spring clip: press the lever, push the wire into the hole
            let b = Rect::from_center_size(c, vec2(30.0, 38.0));
            q.rect(b, 4.0, Color32::from_rgb(0x2A, 0x2C, 0x33), edge, StrokeKind::Inside);
            q.rect(Rect::from_min_size(b.min + vec2(5.0, 4.0), vec2(20.0, 14.0)), 3.0, col, Stroke::NONE, StrokeKind::Inside);
            q.circle(b.center() + vec2(0.0, 9.0), 4.5, hole, Stroke::new(1.0, metal));
            if plugged { q.rect_stroke(b.expand(3.0), 6.0, Stroke::new(2.0, p.a), StrokeKind::Outside); }
        }
        "speakon" => {
            q.circle(c, 21.0, Color32::from_rgb(0x2A, 0x2C, 0x33), Stroke::new(3.0, col));
            q.circle(c, 13.0, hole, Stroke::new(1.0, metal));
            for a in [45.0_f32, 135.0, 225.0, 315.0] { q.rect_filled(Rect::from_center_size(c + Vec2::angled(a.to_radians()) * 13.0, Vec2::splat(4.0)), 1.0, Color32::from_rgb(0x2A, 0x2C, 0x33)); }
            q.rect_filled(Rect::from_center_size(c + vec2(0.0, -17.0), vec2(6.0, 5.0)), 1.0, metal);
            ring(24.0);
        }
        "xlr" | "xlr4" | "combo" | "mini-xlr" => {
            let r = if shape == "mini-xlr" { 15.0 } else { 21.0 };
            q.circle(c, r, Color32::from_rgb(0x2A, 0x2C, 0x33), Stroke::new(3.0, col));
            q.rect_filled(Rect::from_center_size(c + vec2(0.0, 2.0 - r), vec2(8.0, 5.0)), 1.0, metal);
            match shape {
                "combo" => { q.circle(c, 8.0, hole, Stroke::new(2.0, metal)); pins(3, 14.0, 90.0, 2.6); }
                "xlr4" => pins(4, 9.0, 45.0, 3.0),
                "mini-xlr" => pins(3, 6.0, 90.0, 2.2),
                _ => pins(3, 9.0, 90.0, 3.0),
            }
            ring(r + 3.0);
        }
        "euro" => {
            // a terminal block: a screw on top of each wire hole
            let b = Rect::from_center_size(c, vec2(44.0, 26.0));
            q.rect(b, 3.0, col, edge, StrokeKind::Inside);
            for k in 0..3 { let x = b.left() + 8.0 + k as f32 * 14.0; q.circle(pos2(x, b.top() + 8.0), 4.5, metal, Stroke::new(1.0, hole)); q.line_segment([pos2(x - 3.0, b.top() + 8.0), pos2(x + 3.0, b.top() + 8.0)], Stroke::new(1.2, hole)); q.rect_filled(Rect::from_center_size(pos2(x, b.bottom() - 6.0), vec2(8.0, 6.0)), 1.0, hole); }
            if plugged { q.rect_stroke(b.expand(3.0), 5.0, Stroke::new(2.0, p.a), StrokeKind::Outside); }
        }
        "din" => {
            q.circle(c, 19.0, Color32::from_rgb(0x2A, 0x2C, 0x33), Stroke::new(3.0, col));
            for k in 0..5 { q.circle_filled(c + Vec2::angled((180.0 + 45.0 * k as f32).to_radians()) * 11.0, 2.5, metal); }
            q.rect_filled(Rect::from_center_size(c + vec2(0.0, 16.0), vec2(6.0, 5.0)), 1.0, hole);
            ring(22.0);
        }
        "aux" => { q.circle(c, 17.0, Color32::from_rgb(0x2A, 0x2C, 0x33), Stroke::new(3.0, col)); q.text(c, Align2::CENTER_CENTER, "?", semi(16.0), metal); ring(20.0); }
        x => {
            // a jack: 2.5, 3.5, 4.4 or 6.35 mm, or the 3.5 mm one that also takes an optical plug
            let r = match x { "2.5" => 13.0, "4.4" => 19.0, "6.35" => 21.0, _ => 17.0 };
            q.circle(c, r, hole, Stroke::new(6.0, col));
            q.circle_stroke(c, r + 3.5, edge); // keeps a black or white ring visible on any skin
            if x == "mini-optical" { q.rect_filled(Rect::from_center_size(c, Vec2::splat(9.0)), 1.5, Color32::from_rgb(0xD0, 0x40, 0x40)); }
            if plugged { q.circle(c, r * 0.5, Color32::from_rgb(0xD8, 0xDB, 0xE2), Stroke::new(2.0, p.a)); }
        }
    }
    // what it carries alone, as on the device: L, R or M
    if let Some(t) = match j.channel.as_str() { "left" => Some("L"), "right" => Some("R"), "mono" => Some("M"), _ => None } {
        let b = Rect::from_center_size(c + vec2(30.0, -12.0), vec2(18.0, 16.0));
        q.rect(b, 4.0, p.card, edge, StrokeKind::Inside);
        q.text(b.center(), Align2::CENTER_CENTER, t, semi(10.5), p.text);
    }
    let line = |y: f32, t: &str, f: FontId, col: Color32| {
        let g = q.layout(t.into(), f, col, rect.width() - 12.0);
        let h = g.size().y;
        q.galley(pos2(rect.center().x - g.size().x / 2.0, y), g, col);
        h
    };
    let h = line(rect.top() + 62.0, &j.name, semi(12.5), p.text);
    line(rect.top() + 64.0 + h, state, body(12.0), if plugged { p.good } else { p.text3 });
    r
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

/// A level strip that isn't one of the device's own controls, drawn in a row with them: the Mixer's own channels.
pub struct Extra { pub id: String, pub icon: &'static str, pub label: String, pub hint: Option<String>, pub on: bool, pub enabled: bool, pub max: f64, pub value: f64,
    pub level: Option<f32>, pub decibels: bool, pub button: (String, bool), pub choice: Option<(String, Vec<(String, bool)>)>, pub first: bool,
    /// The heading it stands under in the Mixer: Hardware or Apps; empty for the main level.
    pub group: &'static str }
#[derive(Default, Clone, Copy)]
pub struct ExtraHit { pub value: Option<f64>, pub clicked: bool, pub pick: Option<usize> }
pub fn extra(ui: &mut Ui, p: &Palette, e: &Extra) -> ExtraHit {
    let mut v = e.value;
    let s = Strip { icon: e.icon, label: &e.label, hint: e.hint.as_deref(), on: e.on, enabled: e.enabled, range: Range { min: 0.0, max: e.max, step: 1.0 }, unit: "%", note: None, level: e.level, decibels: e.decibels, shine: false, button: Some((&e.button.0, e.button.1, true)) };
    let mut hit = ExtraHit::default();
    ui.vertical(|ui| {
        let (changed, clicked) = strip(ui, p, &s, &mut v);
        hit = ExtraHit { value: changed.then_some(v), clicked, pick: None };
        if let Some((cur, names)) = &e.choice {
            // inside the strip, centred under its button, with the arrow counted in
            let outer = strip_width(p).unwrap_or(180.0);
            let width = outer - 36.0;
            let room = ((width - 6.0) / 7.2).max(6.0) as usize;
            let short = if cur.chars().count() > room { format!("{}…", cur.chars().take(room - 1).collect::<String>().trim_end()) } else { cur.clone() };
            ui.allocate_ui_with_layout(vec2(outer, 0.0), Layout::top_down(Align::Center), |ui| {
                ui.set_width(outer);
                ui.add_space(8.0);
                hit.pick = dropdown(ui, ("extra", &e.id), width, &short, names);
            });
        }
    });
    hit
}
