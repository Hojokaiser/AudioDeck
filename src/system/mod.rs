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
pub struct DriverControl { pub id: String, pub name: String, pub kind: DriverKind }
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
pub struct App { pub id: String, pub name: String, pub dir: Dir, pub volume: f32, pub muted: bool, pub endpoint: String, pub movable: bool, pub node: String }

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

pub struct System { tx: Sender<Msg>, state: Arc<Mutex<State>>, errors: Receiver<String> }

impl System {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> System {
        let (tx, rx) = channel::<Msg>();
        let (etx, errors) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let (shared, again) = (state.clone(), tx.clone());
        std::thread::Builder::new().name("system audio".into()).spawn(move || {
            let mut be = match backend::Backend::new(move || { let _ = again.send(Msg::Refresh); }) {
                Ok(b) => b,
                Err(e) => { *shared.lock().unwrap() = State { ready: true, error: Some(e), ..Default::default() }; wake(); return; }
            };
            loop {
                let new = match be.snapshot() { Ok(s) => State { ready: true, ..s }, Err(e) => State { ready: true, error: Some(e), ..Default::default() } };
                let changed = { let mut s = shared.lock().unwrap(); let c = *s != new; if c { *s = new; } c };
                if changed { wake(); }
                let first = match rx.recv_timeout(backend::POLL) { Ok(m) => Some(m), Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None, Err(_) => return };
                if let Some(Msg::Refresh) = first { std::thread::sleep(Duration::from_millis(40)); } // events come in bursts
                let mut todo: Vec<Action> = vec![];
                for m in first.into_iter().chain(rx.try_iter()) {
                    if let Msg::Do(a) = m { todo.retain(|x| !x.same_target(&a)); todo.push(a); }
                }
                for a in todo { if let Err(e) = be.run(&a) { let _ = etx.send(e); wake(); } }
            }
        }).expect("thread");
        System { tx, state, errors }
    }
    pub fn state(&self) -> State { self.state.lock().unwrap().clone() }
    pub fn run(&self, a: Action) {
        // show the change at once; the next snapshot confirms or corrects it
        preview(&mut self.state.lock().unwrap(), &a);
        let _ = self.tx.send(Msg::Do(a));
    }
    pub fn refresh(&self) { let _ = self.tx.send(Msg::Refresh); }
    pub fn error(&self) -> Option<String> { self.errors.try_recv().ok() }
}

fn preview(s: &mut State, a: &Action) {
    match a {
        Action::Volume { endpoint, channels, .. } => if let Some(e) = s.endpoints.iter_mut().find(|e| e.id == *endpoint) { for (c, v) in e.channels.iter_mut().zip(channels) { c.1 = *v; } },
        Action::Mute { endpoint, on, .. } => if let Some(e) = s.endpoints.iter_mut().find(|e| e.id == *endpoint) { e.muted = *on; },
        Action::Default { endpoint, dir } => for e in s.endpoints.iter_mut().filter(|e| e.dir == *dir) { e.default = e.id == *endpoint; },
        Action::AppVolume { app, volume, .. } => if let Some(x) = s.apps.iter_mut().find(|x| x.id == *app) { x.volume = *volume; },
        Action::AppMute { app, on, .. } => if let Some(x) = s.apps.iter_mut().find(|x| x.id == *app) { x.muted = *on; },
        Action::AppMove { app, endpoint, .. } => if let Some(x) = s.apps.iter_mut().find(|x| x.id == *app) { x.endpoint = endpoint.clone(); },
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
}
