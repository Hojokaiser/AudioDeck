//! The live spectrum behind the equalizer: what a device plays, split into frequencies.
//! It only records while the equalizer is on screen, and stops a second after it was last drawn.

use super::record::Recorder;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SIZE: usize = 4096;
/// Points from 20 Hz to 20 kHz, evenly spread on the log scale the graph uses.
pub const POINTS: usize = 160;

#[derive(Default)]
struct Shared { source: Option<String>, asked: Option<Instant>, levels: Vec<f32>, running: bool }

/// Ask with `get` every frame; the recording follows the device asked for.
#[derive(Clone, Default)]
pub struct Spectrum(Arc<Mutex<Shared>>);

impl Spectrum {
    /// Levels in dB (about -90 to 0) at `POINTS` frequencies, or nothing yet. `source` is the device to listen to.
    pub fn get(&self, source: &str, wake: impl Fn() + Send + 'static) -> Vec<f32> {
        let mut s = self.0.lock().unwrap();
        if s.source.as_deref() != Some(source) { s.source = Some(source.into()); s.levels.clear(); }
        s.asked = Some(Instant::now());
        if !s.running {
            s.running = true;
            let me = self.0.clone();
            let _ = std::thread::Builder::new().name("spectrum".into()).spawn(move || listen(me, wake));
        }
        s.levels.clone()
    }
}

fn listen(me: Arc<Mutex<Shared>>, wake: impl Fn()) {
    let hop = SIZE / 4;
    let window: Vec<f32> = (0..SIZE).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos()).collect();
    let mut ring = vec![0f32; SIZE];
    let mut buf = vec![0u8; hop * 2];
    let (mut rec, mut on): (Option<Recorder>, Option<String>) = (None, None);
    loop {
        let (source, wanted) = { let s = me.lock().unwrap(); (s.source.clone(), s.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(1))) };
        if !wanted { me.lock().unwrap().running = false; return; }
        if source != on { rec = source.as_deref().and_then(|s| Recorder::open(s, 1, hop * 2).ok()); on = source; }
        let Some(r) = rec.as_mut() else { std::thread::sleep(Duration::from_millis(500)); continue };
        if !r.read(&mut buf) { rec = None; on = None; continue; }
        ring.drain(..hop);
        ring.extend(buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0));
        let mut re: Vec<f32> = ring.iter().zip(&window).map(|(a, b)| a * b).collect();
        let mut im = vec![0f32; SIZE];
        fft(&mut re, &mut im);
        let power: Vec<f32> = (0..SIZE / 2).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt() * 4.0 / SIZE as f32).collect();
        let bin = 48000.0 / SIZE as f32;
        let now: Vec<f32> = (0..POINTS).map(|k| {
            let (lo, hi) = (20.0 * 1000f32.powf(k as f32 / POINTS as f32), 20.0 * 1000f32.powf((k + 1) as f32 / POINTS as f32));
            let (a, b) = ((lo / bin) as usize, ((hi / bin) as usize).max((lo / bin) as usize + 1).min(SIZE / 2));
            let peak = power[a.min(SIZE / 2 - 1)..b].iter().copied().fold(0.0, f32::max);
            20.0 * peak.max(1e-6).log10()
        }).collect();
        let mut s = me.lock().unwrap();
        // rises at once, falls slowly, like a meter
        if s.levels.len() != POINTS { s.levels = now; } else { for (l, n) in s.levels.iter_mut().zip(now) { *l = if n > *l { n } else { *l - 1.5 }; } }
        drop(s);
        wake();
    }
}

/// In-place radix-2 FFT.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j |= bit;
        if i < j { re.swap(i, j); im.swap(i, j); }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f32).cos(), (ang * k as f32).sin());
                let (a, b) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr; im[b] = im[a] - xi;
                re[a] += xr; im[a] += xi;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tone_lands_in_its_bin() {
        let n = 1024;
        let mut re: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 64.0 * i as f32 / n as f32).sin()).collect();
        let mut im = vec![0.0; n];
        super::fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..n / 2).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).collect();
        let top = mag.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(top, 64);
    }
}

#[cfg(test)]
mod live {
    /// A 1 kHz tone played into SOURCE shows up at 1 kHz: `SOURCE=x.monitor cargo test spectrum::live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn tone_peaks_where_it_should() {
        let s = super::Spectrum::default();
        let src = std::env::var("SOURCE").unwrap();
        let mut v = vec![];
        for _ in 0..40 { v = s.get(&src, || {}); std::thread::sleep(std::time::Duration::from_millis(100)); }
        let top = v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0).expect("no levels");
        let f = 20.0 * 1000f32.powf((top as f32 + 0.5) / super::POINTS as f32);
        eprintln!("loudest at {f:.0} Hz, {:.1} dB", v[top]);
        assert!((900.0..1150.0).contains(&f));
    }
}
