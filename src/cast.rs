//! Chromecast and DLNA, the way VLC does it: AudioDeck serves the sound itself as a stream on the home network
//! and tells the device to play that stream. The protocol part is the same on every system; the sound comes from
//! the output made for the device (Linux: a PipeWire output whose sound AudioDeck records), or on Windows from
//! everything the computer plays.
//!
//! Chromecasts get their sound live instead where they can (`streaming`); this way is what always works.
//! A device is only woken while something plays on its output, and let go after a minute of silence.

#[cfg(windows)]
mod aac;
#[cfg(any(windows, test))]
mod airplay;
mod streaming;

use crate::net::{Kind, Target};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const RATE: u32 = 48000;
const CHANNELS: u16 = 2;
/// 20 ms of sound.
const BLOCK: usize = (RATE as usize / 50) * CHANNELS as usize * 2;
/// Let the device go after this much silence.
const QUIET: Duration = Duration::from_secs(60);
/// After a failure, try again this much later.
const AGAIN: Duration = Duration::from_secs(3);

/// One sender per Chromecast or DLNA device in use.
#[derive(Default)]
pub struct Casts { running: HashMap<String, Running>, /// Why one doesn't play, by device, and since when.
    errors: Arc<Mutex<HashMap<String, (String, Instant)>>> }
struct Running {
    thread: Option<std::thread::JoinHandle<()>>,
    target: Target, stop: Arc<AtomicBool>, delay: Arc<AtomicU32>,
    /// Of a group's speakers: how much later each plays.
    trims: Arc<Vec<AtomicU32>>,
    /// One, or one for each speaker of a group.
    status: Arc<Vec<Mutex<Status>>>,
}

/// How a device is doing, for the user to see.
#[derive(Debug, Clone, Default)]
pub struct Status {
    pub live: bool, pub playing: bool,
    /// Milliseconds behind the computer.
    pub delay: u32,
    /// Pieces of the last ten seconds that came too late to be heard, and how many there were.
    pub late: u32, pub of: u32,
    pub note: String,
    /// It isn't where it was: a search may find it at a new address.
    pub lost: bool,
}

/// Why playing didn't start.
pub enum Fail { /// This device can't do it this way.
    Refused(String), /// Not now; trying again may work.
    Now(String) }
impl Fail { fn text(self) -> String { match self { Fail::Refused(e) | Fail::Now(e) => e } } }

fn loud(block: &[u8]) -> bool { block.chunks_exact(2).any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 16) }

impl Casts {
    /// Start what is new, stop what is gone. Cheap to call often.
    pub fn follow(&mut self, targets: &[Target]) {
        let want: Vec<&Target> = targets.iter().filter(|t| t.used == crate::net::Use::Output && t.kind().here() && (cfg!(windows) || !matches!(t.kind(), Kind::AudioDeck | Kind::Vban)) && (t.kind() != Kind::Theater || !t.members.is_empty())).collect();
        // what a running stream takes over by itself
        let fixed = |t: &Target| {
            let mut t = t.clone();
            // what a Chromecast says about itself changes with what it plays
            if t.kind() == Kind::Chromecast { t.info.clear(); }
            if t.kind() == Kind::Theater { t.name.clear(); for m in &mut t.members { (m.later, m.id, m.what, m.inside) = (0, String::new(), String::new(), vec![]); } }
            t
        };
        self.running.retain(|k, r| {
            let keep = want.iter().any(|w| w.key() == *k && fixed(w) == fixed(&r.target));
            if !keep { r.stop.store(true, Relaxed); }
            keep
        });
        for t in want {
            if let Some(r) = self.running.get(&t.key()) { r.delay.store(t.delay().unwrap_or(0), Relaxed); for (x, m) in r.trims.iter().zip(&t.members) { x.store(m.later, Relaxed); } continue; }
            let mut r = Running { thread: None, target: t.clone(), stop: Default::default(), delay: Arc::new(AtomicU32::new(t.delay().unwrap_or(0))),
                trims: Arc::new(t.members.iter().map(|m| AtomicU32::new(m.later)).collect()), status: Arc::new((0..t.members.len().max(1)).map(|_| Default::default()).collect()) };
            let (t2, s2, d2, x2, st2, errors) = (t.clone(), r.stop.clone(), r.delay.clone(), r.trims.clone(), r.status.clone(), self.errors.clone());
            r.thread = std::thread::Builder::new().name("cast".into()).spawn(move || {
                let mut failed = 0;
                while !s2.load(Relaxed) {
                    let begin = Instant::now();
                    let end = if t2.kind() == Kind::Theater { streaming::run_group(&t2, &format!("audiodeck-cast-{}", t2.node()), &s2, &d2, &x2, &st2) } else { run(&t2, &s2, &d2, &st2[0]) };
                    let Err(e) = end else { continue };
                    // its output isn't there yet, or went away with the sound server: that passes, so only what stays is worth telling
                    failed = if begin.elapsed() > AGAIN * 2 { 1 } else { failed + 1 };
                    if failed > 3 { errors.lock().unwrap().insert(t2.key(), (format!("{}: {e}", t2.name), Instant::now())); }
                    let wait = Instant::now();
                    while wait.elapsed() < AGAIN && !s2.load(Relaxed) { std::thread::sleep(Duration::from_millis(100)); }
                }
                errors.lock().unwrap().remove(&t2.key());
            }).ok();
            self.running.insert(t.key(), r);
        }
    }
    /// What keeps failing now.
    pub fn errors(&self) -> Vec<String> { self.errors.lock().unwrap().values().filter(|e| e.1.elapsed() < AGAIN * 2).map(|e| e.0.clone()).collect() }
    /// Lets every device go: each is told to stop, so none waits for sound that won't come. One that doesn't answer isn't waited for.
    pub fn close(&mut self) {
        for r in self.running.values() { r.stop.store(true, Relaxed); }
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_millis(2500) && self.running.values().any(|r| r.thread.as_ref().is_some_and(|t| !t.is_finished())) { std::thread::sleep(Duration::from_millis(20)); }
        self.running.clear();
    }
    /// Whether something in use isn't where it was.
    pub fn lost(&self) -> bool { self.running.values().any(|r| r.status.iter().any(|s| s.lock().unwrap().lost)) }
    pub fn status(&self, key: &str) -> Option<Status> { self.member_status(key, 0) }
    /// Of the speaker with this number in a group.
    pub fn member_status(&self, key: &str, i: usize) -> Option<Status> { self.running.get(key)?.status.get(i).map(|s| s.lock().unwrap().clone()) }
}
impl Drop for Casts { fn drop(&mut self) { for r in self.running.values() { r.stop.store(true, Relaxed); } } }

