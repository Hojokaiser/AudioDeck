//! Bit depth and sample rate of one device. The driver says what the device can do; the choice goes into a file of
//! WirePlumber, which sets it whenever the device appears, also when AudioDeck isn't running.

use super::{Choice, Dir};
use std::path::PathBuf;

pub const AUTO: &str = "auto";

/// "24-bit, 96 kHz"
fn name(bits: u32, rate: u32) -> String { format!("{bits}-bit, {} kHz", rate as f32 / 1000.0) }

/// What a USB device lists in /proc/asound/cardN/streamN: PipeWire's name of the format, its bits, the rate.
fn usb(text: &str, dir: Dir) -> Vec<(&'static str, u32, u32)> {
    let (mut v, mut mine, mut format) = (vec![], false, None);
    for l in text.lines().map(str::trim) {
        match l { "Playback:" => mine = dir == Dir::Out, "Capture:" => mine = dir == Dir::In, _ => {} }
        if !mine { continue; }
        if let Some(f) = l.strip_prefix("Format: ") { format = match f { "S16_LE" => Some(("S16LE", 16)), "S24_3LE" => Some(("S24LE", 24)), "S24_LE" => Some(("S24_32LE", 24)), "S32_LE" => Some(("S32LE", 32)), _ => None }; }
        if let (Some(r), Some((f, b))) = (l.strip_prefix("Rates: "), format) { v.extend(r.split(',').filter_map(|r| r.trim().parse().ok()).map(|r| (f, b, r))); }
    }
    v
}
/// What the converters of built-in sound (HD Audio) list in /proc/asound/cardN/codec#N.
fn built_in(text: &str, dir: Dir, digital: bool) -> Vec<(&'static str, u32, u32)> {
    let kind = if dir == Dir::Out { "[Audio Output]" } else { "[Audio Input]" };
    let numbers = |l: &str| l.split(':').nth(1).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect::<Vec<u32>>();
    let (mut v, mut mine, mut rates) = (vec![], false, vec![]);
    for l in text.lines() {
        if l.starts_with("Node ") { mine = l.contains(kind) && l.contains("Digital") == digital; rates.clear(); }
        if !mine { continue; }
        let t = l.trim();
        if t.starts_with("rates [") { rates = numbers(t); }
        // the driver sends 24 bits in 32
        if t.starts_with("bits [") { for b in numbers(t) { if let Some(f) = match b { 16 => Some("S16LE"), 24 => Some("S32LE"), _ => None } { v.extend(rates.iter().map(|r| (f, b, *r))); } } }
    }
    v
}

/// What the device can be set to. Empty when the driver doesn't say (HDMI: that depends on the monitor).
pub fn offered(card: u32, id: &str, dir: Dir) -> Vec<Choice> {
    if id.contains("hdmi") { return vec![]; }
    let mut v = vec![];
    for f in std::fs::read_dir(format!("/proc/asound/card{card}")).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        let text = || std::fs::read_to_string(f.path()).unwrap_or_default();
        if n.starts_with("stream") { v.extend(usb(&text(), dir)); } else if n.starts_with("codec") { v.extend(built_in(&text(), dir, id.contains("iec958"))); }
    }
    // phone quality only where there is nothing better
    if v.iter().any(|x| x.2 >= 44100) { v.retain(|x| x.2 >= 44100); }
    v.sort_by_key(|x| (x.1, x.2));
    v.dedup();
    v.into_iter().map(|(f, b, r)| Choice { id: format!("{f}/{r}"), name: name(b, r), available: true }).collect()
}

/// "S24LE/96000" → its parts; Automatic has none.
fn parts(choice: &str) -> Option<(&str, u32)> { let (f, r) = choice.split_once('/')?; Some((f, r.parse().ok()?)).filter(|x| x.0.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) }
/// The setting for a running device.
pub fn props(choice: &str) -> String { let (f, r) = parts(choice).unwrap_or(("UNKNOWN", 0)); format!("{{ params = [ \"audio.format\" \"{f}\" \"audio.rate\" {r} ] }}") }
/// Whether the sound server's "s24le 2ch 48000Hz" is this choice.
pub fn is(spec: &str, choice: &str) -> bool { parts(choice).is_some_and(|(f, r)| spec.starts_with(&format!("{} ", f.to_lowercase().replace('_', "-"))) && spec.ends_with(&format!(" {r}Hz"))) }
/// "Automatic (24-bit, 48 kHz)"
pub fn automatic(offered: &[Choice], spec: &str) -> Choice {
    let now = offered.iter().find(|c| is(spec, &c.id)).map(|c| c.name.clone());
    Choice { id: AUTO.into(), name: now.map_or("Automatic".into(), |n| format!("Automatic ({n})")), available: true }
}

