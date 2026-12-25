//! Colours: reading, turning and comparing them.

use eframe::egui::Color32;

pub fn parse_color(s: &str) -> Option<Color32> {
    let h = s.strip_prefix('#')?;
    if !h.is_ascii() { return None; }
    let n = u32::from_str_radix(h, 16).ok()?;
    let [x, r, g, b] = n.to_be_bytes();
    match h.len() { 6 => Some(Color32::from_rgb(r, g, b)), 8 => Some(Color32::from_rgba_unmultiplied(r, g, b, x)), _ => None }
}

/// Hue, saturation and value, each 0–1.
pub fn hsv(c: Color32) -> [f32; 3] {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|x| x as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d <= 0.0 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h / 6.0, if hi > 0.0 { d / hi } else { 0.0 }, hi]
}
pub fn rgb([h, s, v]: [f32; 3]) -> Color32 {
    let f = |n: f32| { let k = (n + h.rem_euclid(1.0) * 6.0) % 6.0; ((v - v * s.clamp(0.0, 1.0) * k.min(4.0 - k).clamp(0.0, 1.0)).clamp(0.0, 1.0) * 255.0).round() as u8 };
    Color32::from_rgb(f(5.0), f(3.0), f(1.0))
}
/// How bright a colour looks, 0–1.
fn light(c: Color32) -> f32 { let l = |x: u8| { let x = x as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }; 0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b()) }
pub fn contrast(a: Color32, b: Color32) -> f32 { let (a, b) = (light(a), light(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
/// The strongest form of a colour, to paint grey art with.
pub fn vivid(c: Color32) -> Color32 { let [h, s, _] = hsv(c); rgb([h, s, 1.0]) }
pub fn hex(c: Color32) -> String { format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()) }