/// Records the device's output; while there is sound, the device plays it from our stream.
fn run(t: &Target, stop: &AtomicBool, delay: &AtomicU32, status: &Mutex<Status>) -> Result<(), String> {
    let source = format!("audiodeck-cast-{}", t.node());
    if matches!(t.kind(), Kind::AudioDeck | Kind::Vban) { return vban(t, &source, stop); }
    #[cfg(windows)]
    if t.kind() == Kind::AirPlay { return airplay_run(t, &source, stop, delay, status); }
    if t.kind() == Kind::Chromecast {
        if !t.buffered {
            match streaming::run(t, &source, stop, delay, status) {
                Ok(()) => return Ok(()),
                Err(Fail::Now(e)) => return Err(e),
                Err(Fail::Refused(e)) => *status.lock().unwrap() = Status { note: format!("Live doesn't work here: {e}. It plays Buffered instead."), ..Default::default() },
            }
        }
        // a delay this long can't be made up for by a video player
        streaming::tell_system(&t.node(), 0);
    }
    run_from(t, &source, stop)
}
/// AirPlay: the speaker is woken while there is sound, and let go after a minute of silence.
#[cfg(windows)]
fn airplay_run(t: &Target, source: &str, stop: &AtomicBool, delay: &AtomicU32, status: &Mutex<Status>) -> Result<(), String> {
    let mut block = [0u8; airplay::STEP * 4];
    let open = || Recorder::open_at(source, airplay::RATE);
    while !stop.load(Relaxed) {
        let mut rec = open()?;
        while !loud(&block) { if stop.load(Relaxed) { return Ok(()); } if !rec.read(&mut block) { return Err("the sound stopped".into()); } }
        drop(rec);
        let ms = delay.load(Relaxed);
        let failed = match airplay::Speaker::start(t, ms) {
            Ok(mut s) => {
                *status.lock().unwrap() = Status { playing: true, delay: ms, ..Default::default() };
                let mut rec = open()?;
                let mut heard = Instant::now();
                loop {
                    if stop.load(Relaxed) { return Ok(()); }
                    if !rec.read(&mut block) { break Some("the sound stopped".to_string()); }
                    if loud(&block) { heard = Instant::now(); }
                    if heard.elapsed() > QUIET { break None; }
                    if let Err(e) = s.send(&block) { break Some(e); }
                }
            }
            Err(e) => Some(e),
        };
        *status.lock().unwrap() = Status { note: failed.as_ref().map_or(String::new(), |e| format!("Doesn't play: {e}. Trying again in a minute.")), ..Default::default() };
        let begin = Instant::now();
        while failed.is_some() && begin.elapsed() < Duration::from_secs(60) && !stop.load(Relaxed) { std::thread::sleep(Duration::from_millis(100)); }
        block.fill(0);
    }
    Ok(())
}
/// To another computer, as VBAN: plain sound in small packets, sent only while there is some. (On Linux PipeWire does it.)
fn vban(t: &Target, source: &str, stop: &AtomicBool) -> Result<(), String> {
    let port = if t.kind() == Kind::AudioDeck { crate::net::AUDIODECK_PORT } else { t.port };
    let ip: IpAddr = t.ip.parse().map_err(|_| "no address".to_string())?;
    let to = UdpSocket::bind(if ip.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).map_err(|e| e.to_string())?;
    let name = crate::net::vban_name(&crate::net::computer_name());
    let mut rec = Recorder::open(source, CHANNELS as u8, VBAN_BLOCK)?;
    let mut block = [0u8; VBAN_BLOCK];
    let (mut number, mut heard): (u32, Option<Instant>) = (0, None);
    while !stop.load(Relaxed) {
        if !rec.read(&mut block) { return Err("the sound stopped".into()); }
        if loud(&block) { heard = Some(Instant::now()); }
        // a little silence after the end, so the other side runs empty without a click
        if heard.is_none_or(|h| h.elapsed() > Duration::from_secs(2)) { continue; }
        let _ = to.send_to(&vban_packet(&name, number, &block), (ip, port));
        number = number.wrapping_add(1);
    }
    Ok(())
}
/// 256 samples of 16 bit stereo: what fits into one network packet.
const VBAN_BLOCK: usize = 1024;
fn vban_packet(name: &str, number: u32, block: &[u8]) -> Vec<u8> {
    // 48 kHz is number 3 in VBAN's list; 1: 16 bit
    let mut p = b"VBAN".to_vec();
    p.extend([3, (block.len() / 4 - 1) as u8, CHANNELS as u8 - 1, 1]);
    let mut n = [0u8; 16];
    for (a, b) in n.iter_mut().zip(name.bytes()) { *a = b; }
    p.extend(n); p.extend(number.to_le_bytes()); p.extend(block);
    p
}
#[cfg(test)]
mod vban_tests {
    #[test]
    fn its_packets_are_understood() {
        let p = super::vban_packet("Desk", 7, &[1; super::VBAN_BLOCK]);
        assert_eq!((p.len(), p[5], p[7]), (28 + 1024, 255, 1));
        assert_eq!(p[24..28], [7, 0, 0, 0]);
        assert_eq!(crate::net::vban_header(&p), Some(("Desk".into(), 48000, 2)));
    }
}
fn run_from(t: &Target, source: &str, stop: &AtomicBool) -> Result<(), String> {
    let mut rec = Recorder::open(source, CHANNELS as u8, BLOCK)?;
    let listeners: Listeners = Default::default();
    let server = TcpListener::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
    let port = server.local_addr().map_err(|e| e.to_string())?.port();
    // a Chromecast that can't play live gets the usual buffer, not the short live delay
    let lead = t.delay_as(1).unwrap_or(0);
    let over = Over(Default::default());
    { let (l, o) = (listeners.clone(), over.0.clone()); std::thread::spawn(move || serve(server, l, lead, &o)); }
    let ip: IpAddr = t.ip.parse().map_err(|_| "no address".to_string())?;
    let url = format!("http://{}:{port}/audiodeck.wav", local_ip(ip).ok_or("not on the same network")?);
    let last_sound: Mutex<Option<Instant>> = Mutex::new(None);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        // talking to the device can wait on it; the sound must never wait on that, or the stream runs dry
        scope.spawn(|| {
            let mut session: Option<Session> = None;
            // after a failed start, wait before trying again
            let mut retry = Instant::now();
            while !stop.load(Relaxed) && !done.load(Relaxed) {
                let wanted = last_sound.lock().unwrap().is_some_and(|t| t.elapsed() < QUIET);
                match (&mut session, wanted) {
                    (None, true) if retry <= Instant::now() => {
                        session = Session::start(t, &url).map_err(|e| eprintln!("cast {}: {e}", t.name)).ok();
                        if session.is_none() { retry = Instant::now() + Duration::from_secs(15); }
                    }
                    (Some(_), false) => { if let Some(s) = session.take() { s.end(); } }
                    (Some(s), true) => if !s.alive() { session = None; *last_sound.lock().unwrap() = None; },
                    _ => {}
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            if let Some(s) = session { s.end(); }
        });
        let mut block = vec![0u8; BLOCK];
        let result = loop {
            if stop.load(Relaxed) { break Ok(()); }
            if !rec.read(&mut block) { break Err("the sound stopped".to_string()); }
            if loud(&block) { *last_sound.lock().unwrap() = Some(Instant::now()); }
            let data = Arc::new(block.clone());
            listeners.lock().unwrap().retain(|tx| !matches!(tx.try_send(data.clone()), Err(mpsc::TrySendError::Disconnected(_))));
        };
        done.store(true, Relaxed);
        result
    })
}

