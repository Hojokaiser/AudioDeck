//! Virtual 7.1: eight speakers around you, heard through any headphones. engine.rs is the sound, block.rs what you see, and
//! surround.json what can change without a new AudioDeck.

mod block;
mod engine;
#[cfg(target_os = "linux")]
pub use engine::module;
#[cfg(windows)]
pub use engine::{FOLDER, commands, files};
#[cfg_attr(windows, allow(unused_imports))]
pub use engine::node_of;

use super::Data;
use crate::effects::Spot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The speakers in the order they are sent.
pub const SPEAKERS: [(&str, &str); 8] = [("Front left", "FL"), ("Front right", "FR"), ("Centre", "FC"), ("Subwoofer", "LFE"), ("Rear left", "RL"), ("Rear right", "RR"), ("Side left", "SL"), ("Side right", "SR")];

/// What the user set for one pair of headphones. Speakers without a place stand where the component puts them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup { pub on: bool, pub spots: BTreeMap<String, Spot> }
impl Setup {
    pub fn places(&self) -> BTreeMap<String, Spot> { let mut p = data().places(); p.extend(self.spots.iter().map(|(k, v)| (k.clone(), *v))); p }
}

#[derive(Debug, Deserialize)]
pub struct Surround { places: BTreeMap<String, [f32; 2]>, gain: f32, subwoofer: f32, rate: u32, samples: usize, responses: String }
impl Surround {
    fn places(&self) -> BTreeMap<String, Spot> { self.places.iter().map(|(k, v)| (k.clone(), Spot { x: v[0], y: v[1] })).collect() }
}
static DATA: Data<Surround> = Data::new("surround");
pub fn data() -> std::sync::Arc<Surround> { DATA.get() }
pub fn forget() { DATA.forget(); }

pub fn check(text: &str) -> Result<(), String> {
    let s: Surround = super::parse(text)?;
    if SPEAKERS.iter().any(|x| s.places.get(x.0).is_none_or(|p| p.iter().any(|v| !(-3.4..=3.4).contains(v)))) { return Err("a speaker has no place, or stands outside the room".into()); }
    if !(0.05..=1.0).contains(&s.gain) || !(0.0..=1.0).contains(&s.subwoofer) || !(8000..=192000).contains(&s.rate) || !(16..=1024).contains(&s.samples) { return Err("a number is out of range".into()); }
    let n = engine::decode(&s.responses).ok_or("the measurements can't be read")?.len();
    if n != engine::DIRECTIONS * 2 * s.samples { return Err("the measurements are incomplete".into()); }
    Ok(())
}
