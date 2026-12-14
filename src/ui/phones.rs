//! Pictures of what the listener wears: over-ear headphones, a headset with a microphone arm, or earbuds (drawn in code).
//! They carry no brand, and their trim follows the edition of the device.

use super::theme::{Images, Palette, semi};
use eframe::egui::epaint::{PathShape, PathStroke};
use eframe::egui::*;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phones { OverEar, Headset, InEar }
impl Phones {
    pub const ALL: [Phones; 3] = [Phones::OverEar, Phones::Headset, Phones::InEar];
    pub fn id(self) -> &'static str { match self { Phones::OverEar => "over-ear", Phones::Headset => "headset", Phones::InEar => "in-ear" } }
    pub fn name(self) -> &'static str { match self { Phones::OverEar => "Over-ear", Phones::Headset => "Headset", Phones::InEar => "In-ear" } }
    /// Where the user's own picture is remembered.
    pub fn picture_key(self) -> &'static str { match self { Phones::OverEar => "overEarImage", Phones::Headset => "headsetImage", Phones::InEar => "inEarImage" } }
}

/// Trim of the drawings, unless the device comes in an edition with another colour.
pub const GOLD: Color32 = Color32::from_rgb(0xC9, 0xA2, 0x4B);

type Stops<'a> = &'a [(u32, f32)];
fn c(rgb: u32) -> Color32 { Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8) }
fn shade(x: Color32, f: f32) -> Color32 { let k = |v: u8| (v as f32 * f).clamp(0.0, 255.0) as u8; Color32::from_rgb(k(x.r()), k(x.g()), k(x.b())) }
fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }
fn ramp(stops: &[(Color32, f32)], t: f32) -> Color32 {
    let i = stops.iter().position(|s| s.1 >= t).unwrap_or(stops.len() - 1);
    if i == 0 { return stops[0].0; }
    let (a, b) = (stops[i - 1], stops[i]);
    mix(a.0, b.0, (t - a.1) / (b.1 - a.1).max(0.001))
}
fn greys(s: Stops, t: f32) -> Color32 { ramp(&s.iter().map(|x| (c(x.0), x.1)).collect::<Vec<_>>(), t) }
/// Polished metal: dark edge, bright sheen, dark edge. `t` runs from one corner to the other.
fn metal(trim: Color32, t: f32) -> Color32 { ramp(&[(shade(trim, 0.72), 0.0), (mix(trim, Color32::WHITE, 0.45), 0.48), (trim, 0.6), (shade(trim, 0.62), 1.0)], t) }

const DARK: Stops = &[(0x3A3D44, 0.0), (0x121315, 1.0)];
const SUEDE: Stops = &[(0x2A2B30, 0.0), (0x17181B, 1.0)];