/// The address of this computer that the device can reach.
fn local_ip(to: IpAddr) -> Option<IpAddr> {
    let s = UdpSocket::bind(if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    s.connect((to, 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

// ---- the stream: an endless WAV file over HTTP, one copy per connection
type Listeners = Arc<Mutex<Vec<mpsc::SyncSender<Arc<Vec<u8>>>>>>;
/// `lead`: milliseconds of silence a device gets ahead when it connects; it plays this much later than the computer.
fn serve(server: TcpListener, listeners: Listeners, lead: u32, over: &AtomicBool) {
    if server.set_nonblocking(true).is_err() { return; }
    while !over.load(Relaxed) {
        let Ok((c, _)) = server.accept() else { std::thread::sleep(Duration::from_millis(100)); continue };
        if c.set_nonblocking(false).is_err() { continue; }
        let l = listeners.clone();
        std::thread::spawn(move || { let _ = client(c, l, lead); });
    }
    // the connections end with their sound
    listeners.lock().unwrap().clear();
}
/// Ends the server with the stream it is for, however that ends.
struct Over(Arc<AtomicBool>);
impl Drop for Over { fn drop(&mut self) { self.0.store(true, Relaxed); } }
#[cfg(test)]
mod serve_tests {
    use super::*;
    /// A device that is playing when its stream ends: its connection and the server both go.
    #[test]
    fn nothing_stays_after_a_stream() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = server.local_addr().unwrap();
        let (listeners, over): (Listeners, _) = (Default::default(), Over(Default::default()));
        let t = { let (l, o) = (listeners.clone(), over.0.clone()); std::thread::spawn(move || serve(server, l, 0, &o)) };
        let mut c = TcpStream::connect(at).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        c.write_all(b"GET /audiodeck.wav HTTP/1.1\r\n\r\n").unwrap();
        for _ in 0..100 { if !listeners.lock().unwrap().is_empty() { break; } std::thread::sleep(Duration::from_millis(20)); }
        assert_eq!(listeners.lock().unwrap().len(), 1);
        drop(over);
        t.join().unwrap();
        // its end arrives, instead of a wait without end
        let mut all = vec![];
        c.read_to_end(&mut all).unwrap();
        assert!(all.starts_with(b"HTTP/1.1 200"));
        for _ in 0..100 { if Arc::strong_count(&listeners) == 1 { break; } std::thread::sleep(Duration::from_millis(20)); }
        assert_eq!(Arc::strong_count(&listeners), 1);
        assert!(TcpStream::connect(at).is_err());
    }
}
fn client(mut c: TcpStream, listeners: Listeners, lead: u32) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(5)))?;
    // a device that vanished must not hold its connection
    c.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut head = [0u8; 2048];
    let n = c.read(&mut head)?;
    let ask = String::from_utf8_lossy(&head[..n]);
    let mut out = format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nCache-Control: no-cache\r\nConnection: close\r\ntransferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: DLNA.ORG_OP=00;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000\r\n\r\n").into_bytes();
    if ask.starts_with("HEAD") { return c.write_all(&out); }
    out.extend(wav_header());
    // a few seconds ahead at once: Cast devices wait to buffer when a stream only comes as fast as it plays
    out.extend(std::iter::repeat_n(0u8, (RATE / 1000 * lead) as usize * CHANNELS as usize * 2));
    c.write_all(&out)?;
    // about a second may wait; a client that falls further behind loses sound instead of delaying everyone
    let (tx, rx) = mpsc::sync_channel(50);
    listeners.lock().unwrap().push(tx);
    while let Ok(b) = rx.recv_timeout(Duration::from_secs(5)) { c.write_all(&b)?; }
    Ok(())
}
fn wav_header() -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    let rate_bytes = RATE * CHANNELS as u32 * 2;
    h.extend(b"RIFF"); h.extend(u32::MAX.to_le_bytes()); h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes()); h.extend(1u16.to_le_bytes()); h.extend(CHANNELS.to_le_bytes()); h.extend(RATE.to_le_bytes());
    h.extend(rate_bytes.to_le_bytes()); h.extend((CHANNELS * 2).to_le_bytes()); h.extend(16u16.to_le_bytes());
    h.extend(b"data"); h.extend((u32::MAX - 36).to_le_bytes());
    h
}

