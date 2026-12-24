//! Equalizer and clean-up effects for any card, also those without effects of their own.
//! Linux: a PipeWire filter placed in front of the card (WirePlumber "smart filter", so the card stays the
//! default device and keeps its own volume). Windows: Equalizer APO, if it is installed.

use crate::system::{Dir, Endpoint};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write;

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
    fn pipewire(self) -> &'static str {
        match self { Filter::Peak => "bq_peaking", Filter::LowShelf => "bq_lowshelf", Filter::HighShelf => "bq_highshelf", Filter::LowPass => "bq_lowpass", Filter::HighPass => "bq_highpass", Filter::Notch => "bq_notch", Filter::BandPass => "bq_bandpass" }
    }
    fn apo(self) -> &'static str { match self { Filter::Peak => "PK", Filter::LowShelf => "LSC", Filter::HighShelf => "HSC", Filter::LowPass => "LPQ", Filter::HighPass => "HPQ", Filter::Notch => "NO", Filter::BandPass => "BP" } }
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

/// Where a speaker stands, in metres from the listener: x to the right, y to the front.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Spot { pub x: f32, pub y: f32 }
impl Spot { pub fn distance(self) -> f32 { (self.x * self.x + self.y * self.y).sqrt().max(0.1) } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Chain {
    pub on: bool,
    pub bands: [f32; 10],
    /// The expert equalizer: any number of bands of any shape, used instead of `bands`.
    pub expert: bool,
    pub custom: Vec<Band>,
    /// Left and right get their own equalizer (like eqMac Pro): channels on the right use these, all others the ones above.
    pub split: bool,
    pub right_bands: [f32; 10],
    pub right_custom: Vec<Band>,
    /// The room: each speaker's place by channel name; nearer speakers are delayed and turned down, so all arrive at once and equally loud.
    pub room: bool,
    pub spots: BTreeMap<String, Spot>,
    /// Extra bass and clarity in dB (0 = off).
    pub bass: f32,
    pub treble: f32,
    pub preamp: f32,
    /// Microphones: cut rumble below this frequency (0 = off).
    pub low_cut: f32,
    /// Microphones: silence anything below this level in dB (-90 = off).
    pub gate: f32,
    /// Noise cancellation: how much of the noise around voices goes away, in percent (0 = off).
    pub noise: f32,
}
impl Default for Chain { fn default() -> Self { Chain { on: false, bands: [0.0; 10], expert: false, custom: vec![], split: false, right_bands: [0.0; 10], right_custom: vec![], room: false, spots: BTreeMap::new(), bass: 0.0, treble: 0.0, preamp: 0.0, low_cut: 0.0, gate: -90.0, noise: 0.0 } } }

impl Chain {
    /// Lower the signal by the largest boost, so effects can't distort.
    pub fn headroom(&self) -> f32 {
        let peak = |bands: &[f32; 10], custom: &[Band]| if self.expert { (0..60).map(|i| { let f = 20.0 * 1000f32.powf(i as f32 / 59.0); custom.iter().map(|b| b.response(f)).sum::<f32>() }).fold(0.0, f32::max) } else { bands.iter().copied().fold(0.0, f32::max) };
        let mut eq = peak(&self.bands, &self.custom);
        if self.split { eq = eq.max(peak(&self.right_bands, &self.right_custom)); }
        -(eq + self.bass.max(0.0).max(self.treble.max(0.0)))
    }
    /// Shows and edits the right side's equalizer in place of the left's (call again to swap back).
    pub fn swap_sides(&mut self) { std::mem::swap(&mut self.bands, &mut self.right_bands); std::mem::swap(&mut self.custom, &mut self.right_custom); }
    /// Whether a channel ("Front right") takes the right side's equalizer.
    fn on_right(&self, channel: &str) -> bool { self.split && channel.to_lowercase().contains("right") }
    fn gain(&self) -> f32 { self.preamp + self.headroom() }
    /// The expert equalizer's sum at a frequency, in dB.
    pub fn curve(&self, f: f32) -> f32 { self.custom.iter().map(|b| b.response(f)).sum() }
    /// The bands as the sound engine gets them: the ten fixed ones, or the expert ones that are on.
    fn filters(&self) -> Vec<Band> { self.filters_of(false) }
    fn filters_of(&self, right: bool) -> Vec<Band> {
        let (bands, custom) = if right && self.split { (self.right_bands, &self.right_custom) } else { (self.bands, &self.custom) };
        if self.expert { return custom.iter().filter(|b| b.on).copied().collect(); }
        BANDS.iter().zip(bands).map(|(f, g)| Band { on: true, filter: Filter::Peak, freq: *f, gain: g, q: 1.41 }).collect()
    }
    /// Delay in seconds and level in dB for each channel, from where its speaker stands.
    pub fn placed(&self, channels: &[String]) -> Vec<(f32, f32)> {
        if !self.room { return vec![(0.0, 0.0); channels.len()]; }
        let far = channels.iter().filter_map(|c| self.spots.get(c)).map(|s| s.distance()).fold(0.0, f32::max);
        channels.iter().map(|c| self.spots.get(c).map_or((0.0, 0.0), |s| ((far - s.distance()) / 343.0, 20.0 * (s.distance() / far).log10()))).collect()
    }
    /// What only a restart of the filters can change: the bands' shapes and number, and the room and noise cancellation on or off.
    pub fn shape(&self) -> (bool, Vec<Filter>, Vec<Filter>, bool, bool) { (self.expert, self.filters_of(false).iter().map(|b| b.filter).collect(), self.filters_of(true).iter().map(|b| b.filter).collect(), self.room, self.noise > 0.0) }
}

/// Chains by endpoint (see `key`).
pub type Chains = BTreeMap<String, Chain>;

/// The speaker mode is the last part of a PipeWire name ("….analog-stereo"); effects belong to the card, so leave it out.
pub fn key(e: &Endpoint) -> String {
    let base = if e.id.starts_with("alsa_") { e.id.rsplit_once('.').map_or(&*e.id, |x| x.0) } else { &e.id };
    base.to_string()
}

pub const PRESETS: &[(&str, [f32; 10])] = &[
    ("Flat", [0.0; 10]),
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 3.0, 4.5, 5.5]),
    ("Loudness", [5.0, 4.0, 1.5, 0.0, -1.0, -1.0, 0.0, 1.5, 3.5, 4.0]),
    ("Rock", [4.5, 3.5, 2.0, 0.0, -1.0, -0.5, 1.0, 2.5, 3.5, 3.5]),
    ("Electronic", [5.0, 4.5, 2.0, 0.0, -2.0, 1.0, 0.0, 1.5, 4.0, 4.5]),
    ("Jazz", [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.0, 2.5, 3.0]),
    ("Classical", [3.0, 2.5, 1.5, 1.0, -0.5, -0.5, 0.0, 1.5, 2.5, 3.0]),
    ("Voices", [-3.0, -2.5, -1.0, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.5]),
    ("Footsteps", [-4.0, -3.0, -1.0, 0.0, 1.0, 3.0, 5.0, 5.5, 4.0, 1.0]),
    ("Late night", [-4.0, -3.0, -1.0, 0.5, 2.0, 2.5, 2.0, 1.0, 0.0, -1.0]),
];

