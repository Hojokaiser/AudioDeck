//! Sockets: what is plugged in, where the socket is and which colour it has.

use crate::profile::SocketDef;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Jack {
    pub name: String,
    /// "Front panel", "Back panel" or empty when unknown.
    pub place: String,
    pub color: Option<[u8; 3]>,
    /// None: the socket exists, but can't tell whether something is plugged in.
    pub plugged: Option<bool>,
    pub out: bool,
    pub digital: bool,
    /// What it looks like, see `KINDS`.
    pub kind: String,
    /// left, right or mono; empty for stereo.
    pub channel: String,
    /// The device's own value that tells whether something is plugged in, see `SocketDef`.
    pub sense: String,
}

/// The kinds of socket a device can have: id and name. A device may have any mix of them. Jacks come in sizes (`SIZES`).
pub const KINDS: [(&str, &str); 22] = [
    ("", "Jack"), ("mini-optical", "Jack and optical combo"), ("rca", "RCA (phono)"), ("post", "Binding post (screw)"), ("clip", "Spring clip"), ("speakon", "Speakon"),
    ("xlr", "XLR"), ("xlr4", "XLR, 4 pins"), ("mini-xlr", "Mini XLR"), ("combo", "XLR and jack combo"), ("euro", "Screw terminal block"),
    ("optical", "Optical (TOSLINK)"), ("coax", "Coaxial (digital RCA)"), ("bnc", "BNC"), ("hdmi", "HDMI"), ("dp", "DisplayPort"),
    ("usb", "USB-C"), ("usb-a", "USB-A"), ("usb-b", "USB-B"), ("din", "DIN (MIDI)"), ("ethernet", "Network (Ethernet)"), ("aux", "Other"),
];
/// A jack's size: the kind it is stored as, and its name. 3.5 mm is the usual one.
pub const SIZES: [(&str, &str); 4] = [("2.5", "2.5 mm"), ("", "3.5 mm"), ("4.4", "4.4 mm"), ("6.35", "6.35 mm")];
/// Whether a kind is a jack of some size.
pub fn is_jack(kind: &str) -> bool { SIZES.iter().any(|s| s.0 == kind) }
/// Kinds that carry digital sound or data.
pub fn is_digital(kind: &str) -> bool { matches!(kind, "optical" | "mini-optical" | "coax" | "bnc" | "hdmi" | "dp" | "usb" | "usb-a" | "usb-b" | "din" | "ethernet") }
/// What a socket can carry alone.
pub const CHANNELS: [(&str, &str); 4] = [("", "Stereo"), ("left", "Left"), ("right", "Right"), ("mono", "Mono")];
impl Jack {
    /// The kind it is drawn as: an old profile only said digital or not.
    pub fn shape(&self) -> &str { if self.kind.is_empty() && self.digital { "optical" } else { &self.kind } }
}

/// A sound chip's pin as the motherboard maker described it.
#[derive(Debug, Default, Clone)]
struct Pin { device: String, place: String, color: String, assoc: u32, seq: u32 }

fn pins(codec: &str) -> Vec<Pin> {
    let mut out: Vec<Pin> = vec![];
    let mut open = false;
    for l in codec.lines().map(str::trim) {
        if l.starts_with("Node ") { open = false; }
        // "Pin Default 0x01014410: [Jack] Line Out at Ext Rear"
        if let Some((_, d)) = l.strip_prefix("Pin Default").and_then(|x| x.split_once(": ")) {
            open = d.starts_with("[Jack]") || d.starts_with("[Both]");
            if open { let (device, place) = d[6..].trim().split_once(" at ").unwrap_or((d[6..].trim(), "")); out.push(Pin { device: device.into(), place: place.into(), ..Default::default() }); }
        } else if open {
            let p = out.last_mut().unwrap();
            if let Some((_, c)) = l.split_once("Color = ") { p.color = c.into(); }
            if let Some((a, s)) = l.strip_prefix("DefAssociation = 0x").and_then(|x| x.split_once(", Sequence = 0x")) { p.assoc = u32::from_str_radix(a, 16).unwrap_or(0); p.seq = u32::from_str_radix(s, 16).unwrap_or(0); }
        }
    }
    out
}

pub const COLORS: [(&str, [u8; 3]); 10] = [("green", [0x5C, 0xC0, 0x5A]), ("pink", [0xF0, 0x8F, 0xB0]), ("blue", [0x5B, 0x9B, 0xE0]), ("black", [0x2A, 0x2C, 0x33]), ("orange", [0xF0, 0x8A, 0x2C]), ("grey", [0x9A, 0x9F, 0xA8]),
    ("red", [0xE0, 0x45, 0x45]), ("yellow", [0xEC, 0xC9, 0x3C]), ("purple", [0x96, 0x69, 0xD0]), ("white", [0xF2, 0xF2, 0xF2])];
