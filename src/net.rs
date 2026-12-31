//! Wi-Fi streaming: finding what can play or send sound on the home network, and letting other AudioDecks find this one.
//!
//! Only searches while asked to (the Wi-Fi streaming page is open), and only announces this computer while the user lets it.
//! Ways of finding: mDNS for AudioDecks, Chromecasts and AirPlay speakers; SSDP for Sonos and DLNA players; VBAN by listening for streams sent here.

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// AudioDeck's own service; its port is where it takes sound from other AudioDecks (as VBAN).
pub const SERVICE: &str = "_audiodeck._udp.local.";
pub const AUDIODECK_PORT: u16 = 6981;
/// Where VBAN programs such as Voicemeeter send to.
pub const VBAN_PORT: u16 = 6980;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind { AudioDeck, Chromecast, AirPlay, Sonos, Dlna, Vban, /// Several live Cast speakers as one output; the user builds it, nothing finds it.
    Theater }
impl Kind {
    /// AudioDeck itself sends the sound, so it plays only while the window is open. The others PipeWire sends.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn fed(self) -> bool { !matches!(self, Kind::AudioDeck | Kind::Vban) }
    pub const ALL: [Kind; 7] = [Kind::AudioDeck, Kind::Chromecast, Kind::AirPlay, Kind::Sonos, Kind::Dlna, Kind::Vban, Kind::Theater];
    pub fn name(self) -> &'static str { match self { Kind::AudioDeck => "AudioDeck", Kind::Chromecast => "Chromecast", Kind::AirPlay => "AirPlay", Kind::Sonos => "Sonos", Kind::Dlna => "DLNA", Kind::Vban => "VBAN", Kind::Theater => "Speaker group" } }
    pub fn icon(self) -> &'static str { match self { Kind::AudioDeck => "Laptop", Kind::Chromecast => "CastAudio", Kind::AirPlay => "SpeakerWireless", Kind::Sonos => "SpeakerWireless", Kind::Dlna => "Television", Kind::Vban => "LanConnect", Kind::Theater => "SpeakerMultiple" } }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub kind: Kind,
    /// Stays the same while it is on the network: the mDNS name, UPnP UDN or VBAN sender and stream.
    pub id: String,
    pub name: String,
    /// Model or program, when it says.
    pub what: String,
    pub addr: IpAddr,
    pub port: u16,
    pub seen: Instant,
    /// What it says about itself on the network (mDNS TXT).
    pub info: BTreeMap<String, String>,
}

/// What a Chromecast says it can do: a bit each for a picture and for being a group.
fn can(info: &BTreeMap<String, String>, bit: u32) -> bool { info.get("ca").and_then(|c| c.parse::<u64>().ok()).is_some_and(|c| c & bit as u64 != 0) }
impl Found {
    /// A group or stereo pair made in Google Home.
    pub fn zone(&self) -> bool { self.kind == Kind::Chromecast && can(&self.info, 32) }
    /// The device's own number, written the same way everywhere.
    pub fn number(&self) -> String { self.info.get("id").map(|x| x.replace('-', "").to_lowercase()).unwrap_or_default() }
}

/// Speakers that Google Home plays together: a group, or a stereo pair.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Zone { pub pair: bool, /// Id and name of each speaker.
    pub inside: Vec<(String, String)> }

/// What was found so far. A thread per way of finding fills it while `on`.
#[derive(Default)]
struct Shared { found: Mutex<BTreeMap<(Kind, String), Found>>, /// Google's groups and stereo pairs, by mDNS name: who is in them.
    zones: Mutex<BTreeMap<String, Zone>>, on: AtomicBool, errors: Mutex<Vec<String>>, me: Mutex<Option<String>> }

pub struct Finder {
    shared: Arc<Shared>,
    mdns: Option<ServiceDaemon>,
    /// Our own announcement, while visible.
    me: Option<String>,
    /// The search ends by itself at this time.
    until: Option<Instant>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// This computer's name, as people know it.
pub fn computer_name() -> String {
    #[cfg(unix)]
    {
        let mut b = [0u8; 256];
        if unsafe { libc::gethostname(b.as_mut_ptr() as *mut libc::c_char, b.len()) } == 0 {
            let n = String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).to_string();
            if !n.is_empty() { return n; }
        }
    }
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "AudioDeck".into())
}

impl Finder {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Finder { Finder { shared: Default::default(), mdns: None, me: None, until: None, wake: Arc::new(wake) } }

    fn daemon(&mut self) -> Option<&ServiceDaemon> {
        if self.mdns.is_none() {
            match ServiceDaemon::new() { Ok(d) => self.mdns = Some(d), Err(e) => self.shared.errors.lock().unwrap().push(format!("Network search isn't possible: {e}")) }
        }
        self.mdns.as_ref()
    }

