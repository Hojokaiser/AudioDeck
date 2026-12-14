//! Finds sound hardware: every sound card, plus the USB control (HID) interfaces that belong to them.

use crate::profile::{Library, Profile};
use std::sync::Arc;

/// One control interface or sound chip. `bus` is what "match" rules in device.json compare against.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detected {
    pub bus: String,
    pub address: String,
    pub vid: Option<String>,
    pub pid: Option<String>,
    pub interface: Option<u32>,
    pub vendor: Option<String>,
    pub codec: Option<String>,
    /// Identifies the physical device, so a card and its HID interface can be paired.
    pub parent: String,
    pub name: String,
}

impl std::fmt::Display for Detected {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let s = |o: &Option<String>| o.clone().unwrap_or_default();
        match self.bus.as_str() {
            "usb-hid" => write!(f, "USB {}:{} interface {}", s(&self.vid), s(&self.pid), self.interface.unwrap_or(0)),
            "hda" => write!(f, "{} {}", s(&self.vendor), s(&self.codec)),
            _ => write!(f, "{}", self.name),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind { Usb, Headset, BuiltIn, Hdmi, Bluetooth, Microphone, Other }

impl Kind {
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Usb => "SpeakerWireless", Kind::Headset => "Headset", Kind::BuiltIn => "ExpansionCardVariant", Kind::Hdmi => "Television",
            Kind::Bluetooth => "Bluetooth", Kind::Microphone => "Microphone", Kind::Other => "Speaker",
        }
    }
    pub fn describe(self) -> &'static str {
        match self {
            Kind::Usb => "USB sound device", Kind::Headset => "Headset", Kind::BuiltIn => "Built-in sound", Kind::Hdmi => "Sound through your monitor or TV",
            Kind::Bluetooth => "Bluetooth audio", Kind::Microphone => "Microphone", Kind::Other => "Sound device",
        }
    }
}

/// A physical sound device as the user sees it.
#[derive(Debug, Clone)]
pub struct Device {
    /// Stable between restarts; settings are stored under it.
    pub key: String,
    pub title: String,
    pub kind: Kind,
    pub alsa_card: Option<u32>,
    /// The sound server's card id, when there is no ALSA card to go by.
    pub card: String,
    pub hid: Option<Detected>,
    pub chip: Option<Detected>,
    pub profile: Option<Arc<Profile>>,
    pub preview: bool,
}

impl Device {
    pub fn preview(p: &Profile) -> Device {
        Device { key: format!("preview:{}", p.id), title: p.title(), kind: Kind::Other, alsa_card: None, card: String::new(), hid: None, chip: None, profile: Some(Arc::new(p.clone())), preview: true }
    }
}

/// Retail names for headsets whose USB name is awkward.
fn retail_name(vid: &str, pid: &str) -> Option<&'static str> {
    Some(match format!("{vid}:{pid}").to_uppercase().as_str() {
        "1B1C:0A61" => "Corsair HS70 Bluetooth", "1B1C:0A38" => "Corsair HS70 Wireless", "1B1C:0A4F" => "Corsair HS70 Pro Wireless",
        _ => return None,
    })
}

fn guess_kind(name: &str) -> Kind {
    let n = name.to_lowercase();
    if n.contains("headset") || n.contains("headphone") || n.contains("hs70") { Kind::Headset }
    else if n.contains("camera") || n.contains("webcam") || n.contains("microphone") || n.ends_with(" mic") { Kind::Microphone }
    else { Kind::Usb }
}

fn vendor_name(id: &str) -> String {
    match id.to_uppercase().as_str() {
        "10EC" => "Realtek", "1102" => "Creative", "14F1" => "Conexant", "111D" => "IDT", "1106" => "VIA", "8086" => "Intel",
        "10DE" => "NVIDIA", "1002" => "AMD", "11D4" => "Analog Devices", "13F6" => "C-Media", "1013" => "Cirrus Logic", x => return x.into(),
    }.into()
}

/// Realtek device ids are the model number written in hex digits: 0x0897 = ALC897.
fn codec_name(vendor: &str, dev: &str) -> String {
    let d = dev.trim_start_matches('0').to_uppercase();
    if vendor == "Realtek" { format!("ALC{d}") } else { d }
}

/// Cards without an ALSA driver (Bluetooth).
#[cfg(target_os = "linux")]
pub fn from_cards(cards: &[crate::system::Card]) -> Vec<Device> {
    cards.iter().filter(|c| c.alsa.is_none() && c.bluetooth).map(|c| Device { key: format!("card:{}", c.id), title: c.name.clone(), kind: Kind::Bluetooth, alsa_card: None, card: c.id.clone(), hid: None, chip: None, profile: None, preview: false }).collect()
}