/// An equalizer for one app (Linux): a stand-in output, or input, that the app's sound goes through on its way to the
/// default device, so the device's own equalizer still follows. Its key is "app.out.<app>" or "app.in.<app>".
pub fn app_key(dir: Dir, name: &str) -> String { format!("app.{}.{name}", if dir == Dir::Out { "out" } else { "in" }) }
pub fn is_app(e: &Endpoint) -> bool { e.id.starts_with("app.") }
/// The stand-in for an app key, as if it were a stereo device.
pub fn app_endpoint(key: &str) -> Option<Endpoint> {
    let (d, name) = key.strip_prefix("app.")?.split_once('.')?;
    let dir = match d { "out" => Dir::Out, "in" => Dir::In, _ => return None };
    Some(Endpoint { id: key.into(), name: name.into(), card: String::new(), dir, channels: vec![("front-left".into(), 1.0), ("front-right".into(), 1.0)], muted: false, default: false,
        ports: vec![], port: String::new(), formats: vec![], format: String::new(), controls: vec![], layout: "[ FL FR ]".into(), speakers: vec![] })
}
/// The PipeWire node an app is moved to, to go through its own equalizer.
pub fn app_node(e: &Endpoint) -> String { format!("{}.audiodeck-{}", if e.dir == Dir::Out { "effect_input" } else { "effect_output" }, slug(&key(e))) }
/// How the effects of an endpoint are called in the sound server.
#[cfg(target_os = "linux")]
pub fn tag(e: &Endpoint) -> String { format!("audiodeck-{}", slug(&key(e))) }
fn slug(key: &str) -> String { key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect() }
fn lin(db: f32) -> f32 { 10f32.powf(db / 20.0) }

/// The noise cancellation the Flatpak and the AppImage bring, see packaging/flatpak/noise. It is made for voices: music loses detail in it.
fn noise_lib() -> Option<&'static str> {
    const FLATPAK: &str = "/app/lib/audiodeck/noise.so";
    if cfg!(test) { return Some(FLATPAK); }
    if !cfg!(target_os = "linux") { return None; }
    static LIB: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        if std::path::Path::new(FLATPAK).exists() { return Some(FLATPAK.into()); }
        // An AppImage is gone when its window closes, but the effects stay: they get a copy that stays too.
        let new = std::fs::read(std::env::current_exe().ok()?.canonicalize().ok()?.parent()?.join("../lib/audiodeck/noise.so")).ok()?;
        let copy = crate::profile::data_dir().join("noise.so");
        if std::fs::read(&copy).ok().as_ref() != Some(&new) {
            std::fs::create_dir_all(copy.parent()?).ok()?;
            // a running filter keeps the old file
            std::fs::write(copy.with_extension("new"), new).and_then(|_| std::fs::rename(copy.with_extension("new"), &copy)).ok()?;
        }
        copy.to_str().filter(|p| !p.contains(['"', '\\'])).map(str::to_string)
    }).as_deref()
}
pub fn can_cancel_noise() -> bool { noise_lib().is_some() }

/// Filter controls by "node:Control" name, for channel `n` of `names`.
fn controls(c: &Chain, dir: Dir, names: &[String]) -> Vec<(String, f32)> {
    let placed = c.placed(names);
    let mut v = vec![];
    for (n, (delay, level)) in placed.iter().enumerate() {
        v.push((format!("pre_{n}:Mult"), lin(c.gain() + level)));
        // a subwoofer has no voices: it only waits as long as the others
        if c.noise > 0.0 && can_cancel_noise() { v.push((format!("noise_{n}:Strength"), if is_sub(&names[n]) { 0.0 } else { c.noise / 100.0 })); }
        if dir == Dir::In {
            v.push((format!("cut_{n}:Freq"), if c.low_cut > 0.0 { c.low_cut } else { 5.0 }));
            let open = if c.gate > -90.0 { lin(c.gate) } else { 0.0 };
            v.push((format!("gate_{n}:Open Threshold"), open));
            v.push((format!("gate_{n}:Close Threshold"), open * 0.7));
        }
        v.push((format!("bass_{n}:Gain"), c.bass));
        for (i, b) in c.filters_of(c.on_right(&names[n])).iter().enumerate() {
            v.push((format!("eq{i}_{n}:Freq"), b.freq));
            v.push((format!("eq{i}_{n}:Q"), b.q));
            if b.filter.gain() { v.push((format!("eq{i}_{n}:Gain"), b.gain)); }
        }
        v.push((format!("treble_{n}:Gain"), c.treble));
        if c.room { v.push((format!("room_{n}:Delay (s)"), *delay)); }
    }
    v
}

