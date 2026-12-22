//! The expert equalizer (any number of bands of any shape, drawn over the live spectrum) and the room view
//! (drag each speaker to where it stands; nearer ones are delayed and turned down).

use super::theme::{Palette, body, semi};
use super::widgets as w;
use crate::app::App;
use crate::effects::{Band, Chain, Filter};
use crate::system::{Dir, Endpoint};
use eframe::egui::*;

const LOW: f32 = 20.0;
const HIGH: f32 = 20000.0;
const RANGE: f32 = 24.0;

/// A colour of its own for every band, around the colour wheel like the bands' frequencies.
pub fn band_color(i: usize, n: usize) -> Color32 {
    let h = 0.02 + 0.72 * i as f32 / n.max(2).saturating_sub(1) as f32;
    let f = |k: f32| { let k = (k + h * 6.0) % 6.0; ((1.0 - 0.72 * k.min(4.0 - k).clamp(0.0, 1.0)) * 242.0) as u8 };
    Color32::from_rgb(f(5.0), f(3.0), f(1.0))
}
fn hz(f: f32) -> String { if f >= 1000.0 { format!("{:.2}k", f / 1000.0).replace(".00k", "k") } else { format!("{f:.0}") } }

impl App {
    /// What the device plays (or hears) right now, split into frequencies; empty where it can't be measured.
    pub fn live_spectrum(&mut self, ui: &Ui, e: &Endpoint) -> Vec<f32> {
        if !cfg!(target_os = "linux") || !self.set.meters { return vec![]; }
        // an app's own equalizer: what its stand-in carries
        let id = if crate::effects::is_app(e) { crate::effects::app_node(e) } else { e.id.clone() };
        let source = if e.dir == Dir::Out { format!("{id}.monitor") } else { id };
        let ctx = ui.ctx().clone();
        self.spectrum.get(&source, move || ctx.request_repaint_after(std::time::Duration::from_millis(50)))
    }
    pub fn expert_eq(&mut self, ui: &mut Ui, c: &mut Chain, e: &Endpoint) {
        let p = self.pal.clone();
        let n = c.custom.len();
        // the graph
        let height = 300.0 * p.scale.max(1.0);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let plot = Rect::from_min_max(rect.min + vec2(40.0, 10.0), rect.max - vec2(10.0, 24.0));
        let fx = |f: f32| plot.left() + plot.width() * (f / LOW).ln() / (HIGH / LOW).ln();
        let xf = |x: f32| LOW * (HIGH / LOW).powf(((x - plot.left()) / plot.width()).clamp(0.0, 1.0));
        let gy = |g: f32| plot.top() + plot.height() * (RANGE - g.clamp(-RANGE, RANGE)) / (2.0 * RANGE);
        let yg = |y: f32| (RANGE - (y - plot.top()) / plot.height() * 2.0 * RANGE).clamp(-RANGE, RANGE);
        let q = ui.painter_at(rect);
        q.rect_filled(plot, p.radius, p.plot);
        // what plays right now, behind everything
        let levels = self.live_spectrum(ui, e);
        w::spectrum(&q, &p, plot, &levels, fx, |f| w::tint(&c.custom, f));
        for db in [-24, -12, 0, 12, 24] {
            q.hline(plot.left()..=plot.right(), gy(db as f32), Stroke::new(1.0, if db == 0 { p.track } else { p.grid }));
            q.text(pos2(plot.left() - 8.0, gy(db as f32)), Align2::RIGHT_CENTER, if db > 0 { format!("+{db}") } else { format!("{db}") }, body(11.0), p.text3);
        }
        for f in [20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0] {
            q.vline(fx(f), plot.top()..=plot.bottom(), Stroke::new(1.0, p.grid));
            q.text(pos2(fx(f), plot.bottom() + 12.0), Align2::CENTER_CENTER, hz(f), body(11.0), p.text3);
        }
        let xs: Vec<f32> = (0..=200).map(|i| plot.left() + plot.width() * i as f32 / 200.0).collect();
        let o = if c.on { 1.0 } else { 0.4 };
        // each band as a coloured shape from the 0 dB line
        for (i, b) in c.custom.iter().enumerate().filter(|x| x.1.on) {
            let col = band_color(i, n);
            let mut m = Mesh::default();
            let line: Vec<Pos2> = xs.iter().map(|x| pos2(*x, gy(b.response(xf(*x))))).collect();
            for (k, pt) in line.iter().enumerate() {
                m.colored_vertex(*pt, col.gamma_multiply(0.38 * o));
                m.colored_vertex(pos2(pt.x, gy(0.0)), col.gamma_multiply(0.10 * o));
                if k > 0 { let j = k as u32 * 2; m.add_triangle(j - 2, j - 1, j); m.add_triangle(j - 1, j, j + 1); }
            }
            q.add(Shape::mesh(m));
            q.line(line, Stroke::new(1.5, col.gamma_multiply(o)));
        }
        // and what they make together
        let total: Vec<Pos2> = xs.iter().map(|x| pos2(*x, gy(c.curve(xf(*x))))).collect();
        q.line(total, Stroke::new(2.5, p.text.gamma_multiply(o)));
        // handles: drag for frequency and gain, scroll for width, double-click empty space for a new band
        let at = |b: &Band| pos2(fx(b.freq), gy(if b.filter.gain() { b.gain } else { 0.0 }));
        let key = r.id.with("band");
        let near = |bands: &[Band], m: Pos2| bands.iter().enumerate().filter(|x| x.1.on).map(|(i, b)| (i, at(b).distance(m))).filter(|x| x.1 < 16.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        if r.drag_started() && let Some(m) = ui.input(|i| i.pointer.press_origin()) { ui.data_mut(|d| d.insert_temp(key, near(&c.custom, m))); }
        let held: Option<usize> = if r.dragged() { ui.data(|d| d.get_temp(key)).flatten() } else { None };
        let hot = held.or_else(|| r.hover_pos().and_then(|m| near(&c.custom, m)));
        if let (Some(i), Some(m)) = (held, r.interact_pointer_pos()) {
            let b = &mut c.custom[i];
            b.freq = (xf(m.x) * 10.0).round() / 10.0;
            if b.filter.gain() { b.gain = (yg(m.y) * 10.0).round() / 10.0; }
        }
        if let Some(i) = hot && r.hovered() {
            let s = ui.input(|x| x.smooth_scroll_delta.y);
            if s != 0.0 { let b = &mut c.custom[i]; b.q = (b.q * (1.0 + s / 400.0)).clamp(0.1, 10.0); }
        }
        if r.double_clicked() && let Some(m) = r.interact_pointer_pos() && near(&c.custom, m).is_none() && plot.contains(m) {
            c.custom.push(Band { freq: xf(m.x).round(), gain: yg(m.y).round(), ..Default::default() });
        }
        for (i, b) in c.custom.iter().enumerate().filter(|x| x.1.on) {
            let col = band_color(i, n);
            let pt = at(b);
            q.circle(pt, if hot == Some(i) { 9.0 } else { 7.0 }, col, Stroke::new(2.0, p.card));
            if hot == Some(i) {
                let t = if b.filter.gain() { format!("{} Hz  {:+.1} dB  Q {:.2}", hz(b.freq), b.gain, b.q) } else { format!("{}  {} Hz  Q {:.2}", b.filter.name(), hz(b.freq), b.q) };
                let g = q.layout_no_wrap(t, semi(12.0), p.card);
                let mut bx = Rect::from_center_size(pt - vec2(0.0, 26.0), g.size() + vec2(14.0, 6.0));
                if bx.top() < plot.top() { bx = bx.translate(vec2(0.0, 52.0)); }
                let bx = bx.translate(vec2((plot.left() - bx.left()).max(0.0) + (plot.right() - bx.right()).min(0.0), 0.0));
                q.rect_filled(bx, 6.0, p.text);
                q.galley(bx.min + vec2(7.0, 3.0), g, p.card);
            }
        }
        r.on_hover_cursor(if hot.is_some() { CursorIcon::Grab } else { CursorIcon::Crosshair })
            .on_hover_text_at_pointer("Drag a point to set its frequency and level. Scroll over it for its width. Double-click an empty place for a new band.");

        // the bands side by side, like the channels of a mixing desk
        ui.add_space(8.0);
        let mut remove = None;
        let col_w = 78.0;
        ScrollArea::horizontal().id_salt("bands").show(ui, |ui| ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for i in 0..n {
                let col = band_color(i, n);
                ui.push_id(i, |ui| Frame::new().fill(p.plot).corner_radius(p.radius).inner_margin(Margin::symmetric(4, 6)).show(ui, |ui| {
                    ui.set_width(col_w);
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        let b = &mut c.custom[i];
                        ui.horizontal(|ui| {
                            ui.add_space(2.0);
                            w::switch(ui, &p, &mut b.on, "Band on").on_hover_text("Band on or off");
                            let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            ui.painter().rect_filled(dot, 3.0, if b.on { col } else { p.text3 });
                            let (x, xr) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                            w::icon_at(ui.painter(), x.center(), "Close", 15.0, if xr.hovered() { p.bad } else { p.text3 });
                            if xr.on_hover_text("Remove this band").clicked() { remove = Some(i); }
                        });
                        let names: Vec<(String, bool)> = Filter::ALL.iter().map(|f| (f.name().to_string(), true)).collect();
                        if let Some(k) = w::dropdown(ui, ("shape", i), col_w, b.filter.name(), &names) { b.filter = Filter::ALL[k]; }
                        let speed = (b.freq as f64 * 0.01).max(0.5);
                        ui.add(DragValue::new(&mut b.freq).range(LOW..=HIGH).speed(speed).custom_formatter(|v, _| format!("{} Hz", hz(v as f32))).custom_parser(|s| {
                            let s = s.trim().trim_end_matches("Hz").trim().to_lowercase();
                            s.strip_suffix('k').map_or_else(|| s.parse().ok(), |k| k.trim().parse::<f64>().ok().map(|v| v * 1000.0))
                        }));
                        ui.add_enabled_ui(b.filter.gain(), |ui| {
                            fader(ui, &p, &mut b.gain, col, 140.0);
                            ui.add(DragValue::new(&mut b.gain).range(-RANGE..=RANGE).speed(0.1).custom_formatter(|v, _| format!("{v:+.1} dB")));
                        });
                        knob(ui, &p, &mut b.q, col);
                        ui.add(DragValue::new(&mut b.q).range(0.1..=10.0).speed(0.01).prefix("Q ").max_decimals(2));
                    });
                }));
            }
        }));
        if let Some(i) = remove { c.custom.remove(i); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if w::button(ui, &p, "Add band", Some("Plus"), true).clicked() {
                // into the widest gap between the bands there are
                let mut fs: Vec<f32> = c.custom.iter().map(|b| b.freq).chain([LOW, HIGH]).collect();
                fs.sort_by(f32::total_cmp);
                let f = fs.windows(2).max_by(|a, b| (a[1] / a[0]).total_cmp(&(b[1] / b[0]))).map_or(1000.0, |x| (x[0] * x[1]).sqrt().round());
                c.custom.push(Band { freq: f, ..Default::default() });
            }
            if w::button(ui, &p, "Sort by frequency", Some("SortAscending"), false).clicked() { c.custom.sort_by(|a, b| a.freq.total_cmp(&b.freq)); }
            if w::button(ui, &p, "Flat", Some("Restore"), false).clicked() { for b in &mut c.custom { if b.filter.gain() { b.gain = 0.0; } } }
        });
        let lower = c.headroom();
        if lower < -0.1 { w::caption(ui, &p, &format!("AudioDeck lowers the signal by {:.1} dB on its own, so the boosts can't distort.", -lower)); }
    }

    /// The switch for the room correction and what it does to each speaker. True when something was changed.
    pub fn room_table(&mut self, ui: &mut Ui, c: &mut Chain, e: &Endpoint) -> bool {
        let p = self.pal.clone();
        let names: Vec<String> = e.channels.iter().map(|x| x.0.clone()).collect();
        let mut changed = false;
        ui.horizontal(|ui| {
            let mut on = c.room;
            if w::switch(ui, &p, &mut on, "Correct for where the speakers stand").changed() {
                c.room = on;
                for n in &names { c.spots.entry(n.clone()).or_insert_with(|| w::usual_place(n)); }
                changed = true;
            }
            w::label(ui, "Correct for where they stand", semi(13.5), p.text);
        });
        w::caption(ui, &p, "Drag each speaker to where it is. Nearer ones wait a moment and play softer, so all arrive together and equally loud.");
        let placed = c.placed(&names);
        let cell = |ui: &mut Ui, t: &str, f: FontId, col: Color32| { ui.add(Label::new(RichText::new(t).font(f).color(col)).wrap_mode(TextWrapMode::Extend)); };
        Grid::new(("room", &e.id)).num_columns(4).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            for t in ["", "Away", "Waits", "Level"] { cell(ui, t, semi(11.5), p.text2); }
            ui.end_row();
            for (i, n) in names.iter().enumerate() {
                let short = w::SPOTS.iter().find(|s| s.4 == n).map_or(n.as_str(), |s| s.3);
                cell(ui, short, body(12.5), p.text);
                cell(ui, &format!("{:.1} m", c.spots.get(n).copied().unwrap_or_else(|| w::usual_place(n)).distance()), body(12.5), p.text2);
                let (d, l) = placed.get(i).copied().unwrap_or_default();
                cell(ui, &if c.room { format!("{:.1} ms", d * 1000.0) } else { "–".into() }, body(12.5), p.text2);
                cell(ui, &if c.room { format!("{l:+.1} dB") } else { "–".into() }, body(12.5), p.text2);
                ui.end_row();
            }
        });
        if c.spots.iter().any(|(n, s)| *s != w::usual_place(n)) && w::button(ui, &p, "Usual places", Some("Restore"), false).clicked() {
            for n in &names { c.spots.insert(n.clone(), w::usual_place(n)); }
            changed = true;
        }
        changed
    }
}