// ---- telling the device to play
enum Session { Cast(Cast), Dlna(String), AirPlay(std::process::Child) }
impl Session {
    fn start(t: &Target, url: &str) -> Result<Session, String> {
        match t.kind() {
            Kind::Chromecast => Cast::start(&t.ip, t.port, url, &t.name).map(Session::Cast),
            Kind::AirPlay => airplay(t).map(Session::AirPlay),
            _ => { let c = t.info.get("control").ok_or("it didn't say how to control it")?.clone(); let c = if t.kind() == Kind::Sonos { sonos_leader(&c, &t.ip) } else { c }; dlna(&c, url, &t.name)?; Ok(Session::Dlna(c)) }
        }
    }
    fn alive(&mut self) -> bool { match self { Session::Cast(c) => c.alive(), Session::Dlna(_) => true, Session::AirPlay(p) => p.try_wait().is_ok_and(|x| x.is_none()) } }
    fn end(self) { match self { Session::Cast(c) => c.end(), Session::Dlna(c) => { let _ = soap(&c, "Stop", ""); } Session::AirPlay(mut p) => { let _ = p.kill(); let _ = p.wait(); } } }
}

/// AirPlay: PipeWire's own sender in a small PipeWire of its own, only while there is sound, so the speaker isn't woken otherwise.
#[cfg(target_os = "linux")]
fn airplay(t: &Target) -> Result<std::process::Child, String> {
    use std::process::Stdio;
    let conf = crate::outputs::conf(&t.node()).map_err(|e| e.to_string())?;
    let text = format!("{}{}]\n", crate::outputs::HEAD, crate::net::airplay_modules(t));
    std::fs::write(&conf, text).map_err(|e| e.to_string())?;
    let mut c = crate::system::pipewire();
    c.arg("-c").arg(&conf).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
    c.spawn().map_err(|e| format!("the AirPlay sender didn't start: {e}"))
}
#[cfg(not(target_os = "linux"))]
fn airplay(_: &Target) -> Result<std::process::Child, String> { Err("AirPlay isn't available on this system yet".into()) }