fn is_sub(channel: &str) -> bool { let c = channel.to_lowercase(); c.contains("sub") || c.contains("lfe") }

/// Channel names as the room knows them ("Front left").
fn channel_names(e: &Endpoint) -> Vec<String> { if e.channels.is_empty() { vec!["Mono".into()] } else { e.channels.iter().map(|c| c.0.clone()).collect() } }

/// The filter graph has one chain per channel, so each speaker can get its own delay and level.
fn pipewire_module(e: &Endpoint, c: &Chain) -> String {
    let name = slug(&key(e));
    let names = channel_names(e);
    let ctl = controls(c, e.dir, &names);
    let get = |k: &str| ctl.iter().find(|x| x.0 == k).map_or(0.0, |x| x.1);
    let noise = c.noise > 0.0 && can_cancel_noise();
    let (mut nodes, mut links, mut ins, mut outs) = (vec![], String::new(), vec![], vec![]);
    for n in 0..names.len() {
        let mut chain = vec![format!("{{ type = builtin name = pre_{n} label = linear control = {{ \"Mult\" = {:.6} \"Add\" = 0.0 }} }}", get(&format!("pre_{n}:Mult")))];
        if e.dir == Dir::In { chain.push(format!("{{ type = builtin name = cut_{n} label = bq_highpass control = {{ \"Freq\" = {:.1} \"Q\" = 0.707 }} }}", get(&format!("cut_{n}:Freq")))); }
        // before the gate, which then only has the voice to listen to
        if noise { chain.push(format!("{{ type = ladspa name = noise_{n} plugin = \"{}\" label = noise control = {{ \"Strength\" = {:.3} }} }}", noise_lib().unwrap_or_default(), get(&format!("noise_{n}:Strength")))); }
        if e.dir == Dir::In {
            chain.push(format!("{{ type = builtin name = gate_{n} label = noisegate control = {{ \"Open Threshold\" = {:.6} \"Close Threshold\" = {:.6} \"Attack (s)\" = 0.005 \"Hold (s)\" = 0.15 \"Release (s)\" = 0.1 }} }}",
                get(&format!("gate_{n}:Open Threshold")), get(&format!("gate_{n}:Close Threshold"))));
            // The gate measures the sound itself only while its Level is "not a number", but PipeWire turns every Level it is
            // given into 0, which keeps the gate shut. A link isn't corrected, so a small filter supplies it: 0 × log 0.
            nodes.push(format!("{{ type = builtin name = level_{n} label = log control = {{ \"Control\" = 0.0 \"Base\" = 2.0 \"M1\" = 1.0 \"M2\" = 0.0 }} }}"));
            links.push_str(&format!("          {{ output = \"level_{n}:Notify\" input = \"gate_{n}:Level\" }}\n"));
        }
        chain.push(format!("{{ type = builtin name = bass_{n} label = bq_lowshelf control = {{ \"Freq\" = 110.0 \"Q\" = 0.707 \"Gain\" = {:.2} }} }}", c.bass));
        for (i, b) in c.filters_of(c.on_right(&names[n])).iter().enumerate() {
            let gain = if b.filter.gain() { format!(" \"Gain\" = {:.2}", b.gain) } else { String::new() };
            chain.push(format!("{{ type = builtin name = eq{i}_{n} label = {} control = {{ \"Freq\" = {:.1} \"Q\" = {:.3}{gain} }} }}", b.filter.pipewire(), b.freq, b.q));
        }
        chain.push(format!("{{ type = builtin name = treble_{n} label = bq_highshelf control = {{ \"Freq\" = 6000.0 \"Q\" = 0.707 \"Gain\" = {:.2} }} }}", c.treble));
        if c.room { chain.push(format!("{{ type = builtin name = room_{n} label = delay config = {{ \"max-delay\" = 0.1 }} control = {{ \"Delay (s)\" = {:.6} }} }}", get(&format!("room_{n}:Delay (s)")))); }
        let ids: Vec<&str> = chain.iter().filter_map(|x| x.split("name = ").nth(1)?.split(' ').next()).collect();
        for w in ids.windows(2) { links.push_str(&format!("          {{ output = \"{}:Out\" input = \"{}:In\" }}\n", w[0], w[1])); }
        ins.push(format!("\"{}:In\"", ids[0]));
        outs.push(format!("\"{}:Out\"", ids[ids.len() - 1]));
        nodes.extend(chain);
    }
    let layout = if e.layout.trim().is_empty() { match e.channels.len() { 1 => "[ MONO ]".into(), _ => "[ FL FR ]".into() } } else { e.layout.clone() };
    // an app's equalizer is not tied to a device: it plays on into the default one
    let smart = if is_app(e) { String::new() } else { format!("filter.smart = true filter.smart.name = \"audiodeck-{name}\" filter.smart.target = {{ node.name = \"{}\" }}", e.id) };
    let label = if is_app(e) { format!("{} equalizer", e.name) } else { e.name.clone() }.replace(['"', '\\'], "");
    // noise cancellation knows voices at 48 kHz only
    let rate = if noise { "      audio.rate = 48000\n" } else { "" };
    let (cap, play) = match e.dir {
        Dir::Out => (format!("node.name = \"effect_input.audiodeck-{name}\" media.class = Audio/Sink {smart}"), format!("node.name = \"effect_output.audiodeck-{name}\" node.passive = true")),
        Dir::In => (format!("node.name = \"effect_input.audiodeck-{name}\" node.passive = true"), format!("node.name = \"effect_output.audiodeck-{name}\" media.class = Audio/Source {smart}")),
    };
    format!("  {{ name = libpipewire-module-filter-chain\n    args = {{\n      node.description = \"AudioDeck · {label}\"\n      media.name = \"AudioDeck · {label}\"\n      filter.graph = {{\n        nodes = [\n          {}\n        ]\n        links = [\n{links}        ]\n        inputs = [ {} ]\n        outputs = [ {} ]\n      }}\n{rate}      audio.channels = {}\n      audio.position = {layout}\n      capture.props = {{ {cap} }}\n      playback.props = {{ {play} }}\n    }}\n  }}\n",
        nodes.join("\n          "), ins.join(" "), outs.join(" "), names.len())
}

