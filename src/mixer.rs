//! Builds a complete, readable page from the controls a sound card's driver reports, so any card works without a profile.

use crate::profile::ValueDef;
use crate::ui::panels::{ControlDef, OptionDef, PanelDef, SectionDef};
use indexmap::IndexMap;

/// What a driver control is, apart from its type.
pub struct Found { pub name: String, pub index: u32, pub kind: &'static str, pub items: Vec<String> }

pub const PREFIX: &str = "mixer:";
/// The card's mix of what plays through the outputs, and of what is recorded.
pub const HEARD: &str = "Playback";
/// Its page: the inputs, each heard, recorded, or both.
pub const PAGE: &str = "@mixer";
pub const RECORDED: &str = "Recording";

/// "Front Playback Volume" → ("Front", Playback, Volume)
fn split(name: &str) -> (String, &'static str, &'static str) {
    let (rest, part) = if let Some(r) = name.strip_suffix(" Volume") { (r, "Volume") } else if let Some(r) = name.strip_suffix(" Switch") { (r, "Switch") } else { (name, "") };
    let (base, dir) = if let Some(r) = rest.strip_suffix("Playback") { (r, "Playback") } else if let Some(r) = rest.strip_suffix("Capture") { (r, "Capture") } else { (rest, "") };
    (base.trim().to_string(), dir, part)
}

pub fn is_input(base: &str) -> bool {
    let b = base.to_lowercase();
    ["mic", "line", "cd", "aux", "what u hear", "spdif-in", "bluetooth", "usb host", "input"].iter().any(|k| b.starts_with(k) || b.contains(" mic")) && !b.starts_with("line out") && !b.starts_with("line-out")
}

/// An input's everyday name: the same under "What you hear" and "What you record", so one input reads as one thing.
pub fn input_name(base: &str) -> String {
    match base.to_lowercase().as_str() {
        "line" => "Line in".into(), "mic" => "Microphone".into(), "front mic" => "Front microphone".into(), "rear mic" => "Rear microphone".into(),
        "cd" => "CD".into(), "aux" => "Aux in".into(), "spdif-in" => "Digital in".into(), _ => base.to_string(),
    }
}
pub fn input_icon(b: &str) -> &'static str {
    if b.contains("mic") { "Microphone" } else if b.contains("bluetooth") { "Bluetooth" } else if b.contains("spdif") { "Toslink" } else if b.contains("usb") { "Usb" } else if b.contains("cd") { "Disc" } else { "Import" }
}

/// Friendly name, explanation and icon.
fn describe(base: &str, dir: &str) -> (String, Option<&'static str>, &'static str) {
    let b = base.to_lowercase();
    if dir == "Playback" && is_input(base) {
        return (input_name(base), Some("Played straight through the outputs"), input_icon(&b));
    }
    if dir == "Capture" && is_input(base) { return (input_name(base), Some("Goes into the recording"), input_icon(&b)); }
    let t = |n: &str, d: Option<&'static str>, i: &'static str| (n.to_string(), d, i);
    match b.as_str() {
        "" => t("Recording level", None, "Microphone"),
        "master" => t("Master", Some("Overall volume of this card"), "VolumeHigh"),
        "pcm" | "digital" => if dir == "Capture" { t("Digital recording level", None, "Waveform") } else { t("Digital level", Some("Applied before the card's own amplifier"), "Waveform") },
        "headphone" => t("Headphones", None, "Headphones"),
        "speaker" => t("Speakers", None, "Speaker"),
        "front" => t("Front speakers", None, "Speaker"),
        "surround" => t("Rear speakers", None, "SurroundSound"),
        "side" => t("Side speakers", None, "SurroundSound"),
        "center" => t("Centre speaker", None, "Speaker"),
        "lfe" => t("Subwoofer", None, "Speaker"),
        "iec958" => t("Digital output", Some("Optical, coaxial or HDMI"), "Toslink"),
        "auto-mute mode" => t("Auto-mute", Some("Silence the speakers when headphones are plugged in"), "HeadphonesSettings"),
        "loopback mixing" => t("Loopback mixing", Some("Send inputs straight to the outputs"), "Repeat"),
        "input source" | "capture source" | "pcm capture source" | "mic source" => t("Record from", Some("Which input is recorded"), "Import"),
        "auto gain control" => t("Automatic gain", Some("Keeps the microphone level even"), "AutoFix"),
        "channel mode" => t("Analog channels", Some("How many of the jacks are used as outputs"), "SurroundSound"),
        "beep" | "pc speaker" => t("Beep", None, "BellOutline"),
        "tone - bass" | "bass" => t("Bass", None, "SineWave"),
        "tone - treble" | "treble" => t("Treble", None, "ChartBellCurve"),
        _ => {
            let icon = if b.contains("boost") { "ArrowUpBold" } else if b.contains("mic") { "Microphone" } else if b.contains("bluetooth") { "Bluetooth" } else if b.contains("spdif") || b.contains("iec958") { "Toslink" }
                else if b.contains("line") { "Import" } else if b.contains("headphone") { "Headphones" } else if b.contains("hear") { "Ear" } else if b.contains("usb") { "Usb" } else { "Tune" };
            (base.replace("Playback", "").replace("  ", " ").trim().to_string(), None, icon)
        }
    }
}