/// A small upright fader for one band's gain.
fn fader(ui: &mut Ui, p: &Palette, v: &mut f32, col: Color32, height: f32) {
    let (rect, r) = ui.allocate_exact_size(vec2(36.0, height), Sense::click_and_drag());
    let line = Rect::from_center_size(rect.center(), vec2(4.0, height - 16.0));
    if let Some(m) = r.interact_pointer_pos() && (r.dragged() || r.clicked()) { *v = ((RANGE - (m.y - line.top()) / line.height() * 2.0 * RANGE).clamp(-RANGE, RANGE) * 10.0).round() / 10.0; }
    if r.double_clicked() { *v = 0.0; }
    let y = line.top() + line.height() * (RANGE - *v) / (2.0 * RANGE);
    let q = ui.painter();
    for k in 0..=8 { let ty = line.top() + line.height() * k as f32 / 8.0; q.hline(rect.left() + 6.0..=rect.left() + 11.0, ty, Stroke::new(1.0, p.grid)); q.hline(rect.right() - 11.0..=rect.right() - 6.0, ty, Stroke::new(1.0, p.grid)); }
    q.rect_filled(line, 2.0, p.track);
    let mid = line.center().y;
    q.rect_filled(Rect::from_x_y_ranges(line.x_range(), y.min(mid)..=y.max(mid)), 2.0, if ui.is_enabled() { col } else { p.text3 });
    let cap = Rect::from_center_size(pos2(rect.center().x, y), vec2(28.0, 14.0));
    q.rect_filled(cap, 4.0, p.control);
    q.rect_stroke(cap, 4.0, Stroke::new(1.0, p.stroke), StrokeKind::Middle);
    q.hline(cap.left() + 5.0..=cap.right() - 5.0, y, Stroke::new(2.0, if ui.is_enabled() { col } else { p.text3 }));
    r.on_hover_cursor(CursorIcon::ResizeVertical).on_hover_text("Drag for the level. Double-click for 0 dB.");
}