/// More modules for the same helper: the Wi-Fi streaming devices. Set by the window, read when the helper's settings are written.
static EXTRA: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn set_extra(modules: String) -> bool { let mut e = EXTRA.lock().unwrap(); let changed = *e != modules; *e = modules; changed }
fn extra() -> String { EXTRA.lock().unwrap().clone() }

pub fn pipewire_config(active: &[(&Endpoint, &Chain)]) -> String {
    let mut s = String::from("# Written by AudioDeck: the equalizer and effects you switched on. Changes are overwritten.\n\
context.properties = { log.level = 0 }\n\
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }\n\
context.modules = [\n  { name = libpipewire-module-rt args = { nice.level = -11 } flags = [ ifexists nofail ] }\n  { name = libpipewire-module-protocol-native }\n  { name = libpipewire-module-client-node }\n  { name = libpipewire-module-adapter }\n");
    for (e, c) in active { s.push_str(&pipewire_module(e, c)); }
    s.push_str(&extra());
    s.push_str("]\n");
    s
}

/// Equalizer APO commands. Devices are selected by their GUID.
pub fn apo_config(active: &[(&Endpoint, &Chain)]) -> String {
    let mut s = String::from("# Written by AudioDeck: the equalizer and effects you switched on. Changes are overwritten.\r\n");
    // an app's own equalizer needs PipeWire; Windows has no way to put one app's sound through a filter
    for (e, c) in active.iter().filter(|x| !is_app(x.0)) {
        let guid = e.id.rsplit_once('.').map_or(&*e.id, |x| x.1);
        let _ = write!(s, "\r\n# {}\r\nDevice: {guid}\r\nChannel: all\r\nPreamp: {:.1} dB\r\n", e.name, c.gain());
        if e.dir == Dir::In && c.low_cut > 0.0 { let _ = write!(s, "Filter: ON HP Fc {:.0} Hz\r\n", c.low_cut); }
        if c.bass != 0.0 { let _ = write!(s, "Filter: ON LSC 12 dB Fc 110 Hz Gain {:.1} dB\r\n", c.bass); }
        // left and right apart: Equalizer APO's channel names; the centre, subwoofer and left side take the main one
        let sides: Vec<(Option<&str>, Vec<Band>)> = if c.split { vec![(Some("L C SUB RL SL"), c.filters_of(false)), (Some("R RR SR"), c.filters_of(true))] } else { vec![(None, c.filters())] };
        for (channels, filters) in &sides {
            if let Some(ch) = channels { let _ = write!(s, "Channel: {ch}\r\n"); }
            for b in filters {
                if b.filter.gain() && b.gain == 0.0 { continue; }
                let gain = if b.filter.gain() { format!(" Gain {:.1} dB", b.gain) } else { String::new() };
                let _ = write!(s, "Filter: ON {} Fc {:.0} Hz{gain} Q {:.2}\r\n", b.filter.apo(), b.freq, b.q);
            }
        }
        if c.split { s.push_str("Channel: all\r\n"); }
        if c.treble != 0.0 { let _ = write!(s, "Filter: ON HSC 12 dB Fc 6000 Hz Gain {:.1} dB\r\n", c.treble); }
        // the room: Equalizer APO names channels by number, in the device's order
        if c.room {
            for (n, (delay, level)) in c.placed(&channel_names(e)).into_iter().enumerate() {
                if delay == 0.0 && level == 0.0 { continue; }
                let _ = write!(s, "Channel: {}\r\nDelay: {:.2} ms\r\nPreamp: {level:.1} dB\r\n", n + 1, delay * 1000.0);
            }
            s.push_str("Channel: all\r\n");
        }
    }
    s.push_str("\r\nDevice: all\r\n");
    s
}

#[derive(Debug, Clone, PartialEq)]
pub enum Support { Yes, No(String), NeedsApo }