/// Painter with its own coordinates: origin, scale and tilt.
struct Art<'a> { q: &'a Painter, o: Pos2, k: f32, turn: emath::Rot2 }
impl Art<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 { self.o + self.turn * vec2(x, y) * self.k }
    /// The same drawing area, moved and tilted.
    fn tilted(&self, x: f32, y: f32, angle: f32) -> Art<'_> { Art { q: self.q, o: self.at(x, y), k: self.k, turn: emath::Rot2::from_angle(angle) } }
    /// Filled ellipse; the colour is chosen from the position inside its box (0–1 each way). Soft edge.
    fn ell(&self, x: f32, y: f32, rx: f32, ry: f32, f: impl Fn(f32, f32) -> Color32) {
        const N: u32 = 72;
        const R: u32 = 10;
        let mut m = Mesh::default();
        let soft = 0.6 / self.k;
        m.colored_vertex(self.at(x, y), f(0.5, 0.5));
        for r in 1..=R + 1 {
            let last = r == R + 1;
            let t = r.min(R) as f32 / R as f32;
            let grow = if last { soft } else if r == R { -soft } else { 0.0 };
            for i in 0..N {
                let (s, co) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
                let col = f(0.5 + co * t * 0.5, 0.5 + s * t * 0.5);
                m.colored_vertex(self.at(x + co * (rx * t + grow), y + s * (ry * t + grow)), if last { Color32::TRANSPARENT } else { col });
                let (a, b) = (1 + (r - 1) * N + i, 1 + (r - 1) * N + (i + 1) % N);
                if r == 1 { m.add_triangle(0, a, b); } else { m.add_triangle(a, b, a - N); m.add_triangle(b, b - N, a - N); }
            }
        }
        self.q.add(Shape::mesh(m));
    }
    fn flat(&self, x: f32, y: f32, rx: f32, ry: f32, col: Color32) { self.ell(x, y, rx, ry, |_, _| col); }
    /// Fades out from the middle: shadows and sheen.
    fn glow(&self, x: f32, y: f32, rx: f32, ry: f32, col: Color32) { self.ell(x, y, rx, ry, |u, v| { let d = vec2(u - 0.5, v - 0.5).length() * 2.0; col.gamma_multiply((1.0 - d).clamp(0.0, 1.0)) }); }
    fn ring(&self, x: f32, y: f32, rx: f32, ry: f32) -> Vec<Pos2> { (0..=72).map(|i| { let (s, co) = (i as f32 / 72.0 * std::f32::consts::TAU).sin_cos(); self.at(x + co * rx, y + s * ry) }).collect() }
    fn outline(&self, x: f32, y: f32, rx: f32, ry: f32, w: f32, col: Color32) { self.q.add(Shape::closed_line(self.ring(x, y, rx, ry), Stroke::new(w * self.k, col))); }
    fn stitch(&self, pts: &[Pos2], col: Color32) { self.q.extend(Shape::dashed_line(pts, Stroke::new(1.1 * self.k, col), 2.6 * self.k, 2.6 * self.k)); }
    fn dots(&self, pts: &[Pos2]) { self.q.extend(Shape::dotted_line(pts, Color32::from_white_alpha(30), 4.6 * self.k, 0.7 * self.k)); }
    /// Rounded box (left, top, width, height), coloured like `ell`.
    fn slab(&self, x: f32, y: f32, w: f32, h: f32, r: f32, f: impl Fn(f32, f32) -> Color32) {
        let mut m = Mesh::default();
        let (nx, ny) = (14u32, 10u32);
        let r = r.min(w / 2.0).min(h / 2.0);
        // denser columns where the corners bend
        let col = |i: u32| { let t = i as f32 / nx as f32; w * (0.5 - 0.5 * (t * std::f32::consts::PI).cos()) };
        let inset = |px: f32| { let d = (r - px.min(w - px)).max(0.0); r - (r * r - d * d).max(0.0).sqrt() };
        for i in 0..=nx { let px = col(i); let k = inset(px); for j in 0..=ny {
            let py = k + (h - 2.0 * k) * j as f32 / ny as f32;
            m.colored_vertex(self.at(x + px, y + py), f(px / w, py / h));
            if i > 0 && j > 0 { let n = ny + 1; let a = i * n + j; m.add_triangle(a, a - 1, a - n); m.add_triangle(a - 1, a - n - 1, a - n); }
        } }
        self.q.add(Shape::mesh(m));
        let edge: Vec<_> = (0..=nx).map(|i| (col(i), inset(col(i)))).chain((0..=nx).rev().map(|i| (col(i), h - inset(col(i))))).map(|(a, b)| self.at(x + a, y + b)).collect();
        self.q.add(Shape::closed_line(edge, Stroke::new(0.8, shade(f(0.0, 0.5), 0.9).gamma_multiply(0.7))));
    }
    /// Round-ended line whose colour follows its height (0 top – 1 bottom).
    fn tube(&self, pts: Vec<Pos2>, w: f32, f: impl Fn(f32) -> Color32 + Send + Sync + Clone + 'static) {
        let w = w * self.k;
        let (top, bottom) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        let (top, span) = (top - w / 2.0, (bottom - top + w).max(1.0));
        for e in [pts[0], *pts.last().unwrap()] { self.q.circle_filled(e, w / 2.0 - 0.3, f((e.y - top) / span)); }
        let g = f.clone();
        self.q.add(PathShape { points: pts, closed: false, fill: Color32::TRANSPARENT, stroke: PathStroke::new_uv(w, move |_, p| g((p.y - top) / span)) });
    }
    fn curve(&self, p: [(f32, f32); 4]) -> Vec<Pos2> {
        (0..=48).map(|i| { let t = i as f32 / 48.0; let u = 1.0 - t; let b = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            self.at((0..4).map(|j| p[j].0 * b[j]).sum(), (0..4).map(|j| p[j].1 * b[j]).sum()) }).collect()
    }
}

