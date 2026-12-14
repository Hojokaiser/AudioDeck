//! Builds a complete, readable page from the controls a sound card's driver reports, so any card works without a profile.

use crate::profile::ValueDef;
use crate::ui::panels::{ControlDef, OptionDef, PanelDef, SectionDef};
use indexmap::IndexMap;

/// What a driver control is, apart from its type.
pub struct Found { pub name: String, pub index: u32, pub kind: &'static str, pub items: Vec<String> }

pub const PREFIX: &str = "mixer:";

/// "Front Playback Volume" → ("Front", Playback, Volume)
fn split(name: &str) -> (String, &'static str, &'static str) {
    let (rest, part) = if let Some(r) = name.strip_suffix(" Volume") { (r, "Volume") } else if let Some(r) = name.strip_suffix(" Switch") { (r, "Switch") } else { (name, "") };
    let (base, dir) = if let Some(r) = rest.strip_suffix("Playback") { (r, "Playback") } else if let Some(r) = rest.strip_suffix("Capture") { (r, "Capture") } else { (rest, "") };
    (base.trim().to_string(), dir, part)
}

fn is_input(base: &str) -> bool {
    let b = base.to_lowercase();
    ["mic", "line", "cd", "aux", "what u hear", "spdif-in", "bluetooth", "usb host", "input"].iter().any(|k| b.starts_with(k) || b.contains(" mic")) && !b.starts_with("line out") && !b.starts_with("line-out")
}

/// Friendly name, explanation and icon.
fn describe(base: &str, dir: &str) -> (String, Option<&'static str>, &'static str) {
    let b = base.to_lowercase();
    if dir == "Playback" && is_input(base) { return (format!("Hear {}", if b.contains("mic") { "your microphone".into() } else { base.to_string() }), Some("Plays this input straight through the outputs"), "AccountVoice"); }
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

/// Values and a page for a card. `outputs` names the digital outputs (monitors) of an HDMI card.
pub fn build(found: &[Found], outputs: &[String]) -> (IndexMap<String, ValueDef>, PanelDef) {
    let mut values = IndexMap::new();
    let mut groups: IndexMap<(String, &'static str, u32), (Option<String>, Option<String>)> = IndexMap::new();
    let mut choices = vec![];
    let many = |base: &str, dir: &str| found.iter().filter(|f| { let s = split(&f.name); s.0 == base && s.1 == dir && s.2 != "Volume" }).count() > 1;
    for f in found {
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
        let c = ControlDef { label: Some(name), description: desc.map(Into::into), icon: Some(icon.into()), scale: Some(1.0), display: "slider".into(), ..Default::default() };
        let c = match (switch, volume) {
            (Some(s), Some(v)) => ControlDef { kind: "effect".into(), toggle: Some(s), level: Some(v), ..c },
            (Some(s), None) => ControlDef { kind: "toggle".into(), bind: Some(s), ..c },
            (None, Some(v)) => ControlDef { kind: "slider".into(), bind: Some(v), unit: Some("%".into()), ..c },
            _ => continue,
        };
        // boosts belong to the input they amplify
        if dir == "Capture" || (dir.is_empty() && (is_input(&base) || base.to_lowercase().contains("boost") || base == "Auto Gain Control")) { rec.push(c) } else if dir == "Playback" { play.push(c) } else { other.push(c) }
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
    let sections = [("Playback", play), ("Recording", rec), ("Options", other)].into_iter().filter(|s| !s.1.is_empty())
        .map(|(t, controls)| SectionDef { title: Some(t.into()), style: "board".into(), controls, ..Default::default() }).collect();
    (values, PanelDef { id: "@mixer".into(), title: "Hardware mixer".into(), icon: Some("TuneVertical".into()), subtitle: Some("Every control this card's driver offers, straight from the hardware.".into()), sections, ..Default::default() })
}

/// Values and page for an ALSA card.
#[cfg(target_os = "linux")]
pub fn for_card(card: u32, hdmi: bool) -> Option<(IndexMap<String, ValueDef>, PanelDef)> {
    let found: Vec<Found> = crate::alsa::Alsa::open(card).ok()?.controls().into_iter().map(|c| Found { name: c.name, index: c.index, kind: c.kind, items: c.items }).collect();
    if found.is_empty() { return None; }
    Some(build(&found, &if hdmi { crate::detect::monitor_names(card) } else { vec![] }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(name: &str, index: u32, kind: &'static str) -> Found { Found { name: name.into(), index, kind, items: if kind == "enum" { vec!["A".into(), "B".into()] } else { vec![] } } }

    #[test]
    fn pairs_switch_and_volume() {
        let (v, p) = build(&[f("Master Playback Volume", 0, "number"), f("Master Playback Switch", 0, "bool"), f("Capture Volume", 0, "number"), f("Capture Switch", 0, "bool"), f("Mic Boost Volume", 0, "number"), f("Auto-Mute Mode", 0, "enum")], &[]);
        assert_eq!(v.len(), 6);
        let titles: Vec<_> = p.sections.iter().map(|s| s.title.clone().unwrap()).collect();
        assert_eq!(titles, ["Playback", "Recording", "Options"]);
        assert_eq!(p.sections[0].controls[0].kind, "effect");
        assert_eq!(p.sections[1].controls.iter().map(|c| c.label.clone().unwrap()).collect::<Vec<_>>(), ["Recording level", "Mic Boost"]);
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