// DLNA: UPnP AVTransport, two SOAP calls
fn soap(control: &str, action: &str, args: &str) -> Result<(), String> { ask(control, "AVTransport", action, &format!("<InstanceID>0</InstanceID>{args}")).map(|_| ()) }
fn ask(control: &str, service: &str, action: &str, args: &str) -> Result<String, String> {
    let body = format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"urn:schemas-upnp-org:service:{service}:1\">{args}</u:{action}></s:Body></s:Envelope>");
    ureq::post(control).header("Content-Type", "text/xml; charset=\"utf-8\"").header("SOAPACTION", &format!("\"urn:schemas-upnp-org:service:{service}:1#{action}\""))
        .config().timeout_global(Some(Duration::from_secs(5))).build().send(body.as_bytes()).map_err(|e| e.to_string())?
        .body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())
}
/// Sonos speakers in a group or pair only take sound through the one that leads. Asks who that is; alone, it is the speaker itself.
fn sonos_leader(control: &str, ip: &str) -> String {
    let base = control.split('/').take(3).collect::<Vec<_>>().join("/");
    let groups = ask(&format!("{base}/ZoneGroupTopology/Control"), "ZoneGroupTopology", "GetZoneGroupState", "").unwrap_or_default();
    match leader(&crate::net::xml_text(&groups), ip) { Some(at) => control.replacen(&base, &at, 1), None => control.into() }
}
/// "http://address:port" of the speaker that leads the group `ip` is in.
fn leader(groups: &str, ip: &str) -> Option<String> {
    let value = |s: &str, key: &str| Some(s.split_once(&format!(" {key}=\""))?.1.split('"').next()?.to_string());
    let group = groups.split("<ZoneGroup ").skip(1).find(|g| g.contains(&format!("//{ip}:")))?;
    let lead = value(&format!(" {group}"), "Coordinator")?;
    let member = group.split('<').find(|m| m.starts_with("ZoneGroupMember") && value(m, "UUID").as_deref() == Some(&lead))?;
    Some(value(member, "Location")?.split('/').take(3).collect::<Vec<_>>().join("/"))
}
fn xml(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }
fn dlna(control: &str, url: &str, name: &str) -> Result<(), String> {
    let didl = format!("<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><item id=\"0\" parentID=\"-1\" restricted=\"1\"><dc:title>AudioDeck</dc:title><upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo=\"http-get:*:audio/wav:*\">{}</res></item></DIDL-Lite>", xml(url));
    let _ = name;
    soap(control, "SetAVTransportURI", &format!("<CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>", xml(url), xml(&didl)))?;
    soap(control, "Play", "<Speed>1</Speed>")
}

