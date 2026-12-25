//! The equalizer. How it sounds is in band.rs and the sound engine; how it looks is in the other files; what can change
//! without a new AudioDeck (presets, colours) is in equalizer.json.

pub mod band;
mod block;
mod expert;
pub mod graph;

use super::Data;
use band::Band;
use eframe::egui::Color32;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Preset { pub name: String, pub bands: [f32; 10] }

/// Where the bands' colours start on the colour wheel, and how far around it they go (0–1).
#[derive(Debug, Clone, Deserialize)]
pub struct Colors { pub from: f32, pub span: f32, pub strength: f32, pub brightness: f32 }

#[derive(Debug, Clone, Deserialize)]
pub struct Equalizer {
    /// How far the ten bands of Basic go up and down, in dB.
    pub range: f64,
    pub colors: Colors,
    pub presets: Vec<Preset>,
}
static DATA: Data<Equalizer> = Data::new("equalizer");
pub fn data() -> std::sync::Arc<Equalizer> { DATA.get() }
pub fn forget() { DATA.forget(); }

pub fn check(text: &str) -> Result<(), String> {
    let e: Equalizer = super::parse(text)?;
    if !(3.0..=24.0).contains(&e.range) { return Err("range must be 3 to 24 dB".into()); }
    if e.presets.is_empty() { return Err("no presets".into()); }
    match e.presets.iter().find(|p| p.name.trim().is_empty() || p.bands.iter().any(|b| b.abs() as f64 > e.range)) { Some(p) => Err(format!("preset \"{}\" has no name or goes too far", p.name)), None => Ok(()) }
}

/// A colour of its own for every band, around the colour wheel like the bands' frequencies.
pub fn band_color(i: usize, n: usize) -> Color32 {
    let c = &data().colors;
    let h = c.from + c.span * i as f32 / n.max(2).saturating_sub(1) as f32;
    let f = |k: f32| { let k = (k + h * 6.0).rem_euclid(6.0); ((1.0 - c.strength.clamp(0.0, 1.0) * k.min(4.0 - k).clamp(0.0, 1.0)) * c.brightness.clamp(0.0, 1.0) * 255.0) as u8 };
    Color32::from_rgb(f(5.0), f(3.0), f(1.0))
}
/// The colour of the band that shapes a frequency most; where no band changes anything (a flat equalizer), the band
/// nearest to it, so the sound always shows in the colours of the bands that would move it.
pub fn tint(bands: &[Band], f: f32) -> Option<Color32> {
    let shaping = bands.iter().enumerate().filter(|(_, b)| b.on).map(|(i, b)| (i, b.response(f).abs())).filter(|x| x.1 > 0.4).max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
    let nearest = || bands.iter().enumerate().filter(|(_, b)| b.freq > 0.0).min_by(|a, b| (f / a.1.freq).log2().abs().total_cmp(&(f / b.1.freq).log2().abs())).map(|x| x.0);
    shaping.or_else(nearest).map(|i| band_color(i, bands.len()))
}