    /// Let other AudioDecks find this computer, or stop.
    pub fn visible(&mut self, on: bool) {
        if on == self.me.is_some() { return; }
        if !on {
            if let (Some(d), Some(me)) = (&self.mdns, self.me.take()) { let _ = d.unregister(&me); }
            *self.shared.me.lock().unwrap() = None;
            return;
        }
        let name = computer_name();
        let host = format!("{}.local.", name.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-"));
        let os = if cfg!(windows) { "windows" } else { "linux" };
        let props = [("app", "AudioDeck"), ("version", env!("AUDIODECK_VERSION")), ("os", os)];
        let Some(d) = self.daemon() else { return };
        match ServiceInfo::new(SERVICE, &name, &host, "", AUDIODECK_PORT, &props[..]).map(|i| i.enable_addr_auto()) {
            Ok(info) => { let full = info.get_fullname().to_string(); if d.register(info).is_ok() { *self.shared.me.lock().unwrap() = Some(full.clone()); self.me = Some(full); } }
            Err(e) => self.shared.errors.lock().unwrap().push(format!("Can't show this computer on the network: {e}")),
        }
    }

    /// Start or stop searching. What was found stays until the next search.
    pub fn search(&mut self, on: bool) {
        if on == self.shared.on.load(Ordering::Relaxed) { return; }
        self.shared.on.store(on, Ordering::Relaxed);
        if !on {
            if let Some(d) = &self.mdns { for ty in MDNS { let _ = d.stop_browse(ty.0); } }
            return;
        }
        self.shared.found.lock().unwrap().clear();
        self.shared.errors.lock().unwrap().clear();
        // groups may have changed since
        self.shared.zones.lock().unwrap().clear();
        if let Some(d) = self.daemon().cloned() {
            for (ty, kind) in MDNS {
                let Ok(rx) = d.browse(ty) else { continue };
                let (shared, wake) = (self.shared.clone(), self.wake.clone());
                std::thread::spawn(move || {
                    while let Ok(ev) = rx.recv() {
                        match ev {
                            ServiceEvent::ServiceResolved(i) => {
                                if shared.me.lock().unwrap().as_deref() == Some(i.get_fullname()) { continue; }
                                if let Some(mut f) = from_mdns(kind, &i) {
                                    // a group says who is in it when asked; asking doesn't disturb what it plays
                                    if f.zone() && !shared.zones.lock().unwrap().contains_key(&f.id) {
                                        shared.zones.lock().unwrap().insert(f.id.clone(), Zone::default());
                                        let (shared, wake, f) = (shared.clone(), wake.clone(), f.clone());
                                        std::thread::spawn(move || {
                                            let z = crate::cast::zone(&f.addr.to_string(), f.port);
                                            let mut all = shared.zones.lock().unwrap();
                                            // no answer: the next search asks again
                                            match z { Some(z) => { all.insert(f.id, z); } None => { all.remove(&f.id); } }
                                            wake();
                                        });
                                    }
                                    let mut all = shared.found.lock().unwrap();
                                    // an answer may carry only the IPv6 address; the IPv4 one people know stays
                                    if let Some(old) = all.get(&(kind, f.id.clone())) && old.addr.is_ipv4() && f.addr.is_ipv6() { f.addr = old.addr; }
                                    all.insert((kind, f.id.clone()), f);
                                    wake();
                                }
                            }
                            ServiceEvent::ServiceRemoved(_, full) => { shared.found.lock().unwrap().remove(&(kind, full)); wake(); }
                            ServiceEvent::SearchStopped(_) => break,
                            _ => {}
                        }
                    }
                });
            }
        }
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        std::thread::spawn(move || ssdp(&shared, &*wake));
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        std::thread::spawn(move || vban(&shared, &*wake));
    }
    /// Search for a few seconds, then stop: nothing runs in the background afterwards.
    pub fn detect(&mut self, secs: u64) { self.search(false); self.search(true); self.until = Some(Instant::now() + Duration::from_secs(secs)); }
    /// Ends the search when its time is up. Returns how long it still runs.
    pub fn tick(&mut self) -> Option<Duration> {
        let left = self.until?.checked_duration_since(Instant::now());
        if left.is_none() { self.until = None; self.search(false); }
        left
    }
    pub fn searching(&self) -> bool { self.shared.on.load(Ordering::Relaxed) }
    pub fn found(&self) -> Vec<Found> { self.shared.found.lock().unwrap().values().cloned().collect() }
    pub fn zone(&self, f: &Found) -> Zone { self.shared.zones.lock().unwrap().get(&f.id).cloned().unwrap_or_default() }
    pub fn errors(&self) -> Vec<String> { self.shared.errors.lock().unwrap().clone() }
}
impl Drop for Finder { fn drop(&mut self) { self.search(false); self.visible(false); if let Some(d) = &self.mdns { let _ = d.shutdown(); } } }

const MDNS: [(&str, Kind); 3] = [(SERVICE, Kind::AudioDeck), ("_googlecast._tcp.local.", Kind::Chromecast), ("_raop._tcp.local.", Kind::AirPlay)];

fn from_mdns(kind: Kind, i: &ServiceInfo) -> Option<Found> {
    let addr = i.get_addresses_v4().into_iter().next().map(|a| IpAddr::V4(*a)).or_else(|| i.get_addresses().iter().next().copied())?;
    let full = i.get_fullname();
    let instance = full.strip_suffix(i.get_type()).unwrap_or(full).trim_end_matches('.').to_string();
    let txt = |k: &str| i.get_property_val_str(k).map(str::to_string).filter(|s| !s.is_empty());
    let (name, what) = match kind {
        // "fn" is the name people gave it, "md" the model
        Kind::Chromecast => (txt("fn").unwrap_or(instance), txt("md").unwrap_or_default()),
        // AirPlay speakers are named "<hardware address>@<name>"
        Kind::AirPlay => (instance.split_once('@').map_or(instance.clone(), |x| x.1.to_string()), txt("am").unwrap_or_default()),
        _ => (instance, [txt("os").map(|o| if o == "windows" { "Windows" } else { "Linux" }.to_string()), txt("version").map(|v| format!("AudioDeck {v}"))].into_iter().flatten().collect::<Vec<_>>().join(" · ")),
    };
    let info = i.get_properties().iter().map(|p| (p.key().to_string(), p.val_str().to_string())).collect();
    let what = if kind == Kind::Chromecast && what == "Google Cast Group" { "Google group".into() } else { what };
    Some(Found { kind, id: full.to_string(), name: unescape(&name), what, addr, port: i.get_port(), seen: Instant::now(), info })
}
/// mDNS names may carry "\032" for a space and similar.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars().peekable();
    while let Some(x) = c.next() {
        if x != '\\' { out.push(x); continue; }
        let d: String = std::iter::from_fn(|| c.next_if(|y| y.is_ascii_digit())).take(3).collect();
        if d.len() == 3 && let Ok(n) = d.parse::<u8>() { out.push(n as char); } else { out.push_str(&d); if d.is_empty() && let Some(y) = c.next() { out.push(y); } }
    }
    out
}