/// The over-ear pictures: with a microphone arm (headset) or without, in gold and in red.
/// Any other trim colour is painted over the red one.
fn picture(ctx: &Context, images: &mut Images, headset: bool, trim: Color32) -> Option<TextureHandle> {
    let red = trim.r() as i32 - trim.g().max(trim.b()) as i32 > 110;
    let gold = !red && near(trim, GOLD);
    let file: &[u8] = match (headset, gold) {
        (true, true) => include_bytes!("../../assets/phones/headset-gold.webp"), (true, false) => include_bytes!("../../assets/phones/headset-red.webp"),
        (false, true) => include_bytes!("../../assets/phones/over-ear-gold.webp"), (false, false) => include_bytes!("../../assets/phones/over-ear-red.webp"),
    };
    let key = if red { "red".into() } else if gold { "gold".into() } else { trim.to_hex() };
    images.built_in(ctx, &format!("phones {headset} {key}"), file, |px| if !red && !gold { for q in px.pixels_mut() { repaint(&mut q.0, trim); } })
}
fn near(a: Color32, b: Color32) -> bool { (0..3).all(|i| a[i].abs_diff(b[i]) < 12) }
/// Red becomes `trim`, as bright as it was; greys and the bluish leather stay.
fn repaint(q: &mut [u8; 4], trim: Color32) {
    let (r, other) = (q[0] as f32, q[1].max(q[2]) as f32);
    if r <= other { return; }
    let t = ((r - other) / r / 0.5).min(1.0);
    let shine = (other / r - 0.2).max(0.0); // pale red is a highlight
    for i in 0..3 { let to = (trim[i] as f32 * r / 215.0).min(255.0); q[i] = (q[i] as f32 * (1.0 - t) + (to + (255.0 - to) * shine) * t) as u8; }
}

fn in_ear(a: &Art, trim: Color32) {
    const BODY: Stops = &[(0x5B606C, 0.0), (0x30333B, 0.5), (0x15161A, 1.0)];
    for s in [-1.0f32, 1.0] {
        let (x, y) = (s * 70.0, -4.0);
        a.glow(x, y + 104.0, 46.0, 9.0, Color32::from_black_alpha(85));
        let b = a.tilted(x, y, s * -0.30);
        let inward = -s;
        b.slab(-11.0, 6.0, 22.0, 82.0, 11.0, |u, _| greys(&[(0x30333B, 0.0), (0x5B606C, 0.35), (0x15161A, 1.0)], u));
        b.slab(-11.0, 78.0, 22.0, 12.0, 6.0, |u, _| greys(&[(0x8C939E, 0.0), (0xE6E9EE, 0.45), (0x7A808A, 1.0)], u));
        b.slab(-4.0, 62.0, 8.0, 3.0, 1.5, |_, _| c(0x0E0F12));
        b.slab(-11.5, 22.0, 23.0, 4.0, 2.0, |u, _| metal(trim, u));
        // silicone tip and nozzle
        let tx = inward * 30.0;
        b.ell(tx, -6.0, 15.0, 18.0, |_, v| greys(&[(0x4A4E57, 0.0), (0x26282E, 0.55), (0x111214, 1.0)], v));
        b.glow(tx - 2.0, -14.0, 8.0, 5.0, Color32::from_white_alpha(80));
        b.ell(tx + inward * 6.0, -6.0, 4.5, 8.5, |u, v| metal(trim, (u + v) / 2.0));
        b.flat(tx + inward * 6.5, -6.0, 3.0, 6.5, c(0x0D0E10));
        // body with a brushed plate
        b.ell(0.0, 0.0, 30.0, 28.0, |u, v| greys(BODY, 0.2 * u + 0.8 * v));
        b.outline(0.0, 0.0, 30.0, 28.0, 1.0, c(0x62666F));
        let fx = -inward * 2.0;
        b.ell(fx, 1.0, 18.0, 17.0, |u, v| metal(trim, (u + v) / 2.0));
        b.flat(fx, 1.0, 15.5, 14.5, c(0x0D0E10));
        b.ell(fx, 1.0, 14.0, 13.0, |u, v| { let t = (v - 0.5).atan2(u - 0.5) / std::f32::consts::TAU + 0.5; mix(c(0xA4A9B0), Color32::WHITE, 0.5 + 0.5 * (t * 4.0 * std::f32::consts::TAU).sin()) });
        b.glow(-10.0, -17.0, 12.0, 7.0, Color32::from_white_alpha(70));
    }
}

