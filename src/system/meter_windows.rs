//! Level meters from Windows itself, read 25 times per second.

use super::{Heard, Source, Wanted};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::{Interface, PCWSTR};

pub const TICK: Duration = Duration::from_millis(40);

/// `_run` keeps a microphone running: without anybody recording, it has no level.
struct Ear { meter: IAudioMeterInformation, _run: Option<IAudioClient>, source: Source }
pub struct Ears { devices: IMMDeviceEnumerator, heard: Arc<Heard>, ears: HashMap<String, Option<Ear>> }

impl Ears {
    pub fn new(heard: Arc<Heard>) -> Option<Ears> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Some(Ears { devices: CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?, heard, ears: HashMap::new() })
        }
    }
    pub fn broken(&self) -> bool { false }
    pub fn tick(&mut self, wanted: &Wanted) {
        self.ears.retain(|k, e| wanted.get(k).is_some_and(|w| e.as_ref().is_none_or(|e| e.source == *w)));
        for (k, s) in wanted { if !self.ears.contains_key(k) { let e = self.open(s); self.ears.insert(k.clone(), e); } }
        for (k, e) in &self.ears {
            let Some(e) = e else { continue };
            unsafe {
                let n = match &e.source { Source::App { .. } => 1, _ => e.meter.GetMeteringChannelCount().unwrap_or(0) as usize };
                let mut peaks = vec![0f32; n];
                let ok = if n == 1 { e.meter.GetPeakValue().map(|p| peaks[0] = p).is_ok() } else { n > 0 && e.meter.GetChannelsPeakValues(&mut peaks).is_ok() };
                if ok { self.heard.put(k, &peaks); }
            }
        }
    }
    fn device(&self, id: &str) -> Option<IMMDevice> {
        let w: Vec<u16> = id.encode_utf16().chain([0]).collect();
        unsafe { self.devices.GetDevice(PCWSTR(w.as_ptr())).ok() }
    }
    fn open(&self, source: &Source) -> Option<Ear> {
        unsafe {
            let (meter, run) = match source {
                Source::Out { id, .. } => (self.device(id)?.Activate(CLSCTX_ALL, None).ok()?, None),
                Source::In { id, .. } => { let d = self.device(id)?; (d.Activate(CLSCTX_ALL, None).ok()?, run(&d)) }
                Source::App { id, endpoint } => {
                    let sessions: IAudioSessionManager2 = self.device(endpoint)?.Activate(CLSCTX_ALL, None).ok()?;
                    let list = sessions.GetSessionEnumerator().ok()?;
                    let mut found = None;
                    for i in 0..list.GetCount().unwrap_or(0) {
                        let Ok(s) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                        let Ok(p) = s.GetSessionInstanceIdentifier() else { continue };
                        let same = p.to_string().is_ok_and(|x| x == *id);
                        CoTaskMemFree(Some(p.0 as _));
                        if same { found = s.cast().ok(); break; }
                    }
                    (found?, None)
                }
            };
            Some(Ear { meter, _run: run, source: source.clone() })
        }
    }
}

/// Starts a microphone without reading what it hears.
unsafe fn run(d: &IMMDevice) -> Option<IAudioClient> {
    unsafe {
        let c: IAudioClient = d.Activate(CLSCTX_ALL, None).ok()?;
        let f = c.GetMixFormat().ok()?;
        let ok = c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, f, None).and_then(|_| c.Start()).is_ok();
        CoTaskMemFree(Some(f as _));
        ok.then_some(c)
    }
}