// ------------------------------------------------------------------ Linux
#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    const UNIT: &str = "audiodeck-effects.service";

    fn home(var: &str, fallback: &str) -> PathBuf {
        std::env::var_os(var).filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback))
    }
    fn conf() -> PathBuf { home("XDG_CONFIG_HOME", ".config").join("audiodeck/effects.conf") }
    fn unit() -> PathBuf { home("XDG_CONFIG_HOME", ".config").join("systemd/user").join(UNIT) }
    pub fn flatpak() -> bool { std::path::Path::new("/.flatpak-info").exists() }
    /// Effects are switched on: AudioDeck has to start them at login.
    pub fn wanted() -> bool { conf().exists() }
    fn ok(cmd: &str, args: &[&str]) -> bool { Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }
    fn which(p: &str) -> Option<PathBuf> { std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(p)).find(|f| f.is_file()) }

    pub fn support() -> Support {
        const NONE: &str = "Effects need PipeWire, the sound system of current Linux distributions. This computer uses something else.";
        if flatpak() { return if ok("pw-cli", &["info", "0"]) { Support::Yes } else { Support::No(NONE.into()) }; }
        if which("pipewire").is_none() || which("pw-cli").is_none() { return Support::No(NONE.into()); }
        if which("wireplumber").is_none() { return Support::No("Effects need WirePlumber 0.5 or newer.".into()); }
        Support::Yes
    }

    /// Start, change or stop the filter process. It is separate from the window, so effects stay on when AudioDeck is closed.
    pub fn apply(active: &[(&Endpoint, &Chain)]) -> Result<(), String> { if flatpak() { own::apply(active) } else { service(active) } }

    fn write(p: PathBuf, t: &str) -> Result<(), String> {
        let new = p.with_extension("new");
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&new, t)).and_then(|_| std::fs::rename(&new, &p)).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// Outside a Flatpak: a systemd user service.
    fn service(active: &[(&Endpoint, &Chain)]) -> Result<(), String> {
        if active.is_empty() && extra().is_empty() {
            if !unit().exists() && !conf().exists() { return Ok(()); }
            ok("systemctl", &["--user", "disable", "--now", UNIT]);
            let _ = std::fs::remove_file(unit());
            let _ = std::fs::remove_file(conf());
            ok("systemctl", &["--user", "daemon-reload"]);
            return Ok(());
        }
        // already running with these settings (AudioDeck was reopened): don't interrupt the sound
        let text = pipewire_config(active);
        if std::fs::read_to_string(conf()).is_ok_and(|t| t == text) && ok("systemctl", &["--user", "is-active", "--quiet", UNIT]) { return Ok(()); }
        write(conf(), &text)?;
        let exe = which("pipewire").ok_or("PipeWire isn't installed")?;
        write(unit(), &format!("# Written by AudioDeck. Removed again when all effects are switched off.\n[Unit]\nDescription=AudioDeck sound effects\nAfter=pipewire.service wireplumber.service\nBindsTo=pipewire.service\n\n[Service]\nExecStart={} -c {}\nRestart=on-failure\nRestartSec=2\n\n[Install]\nWantedBy=pipewire.service\n", exe.display(), conf().display()))?;
        ok("systemctl", &["--user", "daemon-reload"]);
        ok("systemctl", &["--user", "enable", UNIT]);
        if !ok("systemctl", &["--user", "restart", UNIT]) { return Err("The effects couldn't be started (systemctl --user status audiodeck-effects).".into()); }
        Ok(())
    }

    /// In a Flatpak: `audiodeck --effects`, a helper in the sandbox that runs the PipeWire shipped with the app.
    /// The window and the helper can be in different sandboxes, so they talk through files in the app's own folder.
    pub mod own {
        use super::*;
        use std::time::{Duration, Instant};
        fn lock_file() -> PathBuf { conf().with_extension("lock") }
        /// Changes whenever the helper has to restart its filters.
        fn stamp() -> PathBuf { conf().with_extension("stamp") }
        /// The AudioDeck version the running helper is from. After an update the old helper makes way for the new one, with its newer PipeWire parts.
        fn helper_version() -> PathBuf { conf().with_extension("version") }
        const VERSION: &str = env!("AUDIODECK_VERSION");
        fn current() -> bool { std::fs::read_to_string(helper_version()).is_ok_and(|v| v == VERSION) }
        fn lock() -> Option<std::fs::File> {
            std::fs::create_dir_all(conf().parent()?).ok()?;
            let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(lock_file()).ok()?;
            f.try_lock().ok().map(|_| f)
        }
        fn running() -> bool { lock().is_none() }

        pub fn apply(active: &[(&Endpoint, &Chain)]) -> Result<(), String> {
            if active.is_empty() && extra().is_empty() {
                // the helper ends by itself when its settings are gone
                if std::fs::remove_file(conf()).is_ok() { crate::tray::autostart(); }
                return Ok(());
            }
            let text = pipewire_config(active);
            let was_on = conf().exists();
            if running() && current() && std::fs::read_to_string(conf()).is_ok_and(|t| t == text) { return Ok(()); }
            // a helper from before an update runs the PipeWire parts of its own version: it ends when its settings are gone,
            // and the loop below starts this version's helper
            if running() && !current() {
                let _ = std::fs::remove_file(conf());
                let begin = Instant::now();
                while running() && begin.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(200)); }
            }
            write(conf(), &text)?;
            write(stamp(), &format!("{:?}", std::time::SystemTime::now()))?;
            if !was_on { crate::tray::autostart(); }
            let names: Vec<String> = active.iter().map(|(e, _)| format!("audiodeck-{}\"", slug(&key(e)))).collect();
            let (begin, mut started) = (Instant::now(), None::<Instant>);
            while begin.elapsed() < Duration::from_secs(8) {
                if !running() && started.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                    let exe = crate::profile::program().map_err(|e| e.to_string())?;
                    let mut c = Command::new(exe);
                    c.arg("--effects").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::setsid(); Ok(()) }); }
                    c.spawn().map_err(|e| format!("The effects couldn't be started: {e}"))?;
                    started = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(300));
                let nodes = Command::new("pw-cli").args(["ls", "Node"]).stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                if names.iter().all(|n| nodes.contains(n)) { return Ok(()); }
            }
            Err("The effects couldn't be started.".into())
        }

        /// `audiodeck --effects`
        pub fn helper() -> i32 {
            let Some(_lock) = lock() else { return 0 };
            let _ = std::fs::write(helper_version(), VERSION);
            let (mut tries, mut last) = (0, None);
            while conf().exists() && current() {
                let now = std::fs::read(stamp()).ok();
                if now != last { tries = 0; last = now.clone(); }
                let mut c = crate::system::pipewire();
                c.arg("-c").arg(conf()).stdin(Stdio::null());
                unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
                let Ok(mut child) = c.spawn() else { return 1 };
                // network devices it should have made; now and then one doesn't come up, and a fresh start brings it
                let text = std::fs::read_to_string(conf()).unwrap_or_default();
                let wanted: Vec<String> = text.split("node.name = \"").skip(1).filter_map(|x| x.split('"').next()).filter(|n| n.starts_with("wifi-stream.")).map(|n| format!("\"{n}\"")).collect();
                let (begin, mut checked) = (Instant::now(), wanted.is_empty());
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    if !checked && begin.elapsed() > Duration::from_secs(8) {
                        checked = true;
                        let nodes = crate::system::pipewire_tool("pw-cli").args(["ls", "Node"]).stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                        if !nodes.is_empty() && !wanted.iter().all(|n| nodes.contains(n.as_str())) && tries < 3 {
                            tries += 1;
                            unsafe { libc::kill(child.id() as i32, libc::SIGTERM); }
                            let _ = child.wait();
                            break;
                        }
                    }
                    // it ends when the sound server restarts: try again until that is back
                    if !matches!(child.try_wait(), Ok(None)) { std::thread::sleep(Duration::from_secs(2)); break; }
                    if !conf().exists() || std::fs::read(stamp()).ok() != now || !current() {
                        unsafe { libc::kill(child.id() as i32, libc::SIGTERM); }
                        let _ = child.wait();
                        break;
                    }
                }
            }
            0
        }
    }

    /// Change a running filter without interrupting the sound.
    pub fn tweak(e: &Endpoint, c: &Chain) -> Result<(), String> {
        let side = if e.dir == Dir::Out { "effect_input" } else { "effect_output" };
        let params: Vec<String> = controls(c, e.dir, &channel_names(e)).iter().map(|(k, v)| format!("\"{k}\" {v:.6}")).collect();
        let node = format!("{side}.audiodeck-{}", slug(&key(e)));
        let o = crate::system::pipewire_tool("pw-cli").args(["set-param", &node, "Props", &format!("{{ params = [ {} ] }}", params.join(" "))]).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        if o.status.success() && ![&o.stderr, &o.stdout].iter().any(|t| String::from_utf8_lossy(t).to_lowercase().contains("error")) { Ok(()) } else { Err("The running effect couldn't be changed".into()) }
    }
    pub fn save(active: &[(&Endpoint, &Chain)]) { if !active.is_empty() || !extra().is_empty() { let _ = std::fs::write(conf(), pipewire_config(active)); } }
}