fn file() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config");
    // in a Flatpak the usual variable points into the app's own folder
    let var = if std::path::Path::new("/.flatpak-info").exists() { "HOST_XDG_CONFIG_HOME" } else { "XDG_CONFIG_HOME" };
    std::env::var_os(var).filter(|v| !v.is_empty()).map_or_else(home, PathBuf::from).join("wireplumber/wireplumber.conf.d/60-audiodeck-quality.conf")
}
const RULE: &str = "  { matches = [ { node.name = \"~";
fn read(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(|l| {
        let (key, rest) = l.strip_prefix(RULE)?.split_once(".*\"")?;
        let value = |k: &str| rest.split_once(k).and_then(|x| x.1.split([' ', '"']).next()).map(str::to_string);
        Some((key.to_string(), format!("{}/{}", value("audio.format = \"")?, value("audio.rate = ")?)))
    }).collect()
}
fn write(rules: &[(String, String)]) -> String {
    let mut s = String::from("# Written by AudioDeck: the quality you picked for each device. Changes are overwritten.\nmonitor.alsa.rules = [\n");
    for (k, c) in rules { if let Some((f, r)) = parts(c) { s.push_str(&format!("{RULE}{k}.*\" }} ] actions = {{ update-props = {{ audio.format = \"{f}\" audio.rate = {r} }} }} }}\n")); } }
    s.push_str("]\n");
    s
}
/// The choices made so far, by `effects::key`.
pub fn chosen() -> Vec<(String, String)> { std::fs::read_to_string(file()).map(|t| read(&t)).unwrap_or_default() }
pub fn choose(key: &str, choice: &str) -> Result<(), String> {
    let f = file();
    let mut rules = chosen();
    rules.retain(|r| r.0 != key);
    if parts(choice).is_some() { rules.push((key.into(), choice.into())); }
    let e = |e: std::io::Error| format!("The quality can't be kept: {}: {e}", f.display());
    if rules.is_empty() { return match std::fs::remove_file(&f) { Err(x) if x.kind() != std::io::ErrorKind::NotFound => Err(e(x)), _ => Ok(()) }; }
    std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, write(&rules))).map_err(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_devices_can_do() {
        let t = "X at usb\nPlayback:\n  Interface 1\n    Format: S24_3LE\n    Rates: 44100, 96000\n    Bits: 24\nCapture:\n    Format: S16_LE\n    Rates: 48000\n";
        assert_eq!(usb(t, Dir::Out), [("S24LE", 24, 44100), ("S24LE", 24, 96000)]);
        assert_eq!(usb(t, Dir::In), [("S16LE", 16, 48000)]);
        let t = "Node 0x02 [Audio Output] wcaps 0x41d: Stereo Amp-Out\n  PCM:\n    rates [0x560]: 48000 96000\n    bits [0xe]: 16 20 24\nNode 0x06 [Audio Output] wcaps 0x611: Stereo Digital\n    rates [0x5f0]: 32000\n    bits [0xe]: 16\n";
        assert_eq!(built_in(t, Dir::Out, false), [("S16LE", 16, 48000), ("S16LE", 16, 96000), ("S32LE", 24, 48000), ("S32LE", 24, 96000)]);
        assert_eq!(built_in(t, Dir::Out, true), [("S16LE", 16, 32000)]);
        assert!(is("s24le 2ch 96000Hz", "S24LE/96000") && !is("s24le 2ch 48000Hz", "S24LE/96000") && !is("s24le 2ch 48000Hz", AUTO));
    }
    #[test]
    fn choices_are_kept() {
        let v = vec![("alsa_output.usb-A-00".to_string(), "S24LE/96000".to_string()), ("alsa_input.pci-0000_00_1b.0".to_string(), "S16LE/44100".to_string())];
        assert_eq!(read(&write(&v)), v);
        assert!(props(AUTO).contains("\"UNKNOWN\" \"audio.rate\" 0"));
    }
}
