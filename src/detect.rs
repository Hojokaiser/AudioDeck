//! Finds sound hardware: every sound card, plus the USB control (HID) interfaces that belong to them.

use crate::profile::{Library, Profile, WEAR};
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
pub enum Kind { Usb, Headset, Headphones, Earphones, BuiltIn, Hdmi, Bluetooth, Microphone, Network, Other }

impl Kind {
    /// From the "type" of a profile.
    pub fn named(s: &str) -> Option<Kind> { Some(match s { "sound-card" => Kind::Usb, "headset" => Kind::Headset, "headphones" => Kind::Headphones, "earphones" => Kind::Earphones, "microphone" => Kind::Microphone, _ => return None }) }
    pub fn type_name(self) -> &'static str { match self { Kind::Headset => "headset", Kind::Headphones => "headphones", Kind::Earphones => "earphones", Kind::Microphone => "microphone", _ => "sound-card" } }
    /// The device itself sits on or in your ears.
    pub fn worn(self) -> bool { matches!(self, Kind::Headset | Kind::Headphones | Kind::Earphones) }
    /// What can be worn with such a device. Anything can be plugged into a sound card; a headset can at most lose its microphone.
    pub fn wear(self) -> &'static [&'static str] {
        match self { Kind::Headset => &["headset", "over-ear"], Kind::Headphones => &["over-ear"], Kind::Earphones => &["in-ear"], Kind::Microphone => &[], _ => &["over-ear", "headset", "in-ear"] }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Usb => "SpeakerWireless", Kind::Headset => "Headset", Kind::Headphones | Kind::Earphones => "Headphones", Kind::BuiltIn => "ExpansionCardVariant", Kind::Hdmi => "Television",
            Kind::Bluetooth => "Bluetooth", Kind::Microphone => "Microphone", Kind::Network => "Wifi", Kind::Other => "Speaker",
        }
    }
    pub fn describe(self) -> &'static str {
        match self {
            Kind::Usb => "USB sound device", Kind::Headset => "Headset", Kind::Headphones => "Headphones", Kind::Earphones => "Earphones", Kind::BuiltIn => "Built-in sound", Kind::Hdmi => "Sound through your monitor or TV",
            Kind::Bluetooth => "Bluetooth audio", Kind::Microphone => "Microphone", Kind::Network => "Wi-Fi streaming", Kind::Other => "Sound device",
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
    /// What the user said about a device that has no profile of its own to write in.
    pub about: Option<About>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct About { #[serde(rename = "type")] pub kind: String, pub wear: Vec<String>, pub sockets: Option<Vec<crate::profile::SocketDef>>, pub name: String }

impl Device {
    /// What can be worn with this device, the usual one first: as its profile says, else by its kind.
    pub fn wear(&self) -> Vec<&str> {
        let own: Vec<&str> = self.about.iter().flat_map(|a| &a.wear).chain(self.profile.iter().filter(|_| self.about.is_none()).flat_map(|p| &p.wear)).map(String::as_str).filter(|w| WEAR.contains(w)).collect();
        if own.is_empty() { self.kind.wear().to_vec() } else { own }
    }
    /// The sockets someone described, if any.
    pub fn sockets(&self) -> Option<&[crate::profile::SocketDef]> { self.about.as_ref().and_then(|a| a.sockets.as_deref()).or(self.profile.as_ref().and_then(|p| p.sockets.as_deref())) }
    pub fn tell(&mut self, a: About) {
        if let Some(k) = Kind::named(&a.kind) && k.type_name() != self.kind.type_name() { self.kind = k; }
        if !a.name.trim().is_empty() { self.title = a.name.trim().into(); }
        self.about = Some(a);
    }
    pub fn preview(p: &Profile) -> Device {
        Device { key: format!("preview:{}", p.id), title: p.title(), kind: Kind::named(&p.kind).unwrap_or(Kind::Other), alsa_card: None, card: String::new(), hid: None, chip: None, profile: Some(Arc::new(p.clone())), preview: true, about: None }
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
    let has = |l: &[&str]| l.iter().any(|w| n.contains(w));
    if has(&["earphone", "earbud", "in-ear"]) { Kind::Earphones }
    else if has(&["headset", "hs70"]) { Kind::Headset }
    else if n.contains("headphone") { Kind::Headphones }
    else if n.contains("camera") || n.contains("webcam") || n.contains("microphone") || n.ends_with(" mic") { Kind::Microphone }
    else { Kind::Usb }
}

fn vendor_name(id: &str) -> String {
    match id.to_uppercase().as_str() {
        "10EC" => "Realtek", "1102" => "Creative", "14F1" => "Conexant", "111D" => "IDT", "1106" => "VIA", "8086" => "Intel",
        "10DE" => "NVIDIA", "1002" => "AMD", "11D4" => "Analog Devices", "13F6" => "C-Media", "1013" => "Cirrus Logic", x => return x.into(),
    }.into()
}

impl Device {
    /// Maker and model to offer when nothing is known yet: the maker from the USB vendor id, the rest of the name as the model.
    pub fn guess_brand(&self) -> (String, String) {
        let brand = self.hid.as_ref().or(self.chip.as_ref()).and_then(|h| h.vid.as_deref()).and_then(usb_brand).unwrap_or("");
        let model = self.title.strip_prefix(brand).map(str::trim).filter(|m| !brand.is_empty() && !m.is_empty()).unwrap_or(&self.title);
        (brand.to_string(), model.to_string())
    }
}

/// The maker of a USB sound device, by its vendor id; None when unknown (then nobody guesses from the name).
pub fn usb_brand(vid: &str) -> Option<&'static str> {
    Some(match vid.to_uppercase().as_str() {
        "041E" => "Creative Labs", "1B1C" => "Corsair", "046D" => "Logitech", "1532" => "Razer", "0951" | "03F0" => "HyperX", "1038" => "SteelSeries",
        "0B05" => "ASUS", "1395" => "EPOS", "0D8C" => "C-Media", "08BB" => "Texas Instruments", "1235" => "Focusrite", "1397" => "Behringer",
        "2972" => "FiiO", "262A" => "Schiit", "0A12" => "Qualcomm", "2D99" => "Audeze", "1E7D" => "ROCCAT", "0FD9" => "Elgato", "17A0" => "Samson", "0D8D" => "Turtle Beach",
        _ => return None,
    })
}

/// Realtek device ids are the model number written in hex digits: 0x0897 = ALC897.
fn codec_name(vendor: &str, dev: &str) -> String {
    let d = dev.trim_start_matches('0').to_uppercase();
    if vendor == "Realtek" { format!("ALC{d}") } else { d }
}

/// Cards without an ALSA driver (Bluetooth).
#[cfg(target_os = "linux")]
pub fn from_cards(cards: &[crate::system::Card]) -> Vec<Device> {
    cards.iter().filter(|c| c.alsa.is_none() && (c.bluetooth || c.network)).map(|c| Device { key: format!("card:{}", c.id), title: c.name.clone(), kind: if c.network { Kind::Network } else { Kind::Bluetooth }, alsa_card: None, card: c.id.clone(), hid: None, chip: None, profile: None, preview: false, about: None }).collect()
}

/// Network devices in use, listed from the start: the sound server only has them once their connection runs.
pub fn from_network(targets: &[crate::net::Target], have: &[Device]) -> Vec<Device> {
    let mut v: Vec<Device> = vec![];
    for t in targets.iter().filter(|t| t.used != crate::net::Use::Off) {
        let card = format!("net:{}", t.device_node());
        if have.iter().chain(&v).any(|d| d.card == card) { continue; }
        v.push(Device { key: format!("card:{card}"), title: t.device_name(), kind: Kind::Network, alsa_card: None, card, hid: None, chip: None, profile: None, preview: false, about: None });
    }
    v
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
        if p.matches.iter().any(|m| m.bus == "usb-audio") { dev.title = p.title(); }
        dev.profile = Some(Arc::new(p.clone()));
    }
    // "sound card" says nothing new about built-in or HDMI sound
    if let Some(k) = dev.profile.as_ref().and_then(|p| Kind::named(&p.kind)) && (k != Kind::Usb || dev.kind.type_name() != "sound-card") { dev.kind = k; }
}

/// A USB sound device without a control interface is still recognised by its ids.
fn usb_audio(vid: &str, pid: &str, name: &str) -> Option<Detected> { Some(Detected { bus: "usb-audio".into(), vid: Some(vid.to_uppercase()), pid: Some(pid.to_uppercase()), name: name.into(), ..Default::default() }) }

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
        let mut d = Device { key: format!("card:{}", id.trim()), title: name.clone(), kind: Kind::Other, alsa_card: Some(card), card: String::new(), hid: None, chip: None, profile: None, preview: false, about: None };
        if let Some((vid, pid)) = usb.as_deref().and_then(|u| u.trim().split_once(':')) {
            d.key = format!("usb:{vid}:{pid}");
            d.kind = guess_kind(&name);
            d.chip = usb_audio(vid, pid, &name);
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

/// Names of the monitors on an HDMI card, one per socket (empty: nothing connected). Two of the same model get a number.
#[cfg(target_os = "linux")]
pub fn monitor_names(card: u32) -> Vec<String> {
    (0..64).map_while(|n| std::fs::read_to_string(format!("/proc/asound/card{card}/eld#0.{n}")).ok()).filter_map(|t| monitor(&t)).collect::<Vec<_>>().number()
}
#[cfg(target_os = "linux")]
trait Number { fn number(self) -> Self; }
#[cfg(target_os = "linux")]
impl Number for Vec<String> {
    fn number(self) -> Self {
        self.iter().enumerate().map(|(i, n)| if n.is_empty() || self.iter().filter(|x| *x == n).count() < 2 { n.clone() } else { format!("{n} ({})", self[..=i].iter().filter(|x| *x == n).count()) }).collect()
    }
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
        let mut d = Device { key: format!("card:{}", c.id), title: c.name.clone(), kind: Kind::Other, alsa_card: None, card: c.id.clone(), hid: None, chip: None, profile: None, preview: false, about: None };
        let mut parent = String::new();
        if let (Some(v), Some(p)) = (part("VID_"), part("PID_")) {
            parent = format!("{v}:{p}");
            d.key = format!("usb:{}", parent.to_lowercase());
            d.kind = guess_kind(&c.name);
            d.chip = usb_audio(&v, &p, &c.name);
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
    fn what_can_be_worn() {
        let dev = |name: &str, p: Option<Profile>| { let mut d = Device::preview(&p.clone().unwrap_or_default()); if p.is_none() { d.profile = None; d.kind = guess_kind(name); } d };
        assert_eq!(dev("HS70 BLUETOOTH Gaming Headset", None).wear(), ["headset", "over-ear"]);
        assert_eq!(dev("USB Earphones", None).wear(), ["in-ear"]);
        assert_eq!(dev("Sound Blaster X7", None).wear().len(), 3);
        let p = Profile { kind: "headset".into(), wear: vec!["headset".into(), "nonsense".into()], ..Default::default() };
        let d = dev("", Some(p));
        assert!(d.kind == Kind::Headset && d.wear() == ["headset"]);
    }
    #[test]
    fn realtek_ids_are_model_numbers() {
        assert_eq!(codec_name("Realtek", "0897"), "ALC897");
        assert_eq!(codec_name("Realtek", "1220"), "ALC1220");
        assert_eq!(vendor_name("10ec"), "Realtek");
        assert_eq!(usb_brand("041e"), Some("Creative Labs"));
        assert_eq!(usb_brand("FFFF"), None);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn monitors_are_counted_per_socket() {
        assert_eq!(monitor("monitor_present\t\t1\ncodec_dev_id\t\t0x0\nmonitor_name\t\tVG275\n").as_deref(), Some("VG275"));
        assert_eq!(monitor("monitor_present\t\t0\ncodec_dev_id\t\t0x1\n"), None);
        assert_eq!(monitor("monitor_present\t\t0\n").as_deref(), Some(""));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn equal_monitors_get_a_number() { assert_eq!(vec!["Dell".to_string(), "Asus".into(), "Dell".into(), String::new(), String::new()].number(), ["Dell (1)", "Asus", "Dell (2)", "", ""]); }
    #[test]
    fn duplicate_devices_get_their_own_key() {
        let d = |k: &str| Device { key: k.into(), title: String::new(), kind: Kind::Usb, alsa_card: None, card: String::new(), hid: None, chip: None, profile: None, preview: false, about: None };
        let keys: Vec<_> = unique_keys(vec![d("a"), d("a"), d("a"), d("b")]).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, ["a", "a#2", "a#3", "b"]);
    }
}