/// A small knob for a band's width (Q), on a log scale from 0.1 to 10.
fn knob(ui: &mut Ui, p: &Palette, q: &mut f32, col: Color32) {
    let (rect, r) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::drag());
    if r.dragged() { *q = (*q * (1.0 - r.drag_delta().y / 150.0)).clamp(0.1, 10.0); }
    let t = ((*q / 0.1).ln() / 100f32.ln()).clamp(0.0, 1.0);
    let (c, rad) = (rect.center(), 17.0);
    let ang = |t: f32| std::f32::consts::PI * (0.75 + 1.5 * t);
    let arc = |a: f32, b: f32| (0..=24).map(|k| { let x = ang(a + (b - a) * k as f32 / 24.0); c + vec2(x.cos(), x.sin()) * rad }).collect::<Vec<_>>();
    let s = ui.painter();
    s.line(arc(0.0, 1.0), Stroke::new(4.0, p.track));
    s.line(arc(0.0, t), Stroke::new(4.0, col));
    s.circle_filled(c, 11.0, p.control);
    let a = ang(t);
    s.line_segment([c + vec2(a.cos(), a.sin()) * 3.0, c + vec2(a.cos(), a.sin()) * 10.0], Stroke::new(2.0, p.text));
    r.on_hover_cursor(CursorIcon::ResizeVertical).on_hover_text("Width (Q): drag up for narrower, down for wider");
}
