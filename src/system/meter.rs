//! How loud it is right now, for the moving bars next to the sliders. Only listens to what is on screen; nothing is kept.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")] #[path = "meter_linux.rs"] mod backend;
#[cfg(windows)] #[path = "meter_windows.rs"] mod backend;

/// Something with a level. `channels` are the names as in `Endpoint`.
#[derive(Debug, Clone, PartialEq)]
pub enum Source { Out { id: String, channels: Vec<String> }, In { id: String, channels: Vec<String> }, App { id: String, endpoint: String } }

/// Quieter than this counts as silence.
const FLOOR: f32 = -60.0;
/// How fast the bar falls, dB per second.
const FALL: f32 = 36.0;

#[derive(Clone, Copy)]
struct Peak { db: f32, at: Instant }
impl Peak { fn now(&self) -> f32 { (self.db - self.at.elapsed().as_secs_f32() * FALL).max(FLOOR) } }

/// Where the backends leave what they hear.
pub struct Heard { peaks: Mutex<HashMap<String, Vec<Peak>>>, wake: Box<dyn Fn() + Send + Sync> }
impl Heard {
    fn put(&self, key: &str, peaks: &[f32]) {
        let mut news = false;
        let mut all = self.peaks.lock().unwrap();
        let v = all.entry(key.into()).or_default();
        v.resize(peaks.len(), Peak { db: FLOOR, at: Instant::now() });
        for (p, x) in v.iter_mut().zip(peaks) {
            let (db, now) = (20.0 * x.abs().max(1e-6).log10(), p.now());
            if db > now { news |= now <= FLOOR; *p = Peak { db: db.min(0.0), at: Instant::now() }; }
        }
        drop(all);
        // moving bars redraw themselves; only the first sound has to wake the window
        if news { (self.wake)(); }
    }
}

type Wanted = BTreeMap<String, Source>;
pub struct Meter { heard: Arc<Heard>, wanted: Wanted, sent: Wanted, seen: Arc<AtomicU64>, born: Instant, tx: Option<Sender<Wanted>> }

impl Meter {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Meter {
        Meter { heard: Arc::new(Heard { peaks: Default::default(), wake: Box::new(wake) }), wanted: Wanted::new(), sent: Wanted::new(), seen: Default::default(), born: Instant::now(), tx: None }
    }
    /// Per channel on the scale of a volume control: 0 is silence, 1 is as loud as possible (0 dB), half is 18 dB less. Asking for it is what keeps it listening.
    pub fn level(&mut self, key: &str, source: impl FnOnce() -> Source) -> Vec<f32> {
        if !self.wanted.contains_key(key) { self.wanted.insert(key.into(), source()); }
        self.heard.peaks.lock().unwrap().get(key).map_or(vec![], |v| v.iter().map(|p| if p.now() <= FLOOR { 0.0 } else { 10f32.powf(p.now() / 60.0) }).collect())
    }
    /// After a frame was drawn: listens to what was shown in it, and to nothing else.
    /// Returns whether there is anything to listen to.
    pub fn frame(&mut self) -> bool {
        let now = self.born.elapsed().as_millis() as u64;
        // after a pause (window hidden) the streams were closed
        if now > self.seen.swap(now, Relaxed) + IDLE.as_millis() as u64 { self.sent.clear(); }
        let wanted = std::mem::take(&mut self.wanted);
        let some = !wanted.is_empty();
        if wanted == self.sent { return some; }
        self.heard.peaks.lock().unwrap().retain(|k, _| wanted.contains_key(k));
        if self.tx.is_none() {
            let (tx, rx) = channel();
            let (heard, seen, born) = (self.heard.clone(), self.seen.clone(), self.born);
            if std::thread::Builder::new().name("meter".into()).spawn(move || listen(rx, heard, seen, born)).is_ok() { self.tx = Some(tx); }
        }
        if let Some(tx) = &self.tx { let _ = tx.send(wanted.clone()); }
        self.sent = wanted;
        some
    }
}
/// Nothing drawn for this long: the window is hidden, stop listening.
const IDLE: Duration = Duration::from_secs(3);

/// Bars move on their own only while there is something to show. Otherwise a slow heartbeat keeps the streams open.
/// `cost`: how long the last frame took, in seconds. A slow computer gets fewer frames, so drawing never takes more than about a tenth of it.
pub fn redraw_after(moving: bool, cost: Option<f32>) -> Duration {
    if !moving { return Duration::from_millis(1500); }
    let least = if std::env::var_os("LIBGL_ALWAYS_SOFTWARE").is_some() { 0.125 } else { 0.066 };
    Duration::from_secs_f32((cost.unwrap_or(0.0) * 10.0).clamp(least, 0.25))
}

fn listen(rx: Receiver<Wanted>, heard: Arc<Heard>, seen: Arc<AtomicU64>, born: Instant) {
    let mut ears: Option<backend::Ears> = None;
    let mut wanted = Wanted::new();
    loop {
        match rx.recv_timeout(backend::TICK) {
            Ok(w) => wanted = rx.try_iter().last().unwrap_or(w),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if born.elapsed().as_millis() as u64 > seen.load(Relaxed) + IDLE.as_millis() as u64 { wanted.clear(); }
        if wanted.is_empty() { ears = None; continue; }
        if ears.as_ref().is_some_and(|e| e.broken()) { ears = None; }
        if ears.is_none() { ears = backend::Ears::new(heard.clone()); }
        if let Some(e) = &mut ears { e.tick(&wanted); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rises_at_once_and_falls_slowly() {
        let mut m = Meter::new(|| {});
        let of = || Source::App { id: "1".into(), endpoint: "x".into() };
        assert!(m.level("a", of).is_empty());
        m.heard.put("a", &[1.0, 0.0]);
        let v = m.level("a", of);
        assert!(v[0] > 0.95 && v[1] == 0.0);
        m.heard.put("a", &[0.001, 0.0]);
        assert!(m.level("a", of)[0] > 0.9); // a quiet moment doesn't make it jump down
        std::thread::sleep(Duration::from_millis(300));
        let later = m.level("a", of)[0];
        assert!(later < 0.9 && later > 0.5, "{later}");
    }
}