/// The picture on its glowing "sound field". Returns 0 or 1 when the left or right side was clicked.
/// `playing`: the side that is sounding now.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, p: &Palette, images: &mut Images, width: f32, kind: Phones, own: Option<&PathBuf>, surround: bool, trim: Color32, playing: Option<usize>) -> Option<usize> {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 360.0), Sense::click());
    let q = ui.painter_at(rect);
    let mid = rect.center() - vec2(0.0, 4.0);
    let field = Art { q: &q, o: mid, k: (rect.width() * 0.9).min(rect.height() * 0.92), turn: emath::Rot2::IDENTITY };
    field.glow(0.0, 0.0, 0.42, 0.36, p.a.gamma_multiply(0.4));
    for i in 1..=3 { q.add(epaint::EllipseShape::stroke(mid, vec2(0.16, 0.135) * field.k * i as f32, Stroke::new(if i == 3 { 1.6 } else { 1.0 }, p.a.gamma_multiply(0.4 - i as f32 * 0.1)))); }
    if surround { for (x, y) in [(-0.38, -0.26), (0.38, -0.26), (0.0, -0.16), (-0.42, 0.24), (0.42, 0.24)] {
        let (at, st) = (field.at(x, y), Stroke::new(1.3, p.a.gamma_multiply(0.5)));
        let b = Rect::from_center_size(at, vec2(24.0, 32.0));
        q.rect_filled(b, 6.0, p.a.gamma_multiply(0.07));
        q.extend(Shape::dashed_line(&[b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()], st, 4.0, 4.0));
        q.circle_stroke(at + vec2(0.0, 4.0), 5.5, st);
    } }
    if let Some(side) = playing { for i in 1..=3 { q.circle_stroke(mid + vec2(if side == 0 { -68.0 } else { 68.0 }, 56.0), 62.0 + 16.0 * i as f32, Stroke::new(2.0, p.a.gamma_multiply(0.75 - i as f32 * 0.2))); } }
    let mine = own.and_then(|f| images.get(ui.ctx(), f));
    let label = |x: f32, y: f32| for (t, s) in [("L", -1.0), ("R", 1.0)] { q.text(mid + vec2(s * x, y), Align2::CENTER_CENTER, t, semi(12.0), p.text3); };
    if let Some(t) = mine.clone().or_else(|| if kind == Phones::InEar { None } else { picture(ui.ctx(), images, kind == Phones::Headset, trim) }) {
        let s = t.resolution_vec2();
        let k = (rect.width() * 0.62 / s.x).min((rect.height() - 40.0) / s.y);
        field.glow(0.0, (s.y * k / 2.0 + 6.0) / field.k, s.x * k * 0.45 / field.k, 10.0 / field.k, Color32::from_black_alpha(80));
        q.image(t.id(), Rect::from_center_size(mid + vec2(0.0, 4.0), s * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        if mine.is_none() { label(s.x * k / 2.0 + 16.0, 134.0); }
    } else {
        let a = Art { q: &q, o: mid + vec2(0.0, 4.0), k: (rect.width() / 330.0).min(1.0), turn: emath::Rot2::IDENTITY };
        in_ear(&a, trim);
        label(64.0 * a.k, 120.0);
    }
    let hit = r.interact_pointer_pos().or(r.hover_pos()).filter(|m| m.distance(mid) < 190.0).map(|m| (m.x > mid.x) as usize);
    let clicked = r.clicked();
    if hit.is_some() { r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_at_pointer("Click a side to test it"); }
    hit.filter(|_| clicked)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_trim_changes_colour() {
        let blue = Color32::from_rgb(40, 90, 220);
        let paint = |mut q: [u8; 4]| { repaint(&mut q, blue); q };
        assert_eq!(paint([40, 46, 58, 255]), [40, 46, 58, 255]); // leather
        assert_eq!(paint([200, 200, 200, 255]), [200, 200, 200, 255]); // steel
        let [r, g, b, a] = paint([215, 30, 40, 128]);
        assert!(b > 200 && r < 60 && g < 110 && a == 128);
    }
    #[test]
    fn pictures_open() {
        for f in [&include_bytes!("../../assets/phones/headset-gold.webp")[..], include_bytes!("../../assets/phones/headset-red.webp"), include_bytes!("../../assets/phones/over-ear-gold.webp"), include_bytes!("../../assets/phones/over-ear-red.webp")] {
            assert!(image::load_from_memory(f).unwrap().to_rgba8().get_pixel(0, 0)[3] == 0);
        }
    }
}