fn attach(lib: &Library, dev: &mut Device, hids: &[Detected], parent: &str) {
    let mine: Vec<_> = hids.iter().filter(|h| h.parent == parent && !parent.is_empty()).collect();
    // the interface a profile asks for, else the first one
    if let Some((h, p)) = mine.iter().find_map(|h| lib.best(h).map(|p| (*h, p))) {
        dev.hid = Some(h.clone());
        dev.profile = Some(Arc::new(p.clone()));
        dev.title = p.title();
    } else if let Some(h) = mine.first() {
        dev.hid = Some((*h).clone());
    }
    if dev.profile.is_none() && let Some(p) = dev.chip.as_ref().and_then(|c| lib.best(c)) {
        dev.profile = Some(Arc::new(p.clone()));
    }
}

fn unique_keys(mut v: Vec<Device>) -> Vec<Device> {
    for i in 1..v.len() {
        let n = v[..i].iter().filter(|d| d.key == v[i].key || d.key.starts_with(&format!("{}#", v[i].key))).count();
        if n > 0 { v[i].key = format!("{}#{}", v[i].key, n + 1); }
    }
    v
}

// ------------------------------------------------------------------ Linux
#[cfg(target_os = "linux")]
pub fn hids() -> Vec<Detected> {
    let mut out = vec![];
    for e in std::fs::read_dir("/sys/class/hidraw").into_iter().flatten().flatten() {
        let Ok(ue) = std::fs::read_to_string(e.path().join("device/uevent")) else { continue };
        let field = |k: &str| ue.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
        // HID_ID=0003:0000041E:0000323A   (0003 = USB)
        let id = field("HID_ID=");
        let p: Vec<_> = id.split(':').collect();
        if p.len() != 3 || p[0] != "0003" || p[1].len() < 4 || p[2].len() < 4 { continue; }
        // .../1-4.2.3/1-4.2.3:1.4/0003:041E:323A.0007
        let real = e.path().join("device").canonicalize().unwrap_or_default();
        let iface = real.parent().and_then(|x| x.file_name()).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let (parent, n) = iface.split_once(':').unwrap_or((&iface, ""));
        out.push(Detected {
            bus: "usb-hid".into(), address: format!("/dev/{}", e.file_name().to_string_lossy()),
            vid: Some(p[1][p[1].len() - 4..].to_uppercase()), pid: Some(p[2][p[2].len() - 4..].to_uppercase()),
            interface: n.rsplit('.').next().and_then(|x| x.parse().ok()), parent: parent.into(), name: field("HID_NAME="), ..Default::default()
        });
    }
    out.sort_by(|a, b| a.address.cmp(&b.address));
    out
}

#[cfg(target_os = "linux")]
pub fn scan(lib: &Library) -> Vec<Device> {
    let hids = hids();
    let mut out = vec![];
    let cards = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
    for line in cards.lines() {
        // " 2 [X7             ]: USB-Audio - Sound Blaster X7"
        let Some((left, right)) = line.split_once("]:") else { continue };
        let Some((num, id)) = left.split_once('[') else { continue };
        let Ok(card) = num.trim().parse::<u32>() else { continue };
        let name = right.split_once(" - ").map_or(right, |x| x.1).trim().to_string();
        let proc_dir = format!("/proc/asound/card{card}");
        let usb = std::fs::read_to_string(format!("{proc_dir}/usbid")).ok();
        let link = std::fs::canonicalize(format!("/sys/class/sound/card{card}/device")).unwrap_or_default();
        let parent = link.file_name().map(|s| s.to_string_lossy().split(':').next().unwrap_or("").to_string()).unwrap_or_default();
        let mut d = Device { key: format!("card:{}", id.trim()), title: name.clone(), kind: Kind::Other, alsa_card: Some(card), card: String::new(), hid: None, chip: None, profile: None, preview: false };
        if let Some((vid, pid)) = usb.as_deref().and_then(|u| u.trim().split_once(':')) {
            d.key = format!("usb:{vid}:{pid}");
            d.kind = guess_kind(&name);
            if let Some(n) = retail_name(vid, pid) { d.title = n.into(); }
        } else {
            for f in std::fs::read_dir(&proc_dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("codec#")) {
                let text = std::fs::read_to_string(f.path()).unwrap_or_default();
                let codec = text.lines().next().and_then(|l| l.strip_prefix("Codec:")).unwrap_or("").trim();
                let Some((vendor, chip)) = codec.split_once(' ') else { continue };
                if chip.contains("HDMI") || ["Nvidia", "NVIDIA"].contains(&vendor) {
                    if d.chip.is_none() { d.kind = Kind::Hdmi; d.title = format!("{} HDMI / DisplayPort", vendor.replace("Nvidia", "NVIDIA")); d.key = format!("hdmi:{}", id.trim()); }
                    continue;
                }
                d.chip = Some(Detected { bus: "hda".into(), address: card.to_string(), vendor: Some(vendor.into()), codec: Some(chip.into()), name: codec.into(), ..Default::default() });
                d.kind = Kind::BuiltIn;
                d.title = format!("Built-in sound ({codec})");
                d.key = format!("hda:{codec}");
            }
        }
        attach(lib, &mut d, &hids, &parent);
        out.push(d);
    }
    unique_keys(out)
}

