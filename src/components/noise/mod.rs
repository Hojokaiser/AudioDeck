//! Noise cancellation, noise gate and rumble filter. engine.rs is the sound, block.rs what you see, and noise.json what can
//! change without a new AudioDeck.

mod block;
mod engine;
pub use engine::{available, cancel_node, gate_node};

use super::Data;
use crate::ui::widgets::Range;
use serde::Deserialize;

/// Where a slider starts when it is switched on, and how far it goes.
#[derive(Debug, Clone, Deserialize)]
pub struct Level { pub start: f32, pub min: f64, pub max: f64, pub step: f64 }
impl Level { pub fn range(&self) -> Range { Range { min: self.min, max: self.max, step: self.step } } }

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Noise {
    /// In percent, Hz and dB.
    pub cancel: Level, pub rumble: Level, pub gate: Level,
    /// The gate closes at this part of the level it opens at, so it doesn't flutter.
    pub gate_closes_at: f32,
    /// In seconds.
    pub gate_attack: f32, pub gate_hold: f32, pub gate_release: f32,
}
static DATA: Data<Noise> = Data::new("noise");
pub fn data() -> std::sync::Arc<Noise> { DATA.get() }
pub fn forget() { DATA.forget(); }

pub fn check(text: &str) -> Result<(), String> {
    let n: Noise = super::parse(text)?;
    for (name, l, min, max) in [("cancel", &n.cancel, 1.0, 100.0), ("rumble", &n.rumble, 20.0, 500.0), ("gate", &n.gate, -89.0, 0.0)] {
        if !(min <= l.min && l.min <= l.start as f64 && l.start as f64 <= l.max && l.max <= max && l.step > 0.0) { return Err(format!("the levels of \"{name}\" don't fit together")); }
    }
    if !(0.1..=1.0).contains(&n.gate_closes_at) || [n.gate_attack, n.gate_hold, n.gate_release].iter().any(|t| !(0.0..=2.0).contains(t)) { return Err("the times of the gate are out of range".into()); }
    Ok(())
}
