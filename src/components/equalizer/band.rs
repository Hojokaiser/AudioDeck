//! One band: its shape, and what it does to the sound. The sound engine (effects.rs) and the graphs both use it.

use serde::{Deserialize, Serialize};

pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

/// The shape of one equalizer band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filter { #[default] Peak, LowShelf, HighShelf, LowPass, HighPass, Notch, BandPass }
impl Filter {
    pub const ALL: [Filter; 7] = [Filter::Peak, Filter::LowShelf, Filter::HighShelf, Filter::LowPass, Filter::HighPass, Filter::Notch, Filter::BandPass];
    pub fn name(self) -> &'static str {
        match self { Filter::Peak => "Bell", Filter::LowShelf => "Low shelf", Filter::HighShelf => "High shelf", Filter::LowPass => "Low pass", Filter::HighPass => "High pass", Filter::Notch => "Notch", Filter::BandPass => "Band pass" }
    }
    pub fn pipewire(self) -> &'static str {
        match self { Filter::Peak => "bq_peaking", Filter::LowShelf => "bq_lowshelf", Filter::HighShelf => "bq_highshelf", Filter::LowPass => "bq_lowpass", Filter::HighPass => "bq_highpass", Filter::Notch => "bq_notch", Filter::BandPass => "bq_bandpass" }
    }
    pub fn apo(self) -> &'static str { match self { Filter::Peak => "PK", Filter::LowShelf => "LSC", Filter::HighShelf => "HSC", Filter::LowPass => "LPQ", Filter::HighPass => "HPQ", Filter::Notch => "NO", Filter::BandPass => "BP" } }
    /// Whether the band has a gain: the others only cut.
    pub fn gain(self) -> bool { matches!(self, Filter::Peak | Filter::LowShelf | Filter::HighShelf) }
}

/// One band of the expert equalizer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Band { pub on: bool, pub filter: Filter, pub freq: f32, pub gain: f32, pub q: f32 }
impl Default for Band { fn default() -> Self { Band { on: true, filter: Filter::Peak, freq: 1000.0, gain: 0.0, q: 1.0 } } }
impl Band {
    /// What the band does at a frequency, in dB (the standard "cookbook" filters at 48 kHz, as PipeWire and Equalizer APO make them).
    pub fn response(&self, f: f32) -> f32 {
        if !self.on { return 0.0; }
        let rate = 48000.0f64;
        let w0 = 2.0 * std::f64::consts::PI * (self.freq as f64).clamp(10.0, 23000.0) / rate;
        let (cs, sn) = (w0.cos(), w0.sin());
        let alpha = sn / (2.0 * (self.q as f64).max(0.05));
        let a = 10f64.powf(self.gain as f64 / 40.0);
        let sa = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match self.filter {
            Filter::Peak => (1.0 + alpha * a, -2.0 * cs, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cs, 1.0 - alpha / a),
            Filter::LowShelf => (a * ((a + 1.0) - (a - 1.0) * cs + sa), 2.0 * a * ((a - 1.0) - (a + 1.0) * cs), a * ((a + 1.0) - (a - 1.0) * cs - sa), (a + 1.0) + (a - 1.0) * cs + sa, -2.0 * ((a - 1.0) + (a + 1.0) * cs), (a + 1.0) + (a - 1.0) * cs - sa),
            Filter::HighShelf => (a * ((a + 1.0) + (a - 1.0) * cs + sa), -2.0 * a * ((a - 1.0) + (a + 1.0) * cs), a * ((a + 1.0) + (a - 1.0) * cs - sa), (a + 1.0) - (a - 1.0) * cs + sa, 2.0 * ((a - 1.0) - (a + 1.0) * cs), (a + 1.0) - (a - 1.0) * cs - sa),
            Filter::LowPass => ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
            Filter::HighPass => ((1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
            Filter::Notch => (1.0, -2.0 * cs, 1.0, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
            Filter::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cs, 1.0 - alpha),
        };
        let w = 2.0 * std::f64::consts::PI * f as f64 / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let num = (b0 + b1 * c1 + b2 * c2).powi(2) + (b1 * s1 + b2 * s2).powi(2);
        let den = (a0 + a1 * c1 + a2 * c2).powi(2) + (a1 * s1 + a2 * s2).powi(2);
        (10.0 * (num / den).max(1e-12).log10()) as f32
    }
}
