//! The graph with a fixed number of bands, and the live sound drawn behind every equalizer.

use super::{band::Band, band_color, tint};
use crate::ui::theme::{Palette, body, semi};
use crate::ui::widgets::assist;
use eframe::egui::*;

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

/// The equalizer with what plays drawn behind it: one draggable point for each band. Returns the band that changed. The bands are taken to be octaves from 31 Hz, as the usual ten are.
#[allow(clippy::too_many_arguments)]
pub fn basic(ui: &mut Ui, p: &Palette, height: f32, gains: &mut [f64], labels: &[String], range: f64, active: bool, live: &[f32]) -> Option<usize> {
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
    let shaped: Vec<Band> = (0..n).map(|i| Band { freq: 31.25 * 2f32.powi(i as i32), gain: gains[i] as f32, q: 1.41, ..Default::default() }).collect();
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
    let bands: Vec<Band> = (0..n).map(|i| Band { freq: 31.25 * 2f32.powi(i as i32), gain: gains[i] as f32, q: 1.41, ..Default::default() }).collect();
    let o = if active { 1.0 } else { 0.35 };
    let steps = 220;
    let xs: Vec<f32> = (0..=steps).map(|k| plot.left() + plot.width() * k as f32 / steps as f32).collect();
    let zero = y(0.0);
    for (i, b) in bands.iter().enumerate() {
        if b.gain == 0.0 { continue; }
        let col = band_color(i, n);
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
        let col = band_color(i, n);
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