// ------------------------------------------------------------------ Windows
#[cfg(windows)]
mod imp {
    use super::*;
    use std::path::PathBuf;
    fn dir() -> Option<PathBuf> {
        ["ProgramFiles", "ProgramW6432"].iter().filter_map(std::env::var_os).map(|p| PathBuf::from(p).join("EqualizerAPO").join("config")).find(|p| p.is_dir())
    }
    pub fn support() -> Support { if dir().is_some() { Support::Yes } else { Support::NeedsApo } }
    pub fn apply(active: &[(&Endpoint, &Chain)]) -> Result<(), String> {
        if active.is_empty() && !dir().is_some_and(|d| d.join("audiodeck.txt").exists()) { return Ok(()); }
        let d = dir().ok_or("Equalizer APO isn't installed")?;
        let e = |e: std::io::Error| format!("Equalizer APO's settings can't be changed: {e}");
        std::fs::write(d.join("audiodeck.txt"), apo_config(active)).map_err(e)?;
        // the main config keeps whatever the user has; we only add one line
        let main = d.join("config.txt");
        let text = std::fs::read_to_string(&main).unwrap_or_default();
        if !text.lines().any(|l| l.trim().eq_ignore_ascii_case("Include: audiodeck.txt")) {
            let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\r\n" };
            std::fs::write(&main, format!("{text}{sep}Include: audiodeck.txt\r\n")).map_err(e)?;
        }
        Ok(())
    }
    // Equalizer APO notices the changed file by itself
    pub fn tweak(_: &Endpoint, _: &Chain) -> Result<(), String> { Err("reload".into()) }
    pub fn save(_: &[(&Endpoint, &Chain)]) {}
}

pub use imp::support;
#[cfg(target_os = "linux")]
pub use imp::own::helper;
#[cfg(target_os = "linux")]
pub use imp::{flatpak, wanted};

/// Applies effects on a background thread.
pub struct Effects { tx: std::sync::mpsc::Sender<(Vec<Endpoint>, Chains, String)>, pub errors: std::sync::mpsc::Receiver<String> }