/// A driver volume that AudioDeck's own Volume and speaker levels already set (PipeWire moves it with them).
fn repeats(name: &str) -> bool {
    let (base, dir, _) = split(name);
    dir == "Playback" && matches!(base.to_lowercase().as_str(), "master" | "speaker" | "headphone" | "front" | "surround" | "side" | "center" | "lfe" | "pcm")
}

/// Values and a page for a card. `outputs` names the digital outputs (monitors) of an HDMI card.
pub fn build(found: &[Found], outputs: &[String]) -> (IndexMap<String, ValueDef>, PanelDef) {
    let mut values = IndexMap::new();
    let mut groups: IndexMap<(String, &'static str, u32), (Option<String>, Option<String>)> = IndexMap::new();
    let mut choices = vec![];
    let many = |base: &str, dir: &str| found.iter().filter(|f| { let s = split(&f.name); s.0 == base && s.1 == dir && s.2 != "Volume" }).count() > 1;
    for f in found {
        // the output volumes are the Volume and speaker levels on the Speakers page already: not a second time here
        if repeats(&f.name) { continue; }
        let key = if f.index > 0 { format!("{PREFIX}{}#{}", f.name, f.index) } else { format!("{PREFIX}{}", f.name) };
        values.insert(key.clone(), ValueDef { kind: f.kind.into(), control: Some(f.name.clone()), index: f.index, ..Default::default() });
        let (base, dir, _) = split(&f.name);
        match f.kind {
            "enum" => choices.push((f, key)),
            "bool" => groups.entry((base, dir, f.index)).or_default().0 = Some(key),
            _ => groups.entry((base, dir, f.index)).or_default().1 = Some(key),
        }
    }
    let (mut play, mut rec, mut other) = (vec![], vec![], vec![]);
    for ((base, dir, index), (switch, volume)) in groups {
        let (mut name, mut desc, icon) = describe(&base, dir);
        if base == "IEC958" && !outputs.is_empty() {
            let o = outputs.get(index as usize).filter(|o| !o.is_empty());
            desc = if o.is_some() { None } else { Some("Nothing connected") };
            name = o.map_or(format!("Output {}", index + 1), |o| format!("Output to {o}"));
        }
        else if index > 0 || (many(&base, dir) && base.is_empty()) { name = format!("{name} {}", index + 1); }
        let c = ControlDef { label: Some(name), description: desc.map(Into::into), icon: Some(icon.into()), scale: Some(1.0), ..Default::default() };
        let c = match (switch, volume) {
            (Some(s), Some(v)) => ControlDef { kind: "effect".into(), toggle: Some(s), level: Some(v), ..c },
            (Some(s), None) => ControlDef { kind: "toggle".into(), bind: Some(s), ..c },
            (None, Some(v)) => ControlDef { kind: "slider".into(), bind: Some(v), unit: Some("%".into()), ..c },
            _ => continue,
        };
        // boosts belong to the input they amplify
        if dir == "Capture" || (dir.is_empty() && (is_input(&base) || base.to_lowercase().contains("boost") || base == "Auto Gain Control")) { rec.push(c) } else if dir == "Playback" && is_input(&base) { play.push(c) } else { other.push(c) }
    }
    for (f, key) in choices {
        let (name, desc, icon) = describe(&f.name, "");
        let name = if f.index > 0 { format!("{name} {}", f.index + 1) } else { name };
        let c = ControlDef { kind: "segmented".into(), bind: Some(key), label: Some(name.clone()), description: desc.map(Into::into), icon: Some(icon.into()),
            options: f.items.iter().map(|i| OptionDef { label: i.clone(), ..Default::default() }).collect(), ..Default::default() };
        if name.starts_with("Record from") { rec.insert(0, c) } else { other.push(c) }
    }
    // things people look for first, first
    let rank = |c: &ControlDef| match c.label.as_deref().unwrap_or("") { "Master" => 0, "Speakers" => 1, "Headphones" => 2, "Record from" => 0, l if l.starts_with("Recording level") => 1, l if l.starts_with("Hear ") => 9, _ => 5 };
    play.sort_by_key(rank);
    rec.sort_by_key(rank);
    let sections = [(HEARD, play), (RECORDED, rec), ("Options", other)].into_iter().filter(|s| !s.1.is_empty())
        .map(|(t, controls)| SectionDef { title: Some(t.into()), controls, ..Default::default() }).collect();
    (values, PanelDef { id: PAGE.into(), title: "Mixer".into(), icon: Some("TuneVertical".into()), subtitle: Some("What you hear and what you record from each input of this card, and how loud each app plays.".into()), sections, ..Default::default() })
}

/// Values and page for an ALSA card.
#[cfg(target_os = "linux")]
pub fn for_card(card: u32, screens: &[String]) -> Option<(IndexMap<String, ValueDef>, PanelDef)> {
    let found: Vec<Found> = crate::alsa::Alsa::open(card).ok()?.controls().into_iter().map(|c| Found { name: c.name, index: c.index, kind: c.kind, items: c.items }).collect();
    if found.is_empty() { return None; }
    Some(build(&found, screens))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(name: &str, index: u32, kind: &'static str) -> Found { Found { name: name.into(), index, kind, items: if kind == "enum" { vec!["A".into(), "B".into()] } else { vec![] } } }

    #[test]
    fn pairs_switch_and_volume() {
        let (v, p) = build(&[f("Master Playback Volume", 0, "number"), f("Master Playback Switch", 0, "bool"), f("Capture Volume", 0, "number"), f("Capture Switch", 0, "bool"), f("Mic Boost Volume", 0, "number"), f("Auto-Mute Mode", 0, "enum")], &[]);
        // Master is the Volume on the Speakers page: not repeated
        assert_eq!(v.len(), 4);
        let titles: Vec<_> = p.sections.iter().map(|s| s.title.clone().unwrap()).collect();
        assert_eq!(titles, [RECORDED, "Options"]);
        assert_eq!(p.sections[0].controls.iter().map(|c| c.label.clone().unwrap()).collect::<Vec<_>>(), ["Recording level", "Mic Boost"]);
    }
    #[test]
    fn an_input_is_heard_and_recorded_apart() {
        // Line in recorded but not heard: one switch in each list, under the same name
        let names = [("Line Playback Volume", "number"), ("Line Playback Switch", "bool"), ("Line Capture Volume", "number"), ("Line Capture Switch", "bool"), ("CD Playback Switch", "bool")];
        let (_, p) = build(&names.iter().map(|n| f(n.0, 0, n.1)).collect::<Vec<_>>(), &[]);
        let of = |t: &str| p.sections.iter().find(|s| s.title.as_deref() == Some(t)).unwrap().controls.iter().map(|c| (c.label.clone().unwrap(), c.toggle.clone().or(c.bind.clone()).unwrap())).collect::<Vec<_>>();
        assert_eq!(of(HEARD), [("Line in".to_string(), "mixer:Line Playback Switch".to_string()), ("CD".into(), "mixer:CD Playback Switch".into())]);
        assert_eq!(of(RECORDED), [("Line in".to_string(), "mixer:Line Capture Switch".to_string())]);
        assert_eq!(p.id, PAGE);
        // an output's switch is not an input: it goes with the speakers
        let (_, p) = build(&[f("IEC958 Playback Switch", 0, "bool")], &[]);
        assert_eq!(p.sections.iter().map(|s| s.title.clone().unwrap()).collect::<Vec<_>>(), ["Options"]);
    }
    #[test]
    fn every_control_appears_on_the_page() {
        // a Realtek ALC892 reports two capture channels with index 0 and 1
        let names = [("Capture Volume", 0, "number"), ("Capture Volume", 1, "number"), ("Capture Switch", 0, "bool"), ("Capture Switch", 1, "bool"), ("Line Playback Volume", 0, "number"), ("Weird Thing", 0, "enum"), ("IEC958 Playback Switch", 1, "bool")];
        let found: Vec<_> = names.iter().map(|n| f(n.0, n.1, n.2)).collect();
        let (v, p) = build(&found, &["Dell".into(), "Asus".into()]);
        let all: Vec<_> = p.sections.iter().flat_map(|s| &s.controls).collect();
        for k in v.keys() { assert!(all.iter().any(|c| [&c.bind, &c.toggle, &c.level].contains(&&Some(k.clone()))), "{k}"); }
        assert!(all.iter().any(|c| c.label.as_deref() == Some("Output to Asus")));
        assert!(all.iter().any(|c| c.label.as_deref() == Some("Recording level 2")));
    }
}