/// Names of the monitors on an HDMI card, one per socket (empty: nothing connected).
#[cfg(target_os = "linux")]
pub fn monitor_names(card: u32) -> Vec<String> {
    (0..64).map_while(|n| std::fs::read_to_string(format!("/proc/asound/card{card}/eld#0.{n}")).ok()).filter_map(|t| monitor(&t)).collect()
}
/// A socket can carry several chained screens; only the first one counts as the socket itself.
#[cfg(target_os = "linux")]
fn monitor(eld: &str) -> Option<String> {
    let get = |k: &str| eld.lines().find_map(|l| l.strip_prefix(k).map(|s| s.trim().to_string()));
    if get("codec_dev_id").is_some_and(|d| d != "0x0") { return None; }
    Some(get("monitor_name").unwrap_or_default())
}

// ------------------------------------------------------------------ Windows
#[cfg(windows)]
pub fn hids() -> Vec<Detected> {
    let mut out: Vec<Detected> = vec![];
    for path in crate::hid::interfaces() {
        let low = path.to_lowercase();
        let part = |tag: &str, n: usize| low.find(tag).and_then(|i| low.get(i + tag.len()..i + tag.len() + n)).map(str::to_uppercase);
        let (Some(vid), Some(pid)) = (part("vid_", 4), part("pid_", 4)) else { continue };
        let interface = part("&mi_", 2).and_then(|x| u32::from_str_radix(&x, 16).ok()).unwrap_or(0);
        // One interface can expose several collections (&col01, &col02): keep the first
        if out.iter().any(|d| d.vid.as_ref() == Some(&vid) && d.pid.as_ref() == Some(&pid) && d.interface == Some(interface)) { continue; }
        out.push(Detected { bus: "usb-hid".into(), address: path, parent: format!("{vid}:{pid}"), name: format!("USB {vid}:{pid}"), vid: Some(vid), pid: Some(pid), interface: Some(interface), ..Default::default() });
    }
    out
}

/// Windows has no card list: cards are grouped from the audio endpoints' hardware ids.
#[cfg(windows)]
pub fn scan_from(lib: &Library, cards: &[crate::system::Card]) -> Vec<Device> {
    let hids = hids();
    let mut out: Vec<Device> = vec![];
    for c in cards {
        let hw = c.hardware.to_uppercase();
        let part = |tag: &str| hw.find(tag).and_then(|i| hw.get(i + tag.len()..i + tag.len() + 4)).map(String::from);
        let mut d = Device { key: format!("card:{}", c.id), title: c.name.clone(), kind: Kind::Other, alsa_card: None, card: c.id.clone(), hid: None, chip: None, profile: None, preview: false };
        let mut parent = String::new();
        if let (Some(v), Some(p)) = (part("VID_"), part("PID_")) {
            parent = format!("{v}:{p}");
            d.key = format!("usb:{}", parent.to_lowercase());
            d.kind = guess_kind(&c.name);
            if let Some(n) = retail_name(&v, &p) { d.title = n.into(); }
        } else if let (Some(v), Some(dev)) = (part("VEN_"), part("DEV_")) {
            let vendor = vendor_name(&v);
            if ["NVIDIA", "AMD", "Intel"].contains(&vendor.as_str()) {
                d.kind = Kind::Hdmi;
                d.key = format!("hdmi:{v}:{dev}");
            } else {
                let codec = codec_name(&vendor, &dev);
                d.kind = Kind::BuiltIn;
                d.title = format!("Built-in sound ({vendor} {codec})");
                d.key = format!("hda:{vendor} {codec}");
                d.chip = Some(Detected { bus: "hda".into(), name: c.name.clone(), vendor: Some(vendor), codec: Some(codec), ..Default::default() });
            }
        } else if hw.contains("BTH") { d.kind = Kind::Bluetooth; }
        attach(lib, &mut d, &hids, &parent);
        out.push(d);
    }
    unique_keys(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn realtek_ids_are_model_numbers() {
        assert_eq!(codec_name("Realtek", "0897"), "ALC897");
        assert_eq!(codec_name("Realtek", "1220"), "ALC1220");
        assert_eq!(vendor_name("10ec"), "Realtek");
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn monitors_are_counted_per_socket() {
        assert_eq!(monitor("monitor_present\t\t1\ncodec_dev_id\t\t0x0\nmonitor_name\t\tVG275\n").as_deref(), Some("VG275"));
        assert_eq!(monitor("monitor_present\t\t0\ncodec_dev_id\t\t0x1\n"), None);
        assert_eq!(monitor("monitor_present\t\t0\n").as_deref(), Some(""));
    }
    #[test]
    fn duplicate_devices_get_their_own_key() {
        let d = |k: &str| Device { key: k.into(), title: String::new(), kind: Kind::Usb, alsa_card: None, card: String::new(), hid: None, chip: None, profile: None, preview: false };
        let keys: Vec<_> = unique_keys(vec![d("a"), d("a"), d("a"), d("b")]).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, ["a", "a#2", "a#3", "b"]);
    }
}
