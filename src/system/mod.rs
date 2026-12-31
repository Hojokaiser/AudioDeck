//! What the operating system's sound server offers for every card, whatever its brand:
//! default device, volumes, speaker mode, sample rate, jacks and per-app volumes.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(target_os = "linux")] #[path = "linux.rs"] mod backend;
#[cfg(windows)] #[path = "windows.rs"] mod backend;
#[cfg(target_os = "linux")] mod formats;
pub mod meter;
pub mod record;
pub mod spectrum;
#[cfg(target_os = "linux")] pub use backend::{pipewire, pipewire_tool};
#[cfg(windows)] pub use backend::report;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir { Out, In }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Choice { pub id: String, pub name: String, pub available: bool }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Card {
    pub id: String,
    pub name: String,
    /// ALSA card number (Linux) ties this to the hardware device.
    pub alsa: Option<u32>,
    /// Hardware id (Windows), e.g. USB\VID_041E&PID_323A.
    pub hardware: String,
    pub bluetooth: bool,
    /// A Wi-Fi streaming device: AudioDeck made it, it has no hardware.
    pub network: bool,
    pub modes: Vec<Choice>,
    pub mode: String,
    /// Sockets as the sound server knows them; on Linux the driver often knows more.
    pub jacks: Vec<crate::jacks::Jack>,
}

/// A control the driver itself offers (Windows device topology): bass, treble, loudness, boost…
#[derive(Debug, Clone, PartialEq)]
pub struct DriverControl { pub id: String, pub name: String, pub kind: DriverKind,
    /// The input this belongs to, where an output plays one straight through ("Line In").
    pub input: Option<String> }

/// Every app once, with all its sounds (a browser has one for each tab or process that ever played): the id holds each of
/// theirs, one per line. The title is what it plays, where that is known.
pub fn one_each(sounds: &[App]) -> Vec<App> {
    let mut v: Vec<Vec<&App>> = vec![];
    for x in sounds {
        match v.iter_mut().find(|g| g[0].program == x.program && g[0].dir == x.dir) { Some(g) => g.push(x), None => v.push(vec![x]) }
    }
    v.into_iter().map(|g| {
        let playing = g.iter().any(|x| x.playing);
        // what plays now says how loud the app is and where it plays
        let heard: Vec<&&App> = g.iter().filter(|x| x.playing == playing).collect();
        let mut titles: Vec<&str> = heard.iter().map(|x| x.title.as_str()).filter(|t| !t.is_empty()).collect();
        titles.dedup();
        let title = match titles[..] { [] => String::new(), [one] => one.into(), [one, ..] => format!("{one} +{}", titles.len() - 1) };
        App { id: g.iter().map(|x| x.id.as_str()).collect::<Vec<_>>().join("\n"), title, playing,
            volume: heard.iter().map(|a| a.volume).fold(0.0, f32::max), muted: heard.iter().all(|a| a.muted), ..(**heard[0]).clone() }
    }).collect()
}

/// A part of the sound's way through a device (Windows), and the parts that come after it on the way walked.
#[cfg(any(windows, test))]
pub struct Way { pub id: u32, pub name: String, pub next: Vec<u32>, pub end: End }
/// Where a way ends: at a socket, or at the computer.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End { No, Socket, Computer }
/// The ends that can be reached from a part.
#[cfg(any(windows, test))]
pub fn ends(ways: &[Way], from: u32) -> Vec<&Way> {
    let (mut todo, mut seen, mut out) = (vec![from], std::collections::HashSet::new(), vec![]);
    while let Some(id) = todo.pop() {
        if !seen.insert(id) { continue; }
        let Some(w) = ways.iter().find(|w| w.id == id) else { continue };
        if w.next.is_empty() { if id != from { out.push(w); } } else { todo.extend(&w.next); }
    }
    out
}
/// The input whose sound alone goes through this part of an output; none for the computer's own sound or the mix of all.
#[cfg(any(windows, test))]
pub fn input_of(ways: &[Way], id: u32) -> Option<String> {
    let own = ways.iter().find(|w| w.id == id)?;
    let end = match ends(ways, id)[..] { [one] if one.end == End::Socket => Some(one), _ => None };
    if crate::mixer::is_input(&own.name) { return Some(own.name.clone()); }
    let end = end?;
    let name = |w: &Way| if w.name.trim().is_empty() { "Input".to_string() } else { w.name.trim().to_string() };
    // some drivers call several inputs the same: each still is one of its own
    let (mut same, mut seen): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
    for w in ways { for e in ends(ways, w.id) { if e.end == End::Socket && name(e) == name(end) && !seen.contains(&e.id) { seen.push(e.id); same.push(e.id); } } }
    same.sort_unstable();
    let n = same.iter().position(|x| *x == end.id).unwrap_or(0);
    Some(if n == 0 { name(end) } else { format!("{} {}", name(end), n + 1) })
}
#[derive(Debug, Clone, PartialEq)]
pub enum DriverKind { Switch(bool), Level { db: f32, min: f32, max: f32, step: f32 } }