fn rgb(name: &str) -> Option<[u8; 3]> { COLORS.iter().find(|c| c.0.eq_ignore_ascii_case(name)).map(|c| c.1) }

const PLACES: [(&str, &str); 3] = [("front", "Front panel"), ("back", "Back panel"), ("side", "Side")];
impl SocketDef {
    pub fn jack(&self) -> Jack { Jack { name: self.name.clone(), place: PLACES.iter().find(|p| p.0 == self.place).map_or(String::new(), |p| p.1.into()), color: rgb(&self.color), plugged: None, out: self.out, digital: self.digital, kind: self.kind.clone(), channel: self.channel.clone(), sense: self.sense.clone() } }
}
impl Jack {
    /// As it is written in a profile.
    pub fn define(&self) -> SocketDef {
        SocketDef { name: self.name.clone(), place: PLACES.iter().find(|p| p.1 == self.place).map_or(String::new(), |p| p.0.into()), color: self.color.and_then(|c| COLORS.iter().find(|x| x.1 == c)).map_or(String::new(), |c| c.0.into()), out: self.out, digital: self.digital, kind: self.kind.clone(), channel: self.channel.clone(), sense: self.sense.clone() }
    }
}

/// The sockets to show: as the profile says, with what the computer senses; else what the computer finds.
/// For a USB headset or microphone without sensors the system only lists what such a device could have, so that isn't shown.
pub fn shown(own: Option<&[SocketDef]>, found: Vec<Jack>, guessed: bool) -> Vec<Jack> {
    let Some(own) = own else { return if guessed && found.iter().all(|j| j.plugged.is_none()) { vec![] } else { found } };
    own.iter().map(|s| { let mut j = s.jack(); j.plugged = found.iter().find(|f| f.name == j.name && f.place == j.place).or(found.iter().find(|f| f.name == j.name)).and_then(|f| f.plugged); j }).collect()
}

/// The driver's control name ("Line Out Surround Jack") and the chip's pin list → a socket people recognise.
pub fn describe(control: &str, index: u32, on: bool, codec: &str, monitors: &[String]) -> Jack {
    let phantom = control.contains("Phantom"); // always "on": the socket has no sensor
    let n = control.trim_end_matches(" Jack").replace(" Phantom", "");
    let plugged = (!phantom).then_some(on);
    if let Some(pcm) = n.strip_prefix("HDMI/DP,pcm=") {
        let i = match pcm.parse::<usize>() { Ok(3) => 0, Ok(x) if x >= 7 => x - 6, _ => index as usize };
        let m = monitors.get(i).filter(|m| !m.is_empty()).cloned();
        return Jack { name: m.unwrap_or_else(|| format!("HDMI / DisplayPort {}", i + 1)), plugged, out: true, digital: true, ..Default::default() };
    }
    let low = n.to_lowercase();
    let has = |k: &str| low.contains(k);
    let all = pins(codec);
    let of = |kind: &str| { let mut v: Vec<&Pin> = all.iter().filter(|p| p.device == kind).collect(); v.sort_by_key(|p| (p.assoc, p.seq)); v };
    let (name, kind, nth, out) = if has("line out") || has("speaker") {
        let (t, i) = if has("surround") { ("Rear speakers", 1) } else if has("clfe") { ("Centre and subwoofer", 2) } else if has("side") { ("Side speakers", 3) } else if has("front") { ("Front speakers", 0) } else { ("Speakers", 0) };
        (t, "Line Out", i, true)
    } else if has("headset") { ("Headset", "HP Out", 0, true) } else if has("headphone") || low.starts_with("hp") { ("Headphones", "HP Out", 0, true) }
    else if has("mic") { (if has("internal") { "Built-in microphone" } else { "Microphone" }, "Mic", 0, false) } else if has("spdif") || has("iec958") || has("digital") { ("Digital output", "SPDIF Out", 0, !has("in")) }
    else if has("line") || has("input") { ("Line in", "Line In", 0, false) } else { (n.as_str(), "", 0, !has("in")) };
    let mut list = of(kind);
    // the driver numbers surround sockets front, rear, centre, side; the chip lists front, centre, rear, side
    if kind == "Line Out" && list.len() >= 3 { list.swap(1, 2); }
    let side = if has("front ") && kind != "Line Out" { "Front" } else if has("rear ") { "Rear" } else { "" };
    let pin = if side.is_empty() { list.get(nth + index as usize) } else { list.iter().find(|p| p.place.contains(side)).or(list.first()) };
    let place = pin.map_or("", |p| p.place.as_str());
    Jack {
        name: if index > 0 { format!("{name} {}", index + 1) } else { name.into() }, plugged, out, digital: kind == "SPDIF Out",
        place: if place.contains("Front") || side == "Front" { "Front panel".into() } else if place.contains("Rear") || side == "Rear" { "Back panel".into() } else { String::new() },
        color: pin.and_then(|p| rgb(&p.color)), ..Default::default()
    }
}

