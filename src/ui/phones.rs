//! Drawings of what the listener wears: open over-ear headphones, a closed headset with a microphone arm, or earbuds.
//! Drawn in code so one picture suits every brand, follows the theme and stays sharp at any size.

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
/// `m` is -1 for the mirrored half.
struct Art<'a> { q: &'a Painter, o: Pos2, k: f32, turn: emath::Rot2, m: f32 }
impl Art<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 { let v = self.turn * vec2(x, y) * self.k; self.o + vec2(v.x * self.m, v.y) }
    /// The same drawing area, moved and tilted.
    fn tilted(&self, x: f32, y: f32, angle: f32) -> Art<'_> { Art { q: self.q, o: self.at(x, y), k: self.k, turn: emath::Rot2::from_angle(angle), m: self.m } }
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

/// Front view of closed over-ear headphones, on a 800 × 800 sheet with the middle at 0, 0.
/// Dark leather, steel clips and forks; the lines on the band, the cup ring and the rim take the trim colour.
fn over_ear(a: &Art, trim: Color32, headset: bool) {
    const LEATHER: Stops = &[(0x4A4F5C, 0.0), (0x2B2E39, 0.22), (0x22252E, 0.6), (0x14161C, 1.0)];
    const STEEL: Stops = &[(0x8B909A, 0.0), (0xF1F3F6, 0.35), (0xB4B9C2, 0.6), (0x747A85, 1.0)];
    a.glow(0.0, 312.0, 250.0, 24.0, Color32::from_black_alpha(95));

    // ---- headband: a bent strip; `f` runs from its outer edge (0) to its inner edge (1), `t` from the left end to the right
    let arc = |f: f32, t: f32| { let (s, co) = (t * std::f32::consts::PI).sin_cos(); a.at(-co * (255.0 - 48.0 * f), -35.0 - s * (260.0 - 62.0 * f)) };
    let strip = |t0: f32, t1: f32, f0: f32, f1: f32, bulge: f32, col: &dyn Fn(f32, f32) -> Color32| {
        let (nt, nf) = (60u32, 12u32);
        let mut m = Mesh::default();
        for i in 0..=nt { let u = i as f32 / nt as f32; for j in 0..=nf {
            let v = j as f32 / nf as f32;
            let f1 = f1 + bulge * (u * std::f32::consts::PI).sin().max(0.0).sqrt();
            m.colored_vertex(arc(f0 + (f1 - f0) * v, t0 + (t1 - t0) * u), col(u, v));
            if i > 0 && j > 0 { let n = nf + 1; let k = i * n + j; m.add_triangle(k, k - 1, k - n); m.add_triangle(k - 1, k - n - 1, k - n); }
        } }
        a.q.add(Shape::mesh(m));
        // soft edges
        for f in [f0, f1] { let e: Vec<_> = (0..=nt).map(|i| { let u = i as f32 / nt as f32; arc(f + if f == f1 { bulge * (u * std::f32::consts::PI).sin().max(0.0).sqrt() } else { 0.0 }, t0 + (t1 - t0) * u) }).collect(); a.q.add(Shape::line(e, Stroke::new(1.2, col(0.5, if f == f0 { 0.0 } else { 1.0 })))); }
    };
    let line = |t0: f32, t1: f32, f: f32, w: f32, col: Color32| { a.q.add(Shape::line((0..=60).map(|i| arc(f, t0 + (t1 - t0) * i as f32 / 60.0)).collect(), Stroke::new(w * a.k, col))); };
    strip(0.0, 1.0, 0.0, 1.0, 0.0, &|_, v| greys(LEATHER, v));
    // padding under the middle
    strip(0.255, 0.745, 0.30, 1.0, 0.22, &|u, v| mix(greys(&[(0x2B2E39, 0.0), (0x363A47, 0.35), (0x1A1C23, 1.0)], v), Color32::BLACK, 0.18 * ((u - 0.5).abs() * 2.0).powi(3)));
    let bright = mix(trim, Color32::WHITE, 0.35);
    line(0.0, 1.0, 0.13, 3.0, shade(trim, 0.8));
    for (t0, t1) in [(0.0, 0.195), (0.268, 0.732), (0.805, 1.0)] { line(t0, t1, 0.34, 5.0, trim); line(t0 + 0.02, t1 - 0.02, 0.33, 1.6, bright); }
    for t in [0.205, 0.735] {
        strip(t, t + 0.06, -0.03, 1.06, 0.0, &|u, v| mix(greys(STEEL, u), c(0x6B717C), (v - 0.5).abs() * 0.7));
    }

    for s in [1.0, -1.0] {
        let h = Art { q: a.q, o: a.o, k: a.k, turn: a.turn, m: s };
        let lerp = |x: f32, y: f32, t: f32| x + (y - x) * t;
        // ear pad: from the ring towards the head
        const N: usize = 22;
        for i in (0..=N).rev() {
            let t = i as f32 / N as f32;
            let k = h.tilted(lerp(-152.0, -98.0, t), lerp(148.0, 137.0, t), -0.27);
            let edge = 1.0 - 0.10 * t.powi(4);
            let light = if i == N { 0.75 } else { 0.8 + 0.45 * (t * std::f32::consts::PI).sin() };
            k.ell(0.0, 0.0, lerp(58.0, 64.0, t) * edge, lerp(146.0, 152.0, t) * edge, |_, v| shade(greys(&[(0x3C404C, 0.0), (0x262933, 0.35), (0x15171D, 1.0)], v), light));
        }
        // trim ring where pad and shell meet
        let ring = h.tilted(-156.0, 149.0, -0.27);
        ring.ell(0.0, 0.0, 61.0, 147.0, |_, v| ramp(&[(shade(trim, 0.75), 0.0), (trim, 0.25), (mix(trim, Color32::WHITE, 0.5), 0.45), (trim, 0.62), (shade(trim, 0.6), 1.0)], v));
        // shell: narrows towards the outer plate
        for i in 0..=N {
            let t = i as f32 / N as f32;
            let k = h.tilted(lerp(-164.0, -210.0, t), lerp(151.0, 177.0, t), lerp(-0.27, -0.37, t));
            let light = 0.8 + 0.35 * t;
            k.ell(0.0, 0.0, lerp(58.0, 47.0, t), lerp(144.0, 108.0, t), |_, v| shade(greys(&[(0x3A3E4A, 0.0), (0x22252E, 0.4), (0x121419, 1.0)], v), light));
        }
        // steel fork: down from the rod and around the shell
        let mut fork: Vec<Pos2> = (0..8).map(|i| h.at(-232.0, -8.0 + i as f32 * 6.0)).collect();
        fork.extend(h.curve([(-232.0, 40.0), (-230.0, 96.0), (-172.0, 66.0), (-160.0, 168.0)]));
        h.tube(fork.clone(), 27.0, |_| c(0x737985));
        h.tube(fork.clone(), 23.0, |t| greys(&[(0xA4AAB4, 0.0), (0xDCE0E6, 0.5), (0x9298A3, 1.0)], t));
        h.tube(fork[2..fork.len() - 3].iter().map(|p| *p - vec2(3.0 * s, 0.0) * h.k).collect(), 6.0, |_| Color32::from_white_alpha(70));
        h.slab(-257.0, -42.0, 51.0, 32.0, 9.0, |u, _| greys(LEATHER, u));
        // outer plate: dark lip, trim rim, brushed steel
        let d = h.tilted(-214.0, 179.0, -0.37);
        d.flat(0.0, 0.0, 49.0, 108.0, c(0x15171C));
        d.ell(-2.0, 0.0, 44.0, 102.0, |u, v| metal(trim, (u + v) / 2.0));
        d.flat(-3.0, 0.0, 35.5, 91.0, shade(trim, 0.4));
        d.ell(-3.0, 0.0, 33.5, 88.0, |u, v| { let t = (v - 0.5).atan2(u - 0.5) / std::f32::consts::TAU + 0.5; mix(c(0x8F95A0), c(0xF7F8FA), 0.5 + 0.5 * (t * 4.0 * std::f32::consts::TAU + 0.8).sin()) });
        d.glow(-10.0, -34.0, 20.0, 40.0, Color32::from_white_alpha(90));
    }

    if headset {
        // microphone arm from the left cup towards the mouth
        let (x, y) = (-196.0, 238.0);
        let arm = a.curve([(x, y), (x + 10.0, y + 88.0), (x + 90.0, y + 112.0), (x + 168.0, y + 92.0)]);
        a.tube(arm.clone(), 15.0, |t| greys(&[(0x4A4E57, 0.0), (0x1B1C20, 1.0)], t));
        a.tube(arm, 3.0, |_| Color32::from_white_alpha(45));
        a.ell(x, y, 20.0, 22.0, |_, v| greys(DARK, v));
        a.outline(x, y, 13.0, 15.0, 3.0, trim);
        let tip = a.tilted(x + 184.0, y + 86.0, -0.3);
        tip.ell(0.0, 0.0, 36.0, 22.0, |_, v| greys(&[(0x4A4E57, 0.0), (0x15161A, 1.0)], v));
        for i in 0..6 { for j in 0..3 { a.q.circle_filled(tip.at(-20.0 + i as f32 * 8.0, -8.0 + j as f32 * 8.0), 1.9 * a.k, Color32::from_white_alpha(50)); } }
        tip.outline(0.0, 0.0, 36.0, 22.0, 2.6, trim.gamma_multiply(0.8));
    }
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
    let field = Art { q: &q, o: mid, k: (rect.width() * 0.9).min(rect.height() * 0.92), turn: emath::Rot2::IDENTITY, m: 1.0 };
    field.glow(0.0, 0.0, 0.42, 0.36, p.a.gamma_multiply(0.4));
    for i in 1..=3 { q.add(epaint::EllipseShape::stroke(mid, vec2(0.16, 0.135) * field.k * i as f32, Stroke::new(if i == 3 { 1.6 } else { 1.0 }, p.a.gamma_multiply(0.4 - i as f32 * 0.1)))); }
    if surround { for (x, y) in [(-0.38, -0.26), (0.38, -0.26), (0.0, -0.40), (-0.42, 0.24), (0.42, 0.24)] {
        let (at, st) = (field.at(x, y), Stroke::new(1.3, p.a.gamma_multiply(0.5)));
        let b = Rect::from_center_size(at, vec2(24.0, 32.0));
        q.rect_filled(b, 6.0, p.a.gamma_multiply(0.07));
        q.extend(Shape::dashed_line(&[b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()], st, 4.0, 4.0));
        q.circle_stroke(at + vec2(0.0, 4.0), 5.5, st);
    } }
    if let Some(side) = playing { for i in 1..=3 { q.circle_stroke(mid + vec2(if side == 0 { -70.0 } else { 70.0 }, 40.0), 62.0 + 16.0 * i as f32, Stroke::new(2.0, p.a.gamma_multiply(0.75 - i as f32 * 0.2))); } }
    if let Some(t) = own.and_then(|f| images.get(ui.ctx(), f)) {
        let s = t.resolution_vec2();
        let k = (rect.width() * 0.62 / s.x).min((rect.height() - 40.0) / s.y);
        field.glow(0.0, (s.y * k / 2.0 + 6.0) / field.k, s.x * k * 0.45 / field.k, 10.0 / field.k, Color32::from_black_alpha(80));
        q.image(t.id(), Rect::from_center_size(mid + vec2(0.0, 4.0), s * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        let a = Art { q: &q, o: mid + vec2(0.0, 4.0), k: (rect.width() / 330.0).min(1.0), turn: emath::Rot2::IDENTITY, m: 1.0 };
        let big = Art { q: &q, o: mid + vec2(0.0, 4.0), k: (rect.width() / 640.0).min(0.48), turn: emath::Rot2::IDENTITY, m: 1.0 };
        match kind { Phones::InEar => in_ear(&a, trim), k => over_ear(&big, trim, k == Phones::Headset) }
        for (t, s) in [("L", -1.0), ("R", 1.0)] {
            let at = if kind == Phones::InEar { a.at(s * 64.0, 116.0) } else { big.at(s * 290.0, 265.0) };
            q.text(at, Align2::CENTER_CENTER, t, semi(12.0), p.text3);
        }
    }
    let hit = r.interact_pointer_pos().or(r.hover_pos()).filter(|m| m.distance(mid) < 190.0).map(|m| (m.x > mid.x) as usize);
    let clicked = r.clicked();
    if hit.is_some() { r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_at_pointer("Click a side to test it"); }
    hit.filter(|_| clicked)
}