// Chromecast: the Cast protocol, small protobuf messages over TLS on port 8009
const NS_CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const NS_HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const NS_RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";
/// Asks a group made in Google Home who is in it. Starts nothing and disturbs nothing.
pub fn zone(ip: &str, port: u16) -> Option<crate::net::Zone> {
    const NS: &str = "urn:x-cast:com.google.cast.multizone";
    let mut c = Cast::connect(ip, port, "").ok()?;
    c.send("receiver-0", NS_CONNECTION, r#"{"type":"CONNECT"}"#).ok()?;
    c.send("receiver-0", NS, r#"{"type":"GET_STATUS","requestId":1}"#).ok()?;
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(5) {
        let Some((ns, p)) = c.receive().ok()? else { continue };
        if ns != NS { continue; }
        let z = read_zone(&p);
        if z.is_some() { return z; }
    }
    None
}
fn read_zone(p: &str) -> Option<crate::net::Zone> {
    let v: serde_json::Value = serde_json::from_str(p).ok()?;
    if v["type"] != "MULTIZONE_STATUS" { return None; }
    let pair = v["status"]["isMultichannel"] == true;
    let list = v["status"][if pair { "multichannelDevices" } else { "devices" }].as_array().cloned().unwrap_or_default();
    let text = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    Some(crate::net::Zone { pair, inside: list.iter().map(|d| (text(&d["deviceId"]).replace('-', "").to_lowercase(), text(&d["name"]))).filter(|d| !d.0.is_empty()).collect() })
}
/// Google's Default Media Receiver, which plays a stream from an address.
const PLAYER: &str = "CC1AD845";

struct Cast {
    tls: rustls::StreamOwned<rustls::ClientConnection, TcpStream>,
    /// The receiver program we started, and where to talk to it.
    id: &'static str, app: String, session: String,
    ping: Instant, alive: bool, taken: bool, greeted: bool,
}
impl Cast {
    /// Plays the stream at `url`.
    fn start(ip: &str, port: u16, url: &str, name: &str) -> Result<Cast, String> {
        let mut c = Cast::launch(ip, port, PLAYER).map_err(Fail::text)?;
        let app = c.app.clone();
        c.send(&app, NS_CONNECTION, r#"{"type":"CONNECT"}"#)?;
        let title = name.replace(['"', '\\'], "");
        c.send(&app, NS_MEDIA, &format!(r#"{{"type":"LOAD","requestId":2,"autoplay":true,"media":{{"contentId":"{url}","streamType":"LIVE","contentType":"audio/wav","metadata":{{"metadataType":0,"title":"AudioDeck → {title}"}}}}}}"#))?;
        Ok(c)
    }
    fn connect(ip: &str, port: u16, id: &'static str) -> Result<Cast, String> {
        let addr: IpAddr = ip.parse().map_err(|_| "no address")?;
        let tcp = TcpStream::connect_timeout(&(addr, if port == 0 { 8009 } else { port }).into(), Duration::from_secs(5)).map_err(|e| e.to_string())?;
        // the secure handshake gets its time; afterwards reading only waits a moment
        tcp.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
        let mut conn = rustls::ClientConnection::new(tls_config(), rustls::pki_types::ServerName::IpAddress(addr.into())).map_err(|e| e.to_string())?;
        let mut tcp = tcp;
        while conn.is_handshaking() { conn.complete_io(&mut tcp).map_err(|e| e.to_string())?; }
        tcp.set_read_timeout(Some(Duration::from_millis(200))).map_err(|e| e.to_string())?;
        Ok(Cast { tls: rustls::StreamOwned::new(conn, tcp), id, app: String::new(), session: String::new(), ping: Instant::now(), alive: true, taken: false, greeted: false })
    }
    /// Starts one of Google's receiver programs on the device.
    fn launch(ip: &str, port: u16, id: &'static str) -> Result<Cast, Fail> {
        let mut c = Cast::connect(ip, port, id).map_err(Fail::Now)?;
        c.send("receiver-0", NS_CONNECTION, r#"{"type":"CONNECT"}"#).map_err(Fail::Now)?;
        c.send("receiver-0", NS_RECEIVER, &format!(r#"{{"type":"LAUNCH","appId":"{id}","requestId":1}}"#)).map_err(Fail::Now)?;
        // wait until the player runs, and learn where to talk to it
        let begin = Instant::now();
        while c.app.is_empty() && begin.elapsed() < Duration::from_secs(25) {
            let Some((ns, payload)) = c.receive().map_err(Fail::Now)? else { continue };
            if ns != NS_RECEIVER { continue; }
            if payload.contains("LAUNCH_ERROR") { return Err(Fail::Refused("the device doesn't have the program for it".into())); }
            if payload.contains(id) {
                c.app = json_after(&payload, "\"transportId\":").unwrap_or_default();
                c.session = json_after(&payload, "\"sessionId\":").unwrap_or(c.app.clone());
            }
        }
        if c.app.is_empty() { return Err(Fail::Now("the player didn't start".into())); }
        Ok(c)
    }
    fn send(&mut self, to: &str, ns: &str, payload: &str) -> Result<(), String> {
        let mut m = vec![0x08, 0x00];
        for (tag, s) in [(0x12u8, "sender-0"), (0x1a, to), (0x22, ns)] { field(&mut m, tag, s.as_bytes()); }
        m.extend([0x28, 0x00]);
        field(&mut m, 0x32, payload.as_bytes());
        let mut out = (m.len() as u32).to_be_bytes().to_vec();
        out.extend(m);
        self.tls.write_all(&out).and_then(|_| self.tls.flush()).map_err(|e| { self.alive = false; e.to_string() })
    }
    /// One message, if one came within a moment: (namespace, payload).
    fn receive(&mut self) -> Result<Option<(String, String)>, String> {
        let mut len = [0u8; 4];
        match self.tls.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Ok(None),
            Err(e) => { self.alive = false; return Err(e.to_string()); }
        }
        let n = u32::from_be_bytes(len) as usize;
        if n > 1 << 20 { self.alive = false; return Err("bad message".into()); }
        let mut m = vec![0u8; n];
        // the rest of a message comes right behind its length
        let begin = Instant::now();
        let mut got = 0;
        while got < n {
            match self.tls.read(&mut m[got..]) {
                Ok(0) => { self.alive = false; return Err("closed".into()); }
                Ok(k) => got += k,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) && begin.elapsed() < Duration::from_secs(3) => {}
                Err(e) => { self.alive = false; return Err(e.to_string()); }
            }
        }
        let (ns, payload) = (string_field(&m, 4).unwrap_or_default(), string_field(&m, 6).unwrap_or_default());
        if ns == NS_HEARTBEAT && payload.contains("\"PING\"") { let _ = self.send("receiver-0", NS_HEARTBEAT, r#"{"type":"PONG"}"#); }
        if ns == NS_CONNECTION && payload.contains("CLOSE") { self.alive = false; }
        Ok(Some((ns, payload)))
    }
    /// Keeps the connection up. False when the device stopped playing for us (someone else cast, or it was switched off).
    fn alive(&mut self) -> bool {
        if self.ping.elapsed() > Duration::from_secs(5) { self.ping = Instant::now(); let _ = self.send("receiver-0", NS_HEARTBEAT, r#"{"type":"PING"}"#); }
        while let Ok(Some((ns, p))) = self.receive() {
            // another app took over the device
            if ns == NS_RECEIVER && p.contains("RECEIVER_STATUS") && !p.contains(self.id) { self.alive = false; self.taken = true; }
        }
        self.alive
    }
    fn end(mut self) {
        let (app, session) = (self.app.clone(), self.session.clone());
        let _ = self.send("receiver-0", NS_RECEIVER, &format!(r#"{{"type":"STOP","sessionId":"{session}","requestId":3}}"#));
        let _ = self.send(&app, NS_CONNECTION, r#"{"type":"CLOSE"}"#);
    }
}
fn varint(m: &mut Vec<u8>, mut n: usize) { while n >= 0x80 { m.push((n as u8) | 0x80); n >>= 7; } m.push(n as u8); }
fn field(m: &mut Vec<u8>, tag: u8, data: &[u8]) { m.push(tag); varint(m, data.len()); m.extend(data); }
/// A text field of a protobuf message.
fn string_field(m: &[u8], want: u64) -> Option<String> {
    let mut i = 0;
    let read = |i: &mut usize| -> Option<u64> { let mut v = 0u64; let mut s = 0; loop { let b = *m.get(*i)?; *i += 1; v |= ((b & 0x7f) as u64) << s; if b < 0x80 { return Some(v); } s += 7; } };
    while i < m.len() {
        let key = read(&mut i)?;
        match key & 7 {
            0 => { read(&mut i)?; }
            2 => { let n = read(&mut i)? as usize; let d = m.get(i..i + n)?; i += n; if key >> 3 == want { return Some(String::from_utf8_lossy(d).into_owned()); } }
            _ => return None,
        }
    }
    None
}
fn json_after(s: &str, key: &str) -> Option<String> { let r = s.split_once(key)?.1.trim_start().strip_prefix('"')?; Some(r.split('"').next()?.to_string()) }

/// Cast devices show a certificate of their own, not one a browser would trust; like every Cast sender, AudioDeck accepts it.
fn tls_config() -> Arc<rustls::ClientConfig> {
    #[derive(Debug)]
    struct Any(Arc<rustls::crypto::CryptoProvider>);
    impl rustls::client::danger::ServerCertVerifier for Any {
        fn verify_server_cert(&self, _: &rustls::pki_types::CertificateDer, _: &[rustls::pki_types::CertificateDer], _: &rustls::pki_types::ServerName, _: &[u8], _: rustls::pki_types::UnixTime) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> { Ok(rustls::client::danger::ServerCertVerified::assertion()) }
        fn verify_tls12_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> { rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms) }
        fn verify_tls13_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> { rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms) }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> { self.0.signature_verification_algorithms.supported_schemes() }
    }
    #[allow(deprecated)] // post-quantum key exchange isn't needed in a home network
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().expect("tls")
        .dangerous().with_custom_certificate_verifier(Arc::new(Any(provider))).with_no_client_auth())
}

use crate::system::record::Recorder;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn google_groups_say_who_is_in_them() {
        let z = read_zone(r#"{"type":"MULTIZONE_STATUS","status":{"devices":[{"deviceId":"AB-12","name":"One"},{"deviceId":"cd34","name":"Two"}],"isMultichannel":false}}"#).unwrap();
        assert_eq!(z, crate::net::Zone { pair: false, inside: vec![("ab12".into(), "One".into()), ("cd34".into(), "Two".into())] });
        let z = read_zone(r#"{"type":"MULTIZONE_STATUS","status":{"devices":[],"isMultichannel":true,"multichannelDevices":[{"deviceId":"1","name":"L"}]}}"#).unwrap();
        assert!(z.pair && z.inside.len() == 1);
        assert!(read_zone(r#"{"type":"RECEIVER_STATUS"}"#).is_none());
        // a speaker can't play for a group and for itself
        let m = |id: &str, inside: Vec<(String, String)>| crate::net::Member { id: id.into(), name: id.into(), inside, ..Default::default() };
        let group = m("g", vec![("ab12".into(), "One".into())]);
        assert_eq!((group.shares(&m("ab12", vec![])), group.shares(&m("tv", vec![]))), (Some("One".into()), None));
    }
    #[test]
    fn cast_messages_read_back() {
        let mut m = vec![0x08, 0x00];
        for (tag, s) in [(0x12u8, "sender-0"), (0x1a, "receiver-0"), (0x22, NS_RECEIVER)] { field(&mut m, tag, s.as_bytes()); }
        m.extend([0x28, 0x00]);
        let long = format!(r#"{{"type":"RECEIVER_STATUS","status":{{"applications":[{{"appId":"{PLAYER}","transportId":"web-7"}}]}},"pad":"{}"}}"#, "x".repeat(300));
        field(&mut m, 0x32, long.as_bytes());
        assert_eq!(string_field(&m, 4).as_deref(), Some(NS_RECEIVER));
        assert_eq!(json_after(&string_field(&m, 6).unwrap(), "\"transportId\":").as_deref(), Some("web-7"));
        assert_eq!(wav_header().len(), 44);
    }
    /// A pretend Sonos pair: the speaker asked for doesn't lead, so the other one must get the stream.
    #[test]
    fn sonos_group_plays_through_its_leader() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || for c in server.incoming().flatten() {
            let mut c = c;
            c.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            let (mut all, mut b) = (Vec::new(), [0u8; 4096]);
            while let Ok(n) = c.read(&mut b) { if n == 0 { break; } all.extend(&b[..n]); if all.ends_with(b"</s:Envelope>") { break; } }
            let text = String::from_utf8_lossy(&all).into_owned();
            let groups = xml(&format!("<ZoneGroups><ZoneGroup Coordinator=\"R1\" ID=\"R1:1\"><ZoneGroupMember UUID=\"R2\" Location=\"http://127.0.0.9:1400/xml/d.xml\"/><ZoneGroupMember UUID=\"R1\" Location=\"http://127.0.0.1:{port}/xml/d.xml\"/></ZoneGroup></ZoneGroups>"));
            let body = if text.contains("GetZoneGroupState") { groups } else { String::new() };
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            let _ = tx.send(text);
        });
        // asked for the second speaker, at this server's door
        assert_eq!(sonos_leader(&format!("http://127.0.0.1:{port}/MediaRenderer/AVTransport/Control"), "127.0.0.9"), format!("http://127.0.0.1:{port}/MediaRenderer/AVTransport/Control"));
        let mut t = Target { kind: "sonos".into(), name: "Room".into(), ip: "127.0.0.9".into(), ..Default::default() };
        t.info.insert("control".into(), format!("http://127.0.0.1:{port}/MediaRenderer/AVTransport/Control"));
        let Ok(Session::Dlna(c)) = Session::start(&t, "http://192.0.2.1:9/audiodeck.wav") else { panic!("didn't start") };
        assert!(c.contains(&format!(":{port}/MediaRenderer")));
        let said: Vec<String> = rx.try_iter().collect();
        assert!(said[1].contains("service:ZoneGroupTopology:1#GetZoneGroupState") && said[1].starts_with("POST /ZoneGroupTopology/Control"));
        assert!(said[2].contains("AVTransport:1#SetAVTransportURI") && said[2].contains("<InstanceID>0</InstanceID><CurrentURI>http://192.0.2.1:9/audiodeck.wav"));
        assert!(said[3].contains("AVTransport:1#Play"));
        assert_eq!(leader("<ZoneGroup Coordinator=\"A\"><ZoneGroupMember UUID=\"A\" Location=\"http://192.0.2.4:1400/x\"/>", "192.0.2.77"), None);
    }
}

#[cfg(test)]
mod live {
    use super::*;
    /// Lists what Detect finds, and plays a quiet tone for 3 seconds on the Cast device named in CAST (part of its name):
    /// `CAST="Living room" cargo test cast::live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn tone_on_a_cast_device() {
        let mut f = crate::net::Finder::new(|| {});
        f.search(true);
        let want = std::env::var("CAST").unwrap_or_default();
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(10) && !(f.found().iter().any(|x| !want.is_empty() && x.name.contains(&want) && (x.kind == if std::env::var("DLNA").is_ok() { Kind::Dlna } else { Kind::Chromecast }))) { std::thread::sleep(Duration::from_millis(200)); }
        let found: Vec<Target> = f.found().iter().map(Target::from_found).collect();
        for t in &found { eprintln!("{:<10} {:<28} {}:{} {:?}", t.kind, t.name, t.ip, t.port, t.info.get("control")); }
        if want.is_empty() { return; }
        let kind = if std::env::var("DLNA").is_ok() { Kind::Dlna } else { Kind::Chromecast };
        let t = found.iter().find(|t| t.kind() == kind && t.name.contains(&want)).expect("not found");
        let listeners: Listeners = Default::default();
        let server = TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        { let l = listeners.clone(); std::thread::spawn(move || serve(server, l, 10000, &AtomicBool::new(false))); }
        let url = format!("http://{}:{port}/audiodeck.wav", local_ip(t.ip.parse().unwrap()).unwrap());
        eprintln!("playing {url} on {}", t.name);
        let mut s = Session::start(t, &url).expect("start");
        let begin = Instant::now();
        let mut n = 0u64;
        while begin.elapsed() < Duration::from_secs(8) {
            let mut b = Vec::with_capacity(BLOCK);
            for _ in 0..BLOCK / 4 { let v = ((n as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 1500.0) as i16; n += 1; b.extend(v.to_le_bytes()); b.extend(v.to_le_bytes()); }
            let data = Arc::new(b);
            let before = listeners.lock().unwrap().len();
            listeners.lock().unwrap().retain(|tx| !matches!(tx.try_send(data.clone()), Err(mpsc::TrySendError::Disconnected(_))));
            if before > 0 && n % (RATE as u64) < (BLOCK / 4) as u64 { eprintln!("{:.1}s: {} listening, alive {}", begin.elapsed().as_secs_f32(), before, s.alive()); }
            std::thread::sleep(Duration::from_millis(19));
        }
        s.end();
    }
}

#[cfg(test)]
mod chain {
    use super::*;
    /// The whole way: sound played into the output "wifi-stream.test" reaches the Cast device named in CAST.
    /// Needs `pw-loopback` running with the node names `pipewire_modules` gives (see the session notes).
    #[test]
    #[ignore]
    fn output_to_cast_device() {
        let mut f = crate::net::Finder::new(|| {});
        f.search(true);
        let want = std::env::var("CAST").unwrap();
        let begin = Instant::now();
        let t = loop {
            if let Some(t) = f.found().iter().find(|x| x.kind == Kind::Chromecast && x.name.contains(&want)) { break t.clone(); }
            assert!(begin.elapsed() < Duration::from_secs(10), "not found");
            std::thread::sleep(Duration::from_millis(200));
        };
        let mut t = Target::from_found(&t);
        t.used = crate::net::Use::Output;
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(12)); s2.store(true, Relaxed); });
        // the test names the source after this target's node; pw-loopback made it as "audiodeck-cast-wifi-stream.test"
        t.name = "test".into();
        t.kind = "chromecast".into();
        eprintln!("{:?}", run_from(&t, "audiodeck-cast-wifi-stream.test", &stop));
    }
}