// ---- DLNA: ask who can render media, then read each one's description for its name
const SSDP: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
fn ssdp(shared: &Shared, wake: &dyn Fn()) {
    let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return };
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    let ask = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
    let mut asked = Instant::now() - Duration::from_secs(60);
    let mut known: BTreeMap<String, ()> = BTreeMap::new();
    let mut buf = [0u8; 2048];
    while shared.on.load(Ordering::Relaxed) {
        if asked.elapsed() > Duration::from_secs(15) { let _ = s.send_to(ask.as_bytes(), SSDP); asked = Instant::now(); }
        let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
        let text = String::from_utf8_lossy(&buf[..n]);
        let head = |k: &str| text.lines().find_map(|l| l.split_once(':').filter(|x| x.0.trim().eq_ignore_ascii_case(k)).map(|x| x.1.trim().to_string()));
        let (Some(at), Some(usn)) = (head("LOCATION"), head("USN")) else { continue };
        let id = usn.split("::").next().unwrap_or(&usn).to_string();
        if known.insert(id.clone(), ()).is_some() { continue; }
        // the description is a small XML file on the player itself
        let xml = ureq::get(&at).config().timeout_global(Some(Duration::from_secs(3))).build().call().ok().and_then(|mut r| r.body_mut().with_config().limit(256 * 1024).read_to_string().ok()).unwrap_or_default();
        let Some(f) = describe(&xml, &at, &id, from.ip()) else { continue };
        shared.found.lock().unwrap().insert((f.kind, id), f);
        wake();
    }
}
/// What a player's description says about it.
fn describe(xml: &str, at: &str, id: &str, ip: IpAddr) -> Option<Found> {
    let tag = |t: &str| xml.split_once(&format!("<{t}>")).and_then(|x| x.1.split_once(&format!("</{t}>"))).map(|x| x.0.trim().to_string()).filter(|x| !x.is_empty());
    let name = tag("friendlyName").unwrap_or_else(|| ip.to_string());
    let what = [tag("manufacturer"), tag("modelName")].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let port = at.split("://").nth(1).and_then(|x| x.split('/').next()).and_then(|x| x.rsplit_once(':')).and_then(|x| x.1.parse().ok()).unwrap_or(80);
    // Chromecasts answer here too; they are listed as Chromecasts already
    if xml.contains("Google Inc.") && what.contains("Chromecast") { return None; }
    // where to tell it what to play: the AVTransport service's control address
    let control = xml.split("<service>").find(|s| s.contains("AVTransport")).and_then(|s| s.split_once("<controlURL>")).and_then(|x| x.1.split_once("</controlURL>")).map(|x| x.0.trim().to_string());
    let control = control?;
    let base = at.split("://").nth(1).and_then(|x| x.split('/').next()).map(|h| format!("http://{h}")).unwrap_or_default();
    let control = if control.starts_with("http") { control } else { format!("{base}/{}", control.trim_start_matches('/')) };
    let info = BTreeMap::from([("control".to_string(), control)]);
    // Sonos speaks the same UPnP, but people know a speaker by its room
    let sonos = tag("manufacturer").is_some_and(|m| m.starts_with("Sonos"));
    let (kind, name) = if sonos { (Kind::Sonos, tag("roomName").unwrap_or(name)) } else { (Kind::Dlna, name) };
    let what = if sonos { tag("modelName").unwrap_or(what) } else { what };
    Some(Found { kind, id: id.into(), name: xml_text(&name), what: xml_text(&what), addr: ip, port, seen: Instant::now(), info })
}
pub fn xml_text(s: &str) -> String { s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'") }

// ---- VBAN: senders don't announce themselves, so listen for what is sent to this computer
fn vban(shared: &Shared, wake: &dyn Fn()) {
    let s = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, VBAN_PORT)) {
        Ok(s) => s,
        Err(_) => { shared.errors.lock().unwrap().push(format!("VBAN: port {VBAN_PORT} is used by another program, so VBAN senders can't be found here.")); return; }
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    let mut buf = [0u8; 1500];
    while shared.on.load(Ordering::Relaxed) {
        if let Ok((n, from)) = s.recv_from(&mut buf) && let Some((stream, rate, channels)) = vban_header(&buf[..n]) {
            let id = format!("{}/{stream}", from.ip());
            let mut f = shared.found.lock().unwrap();
            let new = !f.contains_key(&(Kind::Vban, id.clone()));
            f.insert((Kind::Vban, id.clone()), Found { kind: Kind::Vban, id, name: stream.clone(), what: format!("{channels} channel{} · {} kHz", if channels == 1 { "" } else { "s" }, rate as f32 / 1000.0), addr: from.ip(), port: from.port(), seen: Instant::now(), info: BTreeMap::new() });
            if new { wake(); }
        }
        // a sender that stopped is gone after a few seconds
        let mut f = shared.found.lock().unwrap();
        let before = f.len();
        f.retain(|k, v| k.0 != Kind::Vban || v.seen.elapsed() < Duration::from_secs(5));
        if f.len() != before { wake(); }
    }
}
const VBAN_RATES: [u32; 21] = [6000, 12000, 24000, 48000, 96000, 192000, 384000, 8000, 16000, 32000, 64000, 128000, 256000, 512000, 11025, 22050, 44100, 88200, 176400, 352800, 705600];
/// An audio packet: "VBAN", rate and sub-protocol, samples, channels, format, stream name.
pub fn vban_header(b: &[u8]) -> Option<(String, u32, u8)> {
    if b.len() < 28 || &b[..4] != b"VBAN" || b[4] & 0xE0 != 0 { return None; }
    let rate = *VBAN_RATES.get((b[4] & 0x1F) as usize)?;
    let name = String::from_utf8_lossy(&b[8..24]).trim_end_matches('\0').trim().to_string();
    Some((if name.is_empty() { "VBAN stream".into() } else { name }, rate, b[6] + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_vban_and_names() {
        let mut p = b"VBAN".to_vec();
        p.extend([3, 255, 1, 1]);
        p.extend(b"Stream1\0\0\0\0\0\0\0\0\0");
        p.extend([0; 4]);
        assert_eq!(vban_header(&p), Some(("Stream1".into(), 48000, 2)));
        p[4] = 0x60; // a service packet, not sound
        assert_eq!(vban_header(&p), None);
        assert_eq!(unescape(r"Living\032Room"), "Living Room");
        assert_eq!(unescape(r"a\.b"), "a.b");
    }
    #[test]
    fn knows_sonos_by_its_room() {
        let xml = |maker: &str, room: &str| format!("<root><device><friendlyName>192.0.2.5 - Example One</friendlyName><manufacturer>{maker}</manufacturer><modelName>Example One</modelName>{room}<serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/MediaRenderer/AVTransport/Control</controlURL></service></serviceList></device></root>");
        let ip = "192.0.2.5".parse().unwrap();
        let f = describe(&xml("Sonos, Inc.", "<roomName>Bed &amp; Bath</roomName>"), "http://192.0.2.5:1400/xml/device_description.xml", "uuid:x", ip).unwrap();
        assert_eq!((f.kind, f.name.as_str(), f.port), (Kind::Sonos, "Bed & Bath", 1400));
        assert_eq!(f.info["control"], "http://192.0.2.5:1400/MediaRenderer/AVTransport/Control");
        let f = describe(&xml("Another", ""), "http://192.0.2.5:80/d.xml", "uuid:y", ip).unwrap();
        assert_eq!((f.kind, f.name.as_str(), f.what.as_str()), (Kind::Dlna, "192.0.2.5 - Example One", "Another Example One"));
        assert!(describe("<root/>", "http://192.0.2.5/", "uuid:z", ip).is_none());
    }
    /// Every way of sending has its own delay; what was once chosen by hand doesn't count any more.
    #[test]
    fn the_delay_belongs_to_the_format() {
        let mut t: Target = serde_json::from_str(r#"{"kind":"chromecast","name":"One","delay":50}"#).unwrap();
        assert_eq!((t.formats().len(), t.delay()), (2, Some(150)));
        t.set_format(1);
        assert_eq!(t.delay(), Some(10_000));
        let air = |cn: &str| Target { kind: "airplay".into(), info: BTreeMap::from([("cn".to_string(), cn.to_string())]), ..Default::default() }.formats();
        assert_eq!(["0,1", "1", "0", ""].map(|cn| (air(cn).len(), air(cn)[0].0)), [(1, "PCM"), (1, "ALAC"), (1, "PCM"), (1, "PCM")]);
        let of = |k: &str, u: Use| Target { kind: k.into(), used: u, ..Default::default() }.delay();
        assert_eq!([of("airplay", Use::Output), of("sonos", Use::Output), of("vban", Use::Input), of("vban", Use::Output)], [Some(1500), Some(10_000), Some(60), None]);
    }
    /// A new group plays the same sound everywhere; only as a home theater do its speakers get places.
    #[test]
    fn groups_and_home_theaters() {
        let m = |name: &str, what: &str| Member { name: name.into(), what: what.into(), place: WHOLE.0.into(), ..Default::default() };
        let mut t = Target { kind: "theater".into(), members: vec![m("One", "Speaker"), m("Shield", "Screen"), m("Two", "Speaker"), m("Three", "Speaker"), m("Four", "Speaker")], ..Default::default() };
        assert!(!t.theater() && t.channels().len() == 2);
        t.set_theater(true);
        assert_eq!(t.members.iter().map(|m| m.place.as_str()).collect::<Vec<_>>(), ["FL", "ALL", "FR", "RL", "RR"]);
        assert!(t.theater() && t.layout() == "4.0");
        t.set_theater(false);
        assert!(!t.theater() && t.members.iter().all(|m| m.place == "ALL"));
        // a group saved before this choice existed keeps its places
        t.members[0].place = "FL".into();
        assert!(t.theater());
    }
}

// ================================================================ network devices as sound devices
/// What a network device is used as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Use { #[default] Off, Output, Input }
impl Use { pub fn name(self) -> &'static str { match self { Use::Off => "Off", Use::Output => "Output", Use::Input => "Input" } } }

/// A speaker's place in a group: what the sound server calls it, PulseAudio's number for it, and its name.
pub const PLACES: [(&str, i32, &str); 13] = [("FL", 1, "Left"), ("FR", 2, "Right"), ("FC", 3, "Centre"), ("LFE", 7, "Subwoofer"), ("RL", 5, "Rear left"), ("RR", 6, "Rear right"),
    ("SL", 10, "Side left"), ("SR", 11, "Side right"), ("RC", 4, "Rear centre"), ("TFL", 45, "Top front left"), ("TFR", 46, "Top front right"), ("TRL", 48, "Top rear left"), ("TRR", 49, "Top rear right")];

/// Instead of a place: the whole sound, as every speaker of a multi-room group plays it.
pub const WHOLE: (&str, &str) = ("ALL", "Same sound (stereo)");

/// One speaker of a group.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Member {
    pub name: String,
    pub ip: String,
    pub port: u16,
    /// One of `PLACES`, or `WHOLE`.
    pub place: String,
    /// The device's own number, and what it is: "Google group", "Stereo pair", "Screen" or "Speaker".
    pub id: String,
    pub what: String,
    /// A Google group's speakers: id and name.
    pub inside: Vec<(String, String)>,
    /// Plays this many milliseconds later than the others, for a speaker that is quicker than they are.
    pub later: u32,
}

impl Member {
    pub fn of(f: &Found, z: &Zone) -> Member {
        let what = if z.pair { "Stereo pair" } else if f.zone() { "Google group" } else if can(&f.info, 1) { "Screen" } else { "Speaker" };
        Member { name: f.name.clone(), ip: f.addr.to_string(), port: f.port, id: f.number(), what: what.into(), inside: z.inside.clone(), ..Default::default() }
    }
    /// "Google group: One, Two".
    pub fn describe(&self) -> String { if self.inside.is_empty() || self.what == "Stereo pair" { self.what.clone() } else { format!("{}: {}", self.what, self.inside.iter().map(|i| i.1.as_str()).collect::<Vec<_>>().join(", ")) } }
    /// The same device, whatever its address. Names are only asked when a number is missing.
    pub fn same(&self, o: &Member) -> bool { if self.id.is_empty() || o.id.is_empty() { self.name == o.name } else { self.id == o.id } }
    /// A speaker that would play for both: it can only take one connection.
    pub fn shares(&self, o: &Member) -> Option<String> {
        let all = |m: &Member| { let mut v = m.inside.clone(); v.push((m.id.clone(), m.name.clone())); v };
        let theirs = all(o);
        all(self).into_iter().find(|a| !a.0.is_empty() && theirs.iter().any(|b| a.0 == b.0)).map(|a| a.1)
    }
}

/// A network device the user uses. It becomes a sound device of its own, listed under My devices.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Target {
    /// "audiodeck", "airplay", "chromecast", "sonos", "dlna" or "vban".
    pub kind: String,
    pub name: String,
    pub ip: String,
    pub port: u16,
    #[serde(rename = "use")]
    pub used: Use,
    /// Chromecast: play from a buffer, seconds behind, instead of live.
    pub buffered: bool,
    /// A speaker group: who plays which channel.
    pub members: Vec<Member>,
    /// A speaker group: its speakers have places, like a home theater. Otherwise all play the same sound.
    pub places: bool,
    /// A speaker group: stereo sound plays on all speakers, not only on the left and right one.
    pub fill: bool,
    /// What the device said about itself (AirPlay: transport, encryption, codecs; DLNA: where to control it).
    pub info: BTreeMap<String, String>,
}
impl Kind {
    pub fn id(self) -> &'static str { match self { Kind::AudioDeck => "audiodeck", Kind::Chromecast => "chromecast", Kind::AirPlay => "airplay", Kind::Sonos => "sonos", Kind::Dlna => "dlna", Kind::Vban => "vban", Kind::Theater => "theater" } }
    pub fn from_id(s: &str) -> Kind { Kind::ALL.into_iter().find(|k| k.id() == s).unwrap_or(Kind::Vban) }
    /// Whether this system can send to it.
    pub fn here(self) -> bool { true }
    /// What it can be used as. VBAN senders are found because they send here; a VBAN receiver is added by its address.
    pub fn uses(self) -> &'static [Use] {
        // Windows only takes inputs from a driver
        if cfg!(windows) { return &[Use::Off, Use::Output]; }
        match self { Kind::AudioDeck => &[Use::Off, Use::Output, Use::Input], Kind::Vban => &[Use::Off, Use::Output, Use::Input], _ => &[Use::Off, Use::Output] }
    }
}
impl Target {
    /// The same device, whatever its address today.
    pub fn key(&self) -> String { if self.kind == "vban" { format!("vban:{}:{}", self.ip, self.name) } else if self.kind == "theater" { format!("theater:{}", self.port) } else { format!("{}:{}", self.kind, self.name) } }
    /// The node name in the sound server. It doesn't say "audiodeck", so the sound server's list shows it as a device.
    pub fn node(&self) -> String { format!("wifi-stream.{}", self.key().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>()) }
    pub fn kind(&self) -> Kind { Kind::from_id(&self.kind) }
    /// The sound device it becomes: an output of its own, or the shared input its sound arrives on.
    pub fn device_node(&self) -> String {
        match (self.used, self.kind()) { (Use::Input, Kind::Vban) => "wifi-stream.vban".into(), (Use::Input, _) => "wifi-stream.receive".into(), _ => self.node() }
    }
    pub fn device_name(&self) -> String {
        match (self.used, self.kind()) { (Use::Input, Kind::Vban) => "VBAN (Wi-Fi)".into(), (Use::Input, _) => "Other AudioDecks (Wi-Fi)".into(), (_, Kind::Theater) => self.name.clone(), _ => format!("{} ({})", self.name, self.kind().name()) }
    }
    pub fn from_found(f: &Found) -> Target { Target { kind: f.kind.id().into(), name: f.name.clone(), ip: f.addr.to_string(), port: f.port, used: Use::Off, info: f.info.clone(), ..Default::default() } }
    /// Sent live (Google's Cast Streaming; as Opus, on Windows as AAC).
    pub fn live(&self) -> bool { self.kind() == Kind::Theater || self.kind() == Kind::Chromecast && !self.buffered }
    /// How far behind the computer it plays, in milliseconds. It belongs to the way of sending; nobody has to choose it.
    /// None: the other side decides.
    pub fn delay(&self) -> Option<u32> { self.delay_as(self.format_now()) }
    /// The delay it would have with this entry of `formats`.
    pub fn delay_as(&self, format: usize) -> Option<u32> {
        let d = &crate::components::network::data().delay;
        Some(match self.kind() {
            Kind::Chromecast if format == 1 => d.buffered,
            // a Google group passes the sound on to its speakers, which takes time of its own
            Kind::Theater if self.members.iter().any(|m| m.what == "Google group" || m.what == "Stereo pair") => d.live_to_group,
            Kind::Chromecast if can(&self.info, 32) => d.live_to_group,
            Kind::Theater => d.own_group,
            Kind::Chromecast => d.live,
            Kind::AirPlay => d.airplay,
            Kind::Sonos | Kind::Dlna => d.buffered,
            // what comes in is held here; what goes out is held by the other computer
            Kind::AudioDeck | Kind::Vban if self.used == Use::Input => d.receive,
            _ => return None,
        })
    }
    /// The formats this speaker takes and AudioDeck can send: what is kept, and the name.
    pub fn formats(&self) -> Vec<(&'static str, &'static str)> {
        match self.kind() {
            Kind::Theater => vec![("live", LIVE)],
            Kind::Chromecast => vec![("live", LIVE), ("buffered", "Like VLC · WAV")],
            Kind::Sonos | Kind::Dlna => vec![("", "Buffered · WAV")],
            Kind::AirPlay => {
                let cn = self.info.get("cn").cloned().unwrap_or_default();
                let has = |v: &str| cn.split(',').any(|x| x.trim() == v);
                // nobody has to choose: PCM is what nearly all take, ALAC for those that only take that
                vec![if has("1") && !has("0") { ("ALAC", "ALAC · lossless") } else { ("PCM", "PCM · uncompressed") }]
            }
            Kind::AudioDeck | Kind::Vban => vec![("", "PCM · uncompressed")],
        }
    }
    /// Which of `formats` is in use.
    pub fn format_now(&self) -> usize { (self.kind() == Kind::Chromecast && self.buffered) as usize }
    pub fn set_format(&mut self, i: usize) { self.buffered = self.kind() == Kind::Chromecast && i == 1; }
    pub fn theater(&self) -> bool { self.places || self.members.iter().any(|m| m.place != WHOLE.0) }
    /// Turns a plain group into a home theater or back. Single speakers get a first place each, which the user can change;
    /// screens and Google groups keep the whole sound.
    pub fn set_theater(&mut self, on: bool) {
        self.places = on;
        let single = |m: &Member| m.inside.is_empty() && m.what != "Screen";
        let guess: &[&str] = match self.members.iter().filter(|m| single(m)).count() { 4 => &["FL", "FR", "RL", "RR"], 5 => &["FL", "FR", "FC", "RL", "RR"], _ => &PLACES.map(|p| p.0) };
        let mut guess = guess.iter();
        for m in &mut self.members { m.place = if on && single(m) { guess.next().unwrap_or(&WHOLE.0) } else { WHOLE.0 }.to_string(); }
    }
    /// A group's channels: the places that are taken, in the sound server's order.
    pub fn channels(&self) -> Vec<(&'static str, i32, &'static str)> {
        let whole = self.members.iter().any(|m| m.place == WHOLE.0);
        PLACES.into_iter().filter(|p| self.members.iter().any(|m| m.place == p.0) || whole && matches!(p.0, "FL" | "FR")).collect()
    }
    /// "5.1", "7.1.2": speakers around, subwoofers, speakers above.
    pub fn layout(&self) -> String {
        if !self.members.is_empty() && self.members.iter().all(|m| m.place == WHOLE.0) { return "Same sound everywhere".into(); }
        let c = self.channels();
        let (sub, top) = (c.iter().filter(|p| p.0 == "LFE").count(), c.iter().filter(|p| p.0.starts_with('T')).count());
        format!("{}.{sub}{}", c.len() - sub - top, if top > 0 { format!(".{top}") } else { String::new() })
    }
}

/// Windows brings an encoder for AAC and none for Opus; Chromecasts take both.
const LIVE: &str = if cfg!(windows) { "Live · AAC" } else { "Live · Opus" };

/// VBAN stream names are at most 16 bytes.
pub fn vban_name(s: &str) -> String { s.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(16).collect() }
fn quote(s: &str) -> String { s.replace(['"', '\\'], "") }

/// PipeWire's AirPlay sender for one speaker, fed from the output AudioDeck made for it. Started only while it plays.
pub fn airplay_modules(t: &Target) -> String {
    // what the speaker said it takes; PipeWire speaks these encryptions
    let get = |k: &str| t.info.get(k).cloned().unwrap_or_default();
    let has = |k: &str, v: &str| get(k).split(',').any(|x| x.trim() == v);
    let transport = if get("tp").to_uppercase().contains("UDP") { "udp" } else { "tcp" };
    let enc = if has("et", "1") { "RSA" } else if has("et", "4") { "auth_setup" } else { "none" };
    let codec = t.formats()[t.format_now()].0;
    let (node, name) = (t.node(), quote(&t.name));
    format!("  {{ name = libpipewire-module-raop-sink\n    args = {{ raop.ip = \"{}\" raop.port = {} raop.name = \"{name}\" raop.hostname = \"{name}\" raop.transport = {transport} raop.encryption.type = {enc} raop.audio.codec = {codec} raop.latency.ms = {}\n      stream.props = {{ node.name = \"audiodeck-airplay-{node}\" node.description = \"AudioDeck: {name}\" media.class = Audio/Sink node.virtual = true }} }} }}\n\
  {{ name = libpipewire-module-loopback\n    args = {{ audio.position = [ FL FR ]\n      capture.props = {{ target.object = \"audiodeck-cast-{node}\" node.dont-reconnect = true }}\n      playback.props = {{ target.object = \"audiodeck-airplay-{node}\" node.dont-reconnect = true }} }} }}\n", t.ip, t.port, t.delay().unwrap_or(0))
}

/// An input that is always there, fed by a VBAN receiver on `port`.
fn vban_input(s: &mut String, node: &str, name: &str, port: u16, delay: u32) {
    let inner = format!("audiodeck-in-{port}");
    s.push_str(&format!("  {{ name = libpipewire-module-loopback\n    args = {{ node.description = \"{name}\" audio.position = [ FL FR ]\n      capture.props = {{ node.name = \"{inner}\" media.class = Audio/Sink node.description = \"AudioDeck: {name}\" }}\n      playback.props = {{ node.name = \"{node}\" node.description = \"{name}\" media.class = Audio/Source audiodeck.network = \"input\" }} }}\n    flags = [ nofail ] }}\n"));
    s.push_str(&format!("  {{ name = libpipewire-module-vban-recv\n    args = {{ source.ip = \"0.0.0.0\" source.port = {port} sess.latency.msec = {delay}\n      stream.props = {{ node.name = \"audiodeck-vban-{port}\" target.object = \"{inner}\" }} }}\n    flags = [ nofail ] }}\n"));
}

/// PipeWire modules that make each used device a sound device. Chromecast and DLNA are fed by AudioDeck itself (`cast`), from a plain output made here.
pub fn pipewire_modules(targets: &[Target], receive: bool) -> String {
    let mut s = String::new();
    for t in targets.iter().filter(|t| t.used == Use::Output) {
        let kind = t.kind();
        let props = format!("node.name = \"{}\" node.description = \"{}\" media.class = Audio/Sink audiodeck.network = \"{}\" device.icon-name = \"network-wireless\"", t.node(), quote(&t.device_name()), t.kind);
        let places = if kind == Kind::Theater { t.channels().iter().map(|c| c.0).collect::<Vec<_>>().join(" ") } else { "FL FR".into() };
        if places.is_empty() { continue; }
        match kind {
            Kind::AudioDeck | Kind::Vban => s.push_str(&format!("  {{ name = libpipewire-module-vban-send\n    args = {{ destination.ip = \"{}\" destination.port = {} sess.name = \"{}\" audio.format = S16LE audio.rate = 48000 audio.channels = 2 audio.position = [ FL FR ]\n      stream.props = {{ {props} }} }}\n    flags = [ nofail ] }}\n",
                t.ip, if kind == Kind::AudioDeck { AUDIODECK_PORT } else { t.port }, vban_name(&computer_name()))),
            // a plain output; AudioDeck takes the sound from it and sends it on. The speaker itself is only woken while
            // something plays there (AirPlay: a sender is started then), so it doesn't chime whenever the computer starts.
            Kind::Chromecast | Kind::Sonos | Kind::Dlna | Kind::AirPlay | Kind::Theater => s.push_str(&format!("  {{ name = libpipewire-module-loopback\n    args = {{ node.description = \"{}\" audio.position = [ {places} ]\n      capture.props = {{ {props} }}\n      playback.props = {{ node.name = \"audiodeck-cast-{}\" media.class = Audio/Source node.description = \"AudioDeck: {}\" }} }}\n    flags = [ nofail ] }}\n",
                quote(&t.device_name()), t.node(), quote(&t.name))),
        }
    }
    let held = |k: Kind| targets.iter().find(|t| t.used == Use::Input && t.kind() == k).and_then(Target::delay).unwrap_or(60);
    // what other AudioDecks send here; what VBAN programs send here
    if receive || targets.iter().any(|t| t.used == Use::Input && t.kind() == Kind::AudioDeck) { vban_input(&mut s, "wifi-stream.receive", "Other AudioDecks (Wi-Fi)", AUDIODECK_PORT, held(Kind::AudioDeck)); }
    if targets.iter().any(|t| t.used == Use::Input && t.kind() == Kind::Vban) { vban_input(&mut s, "wifi-stream.vban", "VBAN (Wi-Fi)", VBAN_PORT, held(Kind::Vban)); }
    s
}

#[cfg(test)]
mod live {
    /// Prints the PipeWire modules for what is on this network now: `cargo test live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn modules_for_this_network() {
        let mut f = super::Finder::new(|| {});
        f.search(true);
        std::thread::sleep(std::time::Duration::from_secs(6));
        let t: Vec<_> = f.found().iter().map(|x| super::Target { used: super::Use::Output, ..super::Target::from_found(x) }).collect();
        for x in &t { eprintln!("{} {:?}", x.name, x.info); }
        std::fs::write(std::env::var("OUT").unwrap(), super::pipewire_modules(&t, true)).unwrap();
    }
}