/// Every socket of an ALSA card that the driver knows about.
#[cfg(target_os = "linux")]
pub fn of_card(a: &crate::alsa::Alsa, card: u32) -> Vec<Jack> {
    let list = a.jacks();
    if list.is_empty() { return vec![]; }
    let mut files: Vec<_> = std::fs::read_dir(format!("/proc/asound/card{card}")).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("codec#")).map(|f| f.path()).collect();
    files.sort();
    let codec: String = files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).filter(|t| !t.lines().next().unwrap_or("").contains("HDMI")).collect();
    let monitors = crate::detect::monitor_names(card);
    let mut v: Vec<Jack> = list.iter().map(|(n, i, on)| describe(n, *i, *on, &codec, &monitors)).collect();
    // a second digital "socket" without a place is only the link to the graphics card
    if v.iter().any(|j| j.digital && !j.place.is_empty()) { v.retain(|j| !(j.digital && j.plugged.is_none() && j.place.is_empty())); }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    // pins of a Realtek ALC892
    const ALC892: &str = "Codec: Realtek ALC892
Node 0x11 [Pin Complex] wcaps 0x400781: Stereo Digital
  Pin Default 0x01451130: [Jack] SPDIF Out at Ext Rear
    Conn = Optical, Color = Black
    DefAssociation = 0x3, Sequence = 0x0
Node 0x12 [Pin Complex] wcaps 0x400401: Stereo
  Pin Default 0x411111f0: [N/A] Speaker at Ext Rear
    Conn = 1/8, Color = Black
    DefAssociation = 0xf, Sequence = 0x0
Node 0x14 [Pin Complex]
  Pin Default 0x01014410: [Jack] Line Out at Ext Rear
    Conn = 1/8, Color = Green
    DefAssociation = 0x1, Sequence = 0x0
Node 0x15 [Pin Complex]
  Pin Default 0x01011412: [Jack] Line Out at Ext Rear
    Conn = 1/8, Color = Black
    DefAssociation = 0x1, Sequence = 0x2
Node 0x16 [Pin Complex]
  Pin Default 0x01016411: [Jack] Line Out at Ext Rear
    Conn = 1/8, Color = Orange
    DefAssociation = 0x1, Sequence = 0x1
Node 0x18 [Pin Complex]
  Pin Default 0x01019c14: [Jack] Line Out at Ext Rear
    Conn = 1/8, Color = Pink
    DefAssociation = 0x1, Sequence = 0x4
Node 0x1b [Pin Complex]
  Pin Default 0x02214420: [Jack] HP Out at Ext Front
    Conn = 1/8, Color = Green
    DefAssociation = 0x2, Sequence = 0x0
";
    #[test]
    fn names_places_and_colours() {
        let j = |n: &str| describe(n, 0, true, ALC892, &[]);
        assert_eq!(j("Line Out Front Jack").color, rgb("Green"));
        assert_eq!((j("Line Out Surround Jack").name, j("Line Out Surround Jack").color), ("Rear speakers".into(), rgb("Black")));
        assert_eq!((j("Line Out CLFE Jack").name, j("Line Out CLFE Jack").color), ("Centre and subwoofer".into(), rgb("Orange")));
        let hp = j("Front Headphone Jack");
        assert_eq!((hp.name.as_str(), hp.place.as_str(), hp.plugged), ("Headphones", "Front panel", Some(true)));
        assert_eq!(j("SPDIF Phantom Jack").plugged, None);
    }
    #[test]
    fn a_profile_decides_on_sockets() {
        let found = vec![Jack { name: "Headphones".into(), place: "Front panel".into(), color: rgb("green"), plugged: Some(true), out: true, ..Default::default() }];
        let guess = vec![Jack { plugged: None, ..found[0].clone() }];
        assert!(shown(None, guess.clone(), true).is_empty() && shown(Some(&[]), found.clone(), false).is_empty());
        assert_eq!((shown(None, guess.clone(), false), shown(None, found.clone(), true)), (guess, found.clone()));
        assert_eq!(shown(Some(&[found[0].define()]), found.clone(), false), found); // written down and read again, still sensed
    }
    #[test]
    fn monitors_by_name() {
        let m = ["".to_string(), "Dell".to_string()];
        assert_eq!(describe("HDMI/DP,pcm=7 Jack", 0, true, "", &m).name, "Dell");
        assert_eq!(describe("HDMI/DP,pcm=3 Jack", 0, false, "", &m).name, "HDMI / DisplayPort 1");
    }
}