impl Effects {
    pub fn start(wake: impl Fn() + Send + 'static) -> Effects {
        let (tx, rx) = std::sync::mpsc::channel::<(Vec<Endpoint>, Chains, String)>();
        let (etx, errors) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("effects".into()).spawn(move || {
            let mut running: Option<Vec<(Endpoint, Chain)>> = None;
            while let Ok(mut job) = rx.recv() {
                while let Ok(newer) = rx.try_recv() { job = newer; }
                let (eps, chains, more) = job;
                // the Wi-Fi streaming devices run in the same helper; a change there restarts it
                let new_extra = set_extra(more);
                let want: Vec<(Endpoint, Chain)> = eps.into_iter().filter_map(|e| { let c = chains.get(&key(&e)).filter(|c| c.on)?.clone(); Some((e, c)) }).collect();
                let refs: Vec<_> = want.iter().map(|(e, c)| (e, c)).collect();
                // same cards in the same layout: only adjust the running filters
                let same = !new_extra && running.as_ref().is_some_and(|r| r.len() == want.len() && !r.is_empty() && r.iter().zip(&want).all(|(a, b)| a.0.id == b.0.id && a.0.layout == b.0.layout && a.1.shape() == b.1.shape()));
                let mut done = false;
                if same {
                    let old = running.as_ref().unwrap();
                    done = old.iter().zip(&want).filter(|(a, b)| a.1 != b.1).all(|(_, b)| imp::tweak(&b.0, &b.1).is_ok());
                    if done { imp::save(&refs); }
                }
                if !done && let Err(e) = imp::apply(&refs) { let _ = etx.send(e); wake(); }
                running = Some(want);
            }
        }).expect("thread");
        Effects { tx, errors }
    }
    pub fn set(&self, endpoints: Vec<Endpoint>, chains: Chains, extra: String) { let _ = self.tx.send((endpoints, chains, extra)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub fn ep(dir: Dir) -> Endpoint {
        Endpoint { id: "{0.0.0.00000000}.{abc}".into(), name: "Speakers".into(), card: String::new(), dir, channels: vec![("L".into(), 1.0), ("R".into(), 1.0)], muted: false, default: true,
            ports: vec![], port: String::new(), formats: vec![], format: String::new(), controls: vec![], layout: "[ FL, FR ]".into(), speakers: vec![] }
    }
    #[test]
    fn app_equalizer() {
        let key = app_key(Dir::Out, "Firefox");
        let e = app_endpoint(&key).unwrap();
        assert!(is_app(&e) && e.dir == Dir::Out && e.name == "Firefox");
        assert_eq!(app_node(&e), "effect_input.audiodeck-app-out-Firefox");
        let c = Chain { on: true, bands: [3.0; 10], ..Default::default() };
        let conf = pipewire_config(&[(&e, &c)]);
        println!("{conf}");
        // not tied to a device, so it plays on into the default one
        assert!(conf.contains("node.name = \"effect_input.audiodeck-app-out-Firefox\" media.class = Audio/Sink") && !conf.contains("filter.smart"));
        assert!(conf.contains("Firefox equalizer"));
        // Windows can't do it: nothing is written for it
        assert!(!apo_config(&[(&e, &c)]).contains("Firefox"));
        assert_eq!(app_endpoint("app.in.Discord").map(|e| e.dir), Some(Dir::In));
        assert!(app_endpoint("alsa_output.x").is_none());
    }
    #[test]
    fn left_and_right_apart() {
        let mut e = ep(Dir::Out);
        e.channels = vec![("Front left".into(), 1.0), ("Front right".into(), 1.0)];
        let mut c = Chain { on: true, split: true, ..Default::default() };
        c.bands[0] = 3.0;
        c.right_bands[0] = -5.0;
        let pw = pipewire_module(&e, &c);
        assert!(pw.contains("name = eq0_0 label = bq_peaking control = { \"Freq\" = 31.0 \"Q\" = 1.410 \"Gain\" = 3.00"), "{pw}");
        assert!(pw.contains("name = eq0_1 label = bq_peaking control = { \"Freq\" = 31.0 \"Q\" = 1.410 \"Gain\" = -5.00"), "{pw}");
        let apo = apo_config(&[(&e, &c)]);
        assert!(apo.contains("Channel: L C SUB RL SL\r\nFilter: ON PK Fc 31 Hz Gain 3.0 dB"), "{apo}");
        assert!(apo.contains("Channel: R RR SR\r\nFilter: ON PK Fc 31 Hz Gain -5.0 dB"), "{apo}");
        // together again: both sides play the same
        c.split = false;
        assert!(pipewire_module(&e, &c).contains("name = eq0_1 label = bq_peaking control = { \"Freq\" = 31.0 \"Q\" = 1.410 \"Gain\" = 3.00"));
    }
    #[test]
    fn boosts_never_clip() {
        let mut c = Chain::default();
        c.bands[0] = 6.0;
        c.bass = 4.0;
        assert_eq!(c.headroom(), -10.0);
        c.bands = [-6.0; 10];
        c.bass = 0.0;
        assert_eq!(c.headroom(), 0.0);
    }
    #[test]
    fn apo_text() {
        let mut c = Chain { on: true, ..Default::default() };
        c.bands[5] = 3.0;
        let t = apo_config(&[(&ep(Dir::Out), &c)]);
        assert!(t.contains("Device: {abc}\r\nChannel: all\r\nPreamp: -3.0 dB\r\nFilter: ON PK Fc 1000 Hz Gain 3.0 dB Q 1.41\r\n"), "{t}");
    }
    #[test]
    fn bands_and_room() {
        let b = Band { filter: Filter::Peak, freq: 1000.0, gain: 6.0, q: 1.0, on: true };
        assert!((b.response(1000.0) - 6.0).abs() < 0.05 && b.response(20.0).abs() < 0.1);
        let lp = Band { filter: Filter::LowPass, freq: 1000.0, q: 0.707, ..Default::default() };
        assert!((lp.response(1000.0) + 3.0).abs() < 0.1 && lp.response(8000.0) < -30.0);
        let mut c = Chain { on: true, room: true, ..Default::default() };
        c.spots.insert("L".into(), Spot { x: -1.0, y: 2.0 * 3f32.sqrt() / 2.0 * 0.0 + 1.0 });
        c.spots.insert("R".into(), Spot { x: 2.0, y: 2.0 });
        let p = c.placed(&["L".into(), "R".into()]);
        assert!(p[0].0 > 0.004 && p[1] == (0.0, 0.0) && p[0].1 < -5.0, "{p:?}");
        let t = pipewire_config(&[(&ep(Dir::Out), &c)]);
        assert!(t.contains("room_0") && t.contains("inputs = [ \"pre_0:In\" \"pre_1:In\" ]"), "{t}");
    }
    #[test]
    fn effects_follow_the_card_not_the_mode() {
        let mut a = ep(Dir::Out);
        a.id = "alsa_output.usb-X-00.analog-stereo".into();
        assert_eq!(key(&a), "alsa_output.usb-X-00");
    }
    #[test]
    fn config_links_every_node_once() {
        let t = pipewire_config(&[(&ep(Dir::In), &Chain { on: true, ..Default::default() })]);
        assert_eq!(t.matches("output = \"").count(), 30); // 15 nodes in a row for each of the two channels, and the gate's level
        for n in 0..2 { assert!(t.contains(&format!("{{ output = \"level_{n}:Notify\" input = \"gate_{n}:Level\" }}"))); }
        assert_eq!(t.matches('{').count(), t.matches('}').count());
    }
}

#[cfg(test)]
mod noise_tests {
    use super::*;
    #[test]
    fn only_while_it_is_on() {
        for dir in [Dir::In, Dir::Out] {
            let e = tests::ep(dir);
            let off = pipewire_config(&[(&e, &Chain { on: true, ..Default::default() })]);
            assert!(!off.contains("ladspa") && !off.contains("audio.rate"));
            let on = Chain { on: true, noise: 80.0, ..Default::default() };
            let t = pipewire_config(&[(&e, &on)]);
            for n in 0..2 {
                assert!(t.contains(&format!("name = noise_{n} plugin")) && t.contains(&format!("output = \"noise_{n}:Out\"")) && t.contains(&format!("input = \"noise_{n}:In\"")));
            }
            assert!(t.contains("\"Strength\" = 0.800") && t.contains("audio.rate = 48000"));
            assert_eq!(t.matches('{').count(), t.matches('}').count());
            // on or off needs new filters, how much doesn't
            assert_ne!(on.shape(), Chain { noise: 0.0, ..on.clone() }.shape());
            assert_eq!(on.shape(), Chain { noise: 50.0, ..on.clone() }.shape());
        }
    }
    #[test]
    fn a_subwoofer_only_waits() {
        let c = controls(&Chain { noise: 100.0, ..Default::default() }, Dir::Out, &["Front left".into(), "Subwoofer".into()]);
        let at = |k: &str| c.iter().find(|x| x.0 == k).unwrap().1;
        assert_eq!((at("noise_0:Strength"), at("noise_1:Strength")), (1.0, 0.0));
    }
}

#[cfg(test)]
mod live {
    /// Writes a config with expert bands and the room to OUT, for trying with `pipewire -c`.
    #[test]
    #[ignore]
    fn expert_config() {
        use super::*;
        let mut e = tests::ep(Dir::Out);
        e.id = "audiodeck-test-sink".into();
        e.channels = vec![("Front left".into(), 1.0), ("Front right".into(), 1.0)];
        let mut c = Chain { on: true, expert: true, room: true, ..Default::default() };
        c.custom = vec![Band { filter: Filter::Peak, freq: 62.0, gain: 6.0, q: 1.0, on: true }, Band { filter: Filter::HighPass, freq: 30.0, gain: 0.0, q: 0.7, on: true }, Band { filter: Filter::Notch, freq: 3000.0, gain: 0.0, q: 4.0, on: true }];
        c.spots.insert("Front left".into(), Spot { x: -1.0, y: 1.0 });
        c.spots.insert("Front right".into(), Spot { x: 2.0, y: 2.0 });
        std::fs::write(std::env::var("OUT").unwrap(), pipewire_config(&[(&e, &c)])).unwrap();
    }
    /// Writes a config with noise cancellation to OUT, for a microphone or (DIR=out) an output.
    #[test]
    #[ignore]
    fn noise_config() {
        use super::*;
        let out = std::env::var("DIR").is_ok_and(|d| d == "out");
        let mut e = tests::ep(if out { Dir::Out } else { Dir::In });
        e.id = if out { "audiodeck-test-sink" } else { "audiodeck-test-mic" }.into();
        std::fs::write(std::env::var("OUT").unwrap(), pipewire_config(&[(&e, &Chain { on: true, noise: 100.0, ..Default::default() })])).unwrap();
    }
    /// Writes a microphone's config with the noise gate at -40 dB to OUT.
    #[test]
    #[ignore]
    fn gate_config() {
        use super::*;
        let mut e = tests::ep(Dir::In);
        e.id = "audiodeck-test-mic".into();
        std::fs::write(std::env::var("OUT").unwrap(), pipewire_config(&[(&e, &Chain { on: true, gate: -40.0, ..Default::default() })])).unwrap();
    }
}