#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub card: String,
    pub dir: Dir,
    /// One entry per channel: name and volume (1.0 = 100 %).
    pub channels: Vec<(String, f32)>,
    pub muted: bool,
    pub default: bool,
    pub ports: Vec<Choice>,
    pub port: String,
    pub formats: Vec<Choice>,
    pub format: String,
    pub controls: Vec<DriverControl>,
    /// Channel layout in the sound server's own notation, for effects.
    pub layout: String,
    /// Windows: speaker layouts this output can be switched to (sets as in `speakers`).
    pub speakers: Vec<u32>,
}
impl Endpoint {
    pub fn volume(&self) -> f32 { self.channels.iter().map(|c| c.1).fold(0.0, f32::max) }
    /// Channel volumes for a new overall volume, keeping the balance.
    pub fn scaled(&self, to: f32) -> Vec<f32> {
        let now = self.volume();
        self.channels.iter().map(|c| if now > 0.001 { c.1 * to / now } else { to }).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
/// `node`: the sound server's id for its stream, where there is one (Linux), to record it.
pub struct App { pub id: String, pub name: String, pub dir: Dir, pub volume: f32, pub muted: bool, pub endpoint: String, pub movable: bool, pub node: String,
    /// What makes sounds belong to one app, what this one says it plays, and whether it plays now.
    pub program: String, pub title: String, pub playing: bool }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Clock { pub rate: u32, pub forced_rate: u32, pub quantum: u32, pub forced_quantum: u32 }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct State { pub ready: bool, pub error: Option<String>, pub cards: Vec<Card>, pub endpoints: Vec<Endpoint>, pub apps: Vec<App>, pub clock: Option<Clock> }

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Volume { endpoint: String, dir: Dir, channels: Vec<f32> },
    Mute { endpoint: String, dir: Dir, on: bool },
    Default { endpoint: String, dir: Dir },
    Mode { card: String, mode: String },
    Port { endpoint: String, dir: Dir, port: String },
    Format { endpoint: String, format: String },
    /// Windows: speaker layout of one output
    Speakers { endpoint: String, set: u32 },
    Driver { endpoint: String, control: String, value: f32 },
    AppVolume { app: String, dir: Dir, volume: f32 },
    AppMute { app: String, dir: Dir, on: bool },
    AppMove { app: String, dir: Dir, endpoint: String },
    /// 0 = automatic
    Rate(u32),
    Quantum(u32),
}
impl Action {
    /// Two actions with the same target: the newer replaces the older while dragging.
    fn same_target(&self, o: &Action) -> bool {
        use Action::*;
        match (self, o) {
            (Volume { endpoint: a, .. }, Volume { endpoint: b, .. }) | (AppVolume { app: a, .. }, AppVolume { app: b, .. }) => a == b,
            (Driver { endpoint: a, control: c, .. }, Driver { endpoint: b, control: d, .. }) => a == b && c == d,
            _ => false,
        }
    }
}

enum Msg { Do(Action), Refresh }

pub struct System { tx: Sender<Msg>, state: Arc<Mutex<State>>, errors: Receiver<String>, resting: Arc<std::sync::atomic::AtomicBool> }

impl System {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> System {
        let (tx, rx) = channel::<Msg>();
        let (etx, errors) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let (shared, again) = (state.clone(), tx.clone());
        let resting = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let rests = resting.clone();
        std::thread::Builder::new().name("system audio".into()).spawn(move || {
            let mut be = match backend::Backend::new(move || { let _ = again.send(Msg::Refresh); }) {
                Ok(b) => b,
                Err(e) => { *shared.lock().unwrap() = State { ready: true, error: Some(e), ..Default::default() }; wake(); return; }
            };
            loop {
                let new = match be.snapshot() { Ok(s) => State { ready: true, ..s }, Err(e) => State { ready: true, error: Some(e), ..Default::default() } };
                let changed = { let mut s = shared.lock().unwrap(); let c = *s != new; if c { *s = new; } c };
                if changed { wake(); }
                let first = match rx.recv_timeout(if rests.load(std::sync::atomic::Ordering::Relaxed) { backend::POLL.max(Duration::from_secs(10)) } else { backend::POLL }) { Ok(m) => Some(m), Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None, Err(_) => return };
                if let Some(Msg::Refresh) = first { std::thread::sleep(Duration::from_millis(40)); } // events come in bursts
                let mut todo: Vec<Action> = vec![];
                for m in first.into_iter().chain(rx.try_iter()) {
                    if let Msg::Do(a) = m { todo.retain(|x| !x.same_target(&a)); todo.push(a); }
                }
                for a in todo { if let Err(e) = be.run(&a) { let _ = etx.send(e); wake(); } }
            }
        }).expect("thread");
        System { tx, state, errors, resting }
    }
    pub fn state(&self) -> State { self.state.lock().unwrap().clone() }
    pub fn run(&self, a: Action) {
        // show the change at once; the next snapshot confirms or corrects it
        preview(&mut self.state.lock().unwrap(), &a);
        let _ = self.tx.send(Msg::Do(a));
    }
    /// Nobody sees the window: asks less often. Seen again, it asks at once.
    pub fn rest(&self, hidden: bool) { if self.resting.swap(hidden, std::sync::atomic::Ordering::Relaxed) && !hidden { self.refresh(); } }
    pub fn refresh(&self) { let _ = self.tx.send(Msg::Refresh); }
    pub fn error(&self) -> Option<String> { self.errors.try_recv().ok() }
}

fn preview(s: &mut State, a: &Action) {
    match a {
        Action::Volume { endpoint, channels, .. } => if let Some(e) = s.endpoints.iter_mut().find(|e| e.id == *endpoint) { for (c, v) in e.channels.iter_mut().zip(channels) { c.1 = *v; } },
        Action::Mute { endpoint, on, .. } => if let Some(e) = s.endpoints.iter_mut().find(|e| e.id == *endpoint) { e.muted = *on; },
        Action::Default { endpoint, dir } => for e in s.endpoints.iter_mut().filter(|e| e.dir == *dir) { e.default = e.id == *endpoint; },
        Action::AppVolume { app, volume, .. } => for x in s.apps.iter_mut().filter(|x| app.lines().any(|i| i == x.id)) { x.volume = *volume; },
        Action::AppMute { app, on, .. } => for x in s.apps.iter_mut().filter(|x| app.lines().any(|i| i == x.id)) { x.muted = *on; },
        Action::AppMove { app, endpoint, .. } => for x in s.apps.iter_mut().filter(|x| app.lines().any(|i| i == x.id)) { x.endpoint = endpoint.clone(); },
        Action::Driver { endpoint, control, value } => if let Some(c) = s.endpoints.iter_mut().filter(|e| e.id == *endpoint).flat_map(|e| &mut e.controls).find(|c| c.id == *control) {
            match &mut c.kind { DriverKind::Switch(b) => *b = *value > 0.5, DriverKind::Level { db, .. } => *db = *value }
        },
        _ => {}
    }
}

/// A short tone on one speaker (speaker test). Blocks until it has played.
pub fn test_tone(e: &Endpoint, channel: usize) -> Result<(), String> {
    // the subwoofer gets a low tone, the others one that is easy to locate
    let sub = e.channels.get(channel).is_some_and(|c| c.0 == "Subwoofer");
    backend::test_tone(e, channel, if sub { 55.0 } else { 440.0 })
}
/// Three soft beeps, then silence so the last one isn't cut off. `t` in seconds.
fn tone(t: f32, freq: f32) -> f32 {
    if t >= BEEPS * 0.45 { return 0.0; }
    let u = t % 0.45;
    let env = (u / 0.02).min(1.0) * ((0.32 - u) / 0.12).clamp(0.0, 1.0);
    let x = std::f32::consts::TAU * freq * t;
    0.25 * env * (x.sin() + 0.3 * (2.0 * x).sin())
}
const BEEPS: f32 = 3.0;
const TONE_SECONDS: f32 = BEEPS * 0.45 + 0.1;

/// One-off snapshot for the command line.
pub fn snapshot() -> Result<State, String> { backend::Backend::new(|| {})?.snapshot() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_beep_is_whole() {
        let v: Vec<f32> = (0..(TONE_SECONDS * 1000.0) as usize).map(|ms| (0..48).map(|i| tone(ms as f32 / 1000.0 + i as f32 / 48000.0, 440.0).abs()).fold(0.0, f32::max)).collect();
        let on: Vec<bool> = v.iter().map(|x| *x > 0.02).collect();
        let starts = on.windows(2).filter(|w| !w[0] && w[1]).count();
        let long: Vec<usize> = on.split(|x| !x).filter(|x| !x.is_empty()).map(|x| x.len()).collect();
        assert_eq!((starts, long.len()), (3, 3));
        assert!(long.iter().all(|x| *x > 280), "{long:?}");
        assert!(v[v.len() - 100..].iter().all(|x| *x < 0.001));
    }
    #[test]
    fn scaling_keeps_balance() {
        let e = Endpoint { id: String::new(), name: String::new(), card: String::new(), dir: Dir::Out, channels: vec![("L".into(), 0.8), ("R".into(), 0.4)], muted: false, default: false,
            ports: vec![], port: String::new(), formats: vec![], format: String::new(), controls: vec![], layout: String::new(), speakers: vec![] };
        let v = e.scaled(0.4);
        assert!((v[0] - 0.4).abs() < 1e-6 && (v[1] - 0.2).abs() < 1e-6);
    }
    #[test]
    fn an_outputs_inputs_are_found() {
        // speakers <- volume <- mix <- (computer's volume <- computer), (line in's volume <- line in), (switch <- fader <- microphone)
        let w = |id, name: &str, next: &[u32], end| Way { id, name: name.into(), next: next.to_vec(), end };
        let ways = [w(1, "Speakers", &[2], End::No), w(2, "Volume", &[3], End::No), w(3, "Sum", &[4, 6, 8], End::No), w(4, "Volume", &[5], End::No), w(5, "", &[], End::Computer),
            w(6, "Volume", &[7], End::No), w(7, "Line In", &[], End::Socket), w(8, "Mute", &[9], End::No), w(9, "Volume", &[10], End::No), w(10, "Microphone", &[], End::Socket)];
        assert_eq!([2, 4, 6, 8, 9].map(|i| input_of(&ways, i)), [None, None, Some("Line In".into()), Some("Microphone".into()), Some("Microphone".into())]);
        // the X7 names the fader itself
        assert_eq!(input_of(&[w(1, "USB Host", &[2], End::No), w(2, "", &[], End::Computer)], 1), Some("USB Host".into()));
        // three inputs the driver calls the same, and one it doesn't name
        let ways = [w(1, "Sum", &[2, 3, 4, 5], End::No), w(2, "Volume", &[12], End::No), w(3, "Volume", &[13], End::No), w(4, "Mute", &[13], End::No), w(5, "Volume", &[15], End::No),
            w(12, "Digital in", &[], End::Socket), w(13, "Digital in", &[], End::Socket), w(15, "", &[], End::Socket)];
        assert_eq!([2, 3, 4, 5].map(|i| input_of(&ways, i).unwrap()), ["Digital in", "Digital in 2", "Digital in 2", "Input"]);
        // a circle ends too
        assert_eq!(input_of(&[w(1, "a", &[2], End::No), w(2, "b", &[1], End::No)], 1), None);
    }
    #[test]
    fn a_browser_is_one_app() {
        let v = |id: &str, program: &str, dir, volume, muted, playing| App { id: id.into(), name: program.into(), dir, volume, muted, endpoint: id.into(), movable: false, node: String::new(), program: program.into(), title: format!("song {id}"), playing };
        let l = one_each(&[v("1", "Firefox", Dir::Out, 1.0, true, false), v("2", "Edge", Dir::Out, 0.5, false, false), v("3", "Firefox", Dir::Out, 0.4, false, true), v("4", "Firefox", Dir::Out, 0.3, true, true), v("5", "Firefox", Dir::In, 0.9, false, true)]);
        let s: Vec<_> = l.iter().map(|a| (a.id.as_str(), a.name.as_str(), a.title.as_str(), a.volume, a.muted, a.endpoint.as_str(), a.playing)).collect();
        assert_eq!(s, [("1\n3\n4", "Firefox", "song 3 +1", 0.4, false, "3", true), ("2", "Edge", "song 2", 0.5, false, "2", false), ("5", "Firefox", "song 5", 0.9, false, "5", true)]);
    }
}
