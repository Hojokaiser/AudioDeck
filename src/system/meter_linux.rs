//! Level meters through libpulse (PipeWire speaks it too): the sound server works out the peaks and sends 25 numbers per second and channel.

use super::{Heard, Source};
use libloading::{Library, Symbol};
use std::collections::HashMap;
use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::Arc;
use std::time::Duration;

pub const TICK: Duration = Duration::from_millis(1000);

type P = *mut c_void;
#[repr(C)] struct Spec { format: c_int, rate: u32, channels: u8 }
#[repr(C)] struct Attr { maxlength: u32, tlength: u32, prebuf: u32, minreq: u32, fragsize: u32 }
/// pa_channel_map: a count and 32 positions.
#[repr(C)] struct Map { channels: u8, map: [c_int; 32] }

const FLOAT32LE: c_int = 5;
const DONT_MOVE: c_int = 0x200;
const PEAK_DETECT: c_int = 0x800;
const ADJUST_LATENCY: c_int = 0x2000;
const DONT_INHIBIT_AUTO_SUSPEND: c_int = 0x8000;
const READY: c_int = 4; // of a context; 5 and 6 are failed and ended
const NO_AUTOSPAWN: c_int = 1;

macro_rules! pulse { ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
    #[allow(non_snake_case)]
    struct Pulse { $($name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* _lib: Library }
    impl Pulse {
        fn load() -> Option<Pulse> { unsafe {
            let lib = Library::new("libpulse.so.0").ok()?;
            $(let $name = { let s: Symbol<unsafe extern "C" fn($($t),*) $(-> $r)?> = lib.get(concat!("pa_", stringify!($name), "\0").as_bytes()).ok()?; *s };)*
            Some(Pulse { $($name,)* _lib: lib })
        } }
    }
} }
pulse! {
    threaded_mainloop_new: fn() -> P;
    threaded_mainloop_get_api: fn(P) -> P;
    threaded_mainloop_start: fn(P) -> c_int;
    threaded_mainloop_stop: fn(P);
    threaded_mainloop_free: fn(P);
    threaded_mainloop_lock: fn(P);
    threaded_mainloop_unlock: fn(P);
    context_new: fn(P, *const c_char) -> P;
    context_connect: fn(P, *const c_char, c_int, P) -> c_int;
    context_get_state: fn(P) -> c_int;
    context_disconnect: fn(P);
    context_unref: fn(P);
    channel_map_parse: fn(*mut Map, *const c_char) -> *mut Map;
    stream_new: fn(P, *const c_char, *const Spec, *const Map) -> P;
    stream_set_read_callback: fn(P, Option<unsafe extern "C" fn(P, usize, P)>, P);
    stream_set_monitor_stream: fn(P, u32) -> c_int;
    stream_connect_record: fn(P, *const c_char, *const Attr, c_int) -> c_int;
    stream_peek: fn(P, *mut *const c_void, *mut usize) -> c_int;
    stream_drop: fn(P) -> c_int;
    stream_disconnect: fn(P) -> c_int;
    stream_unref: fn(P);
}

struct Ear { pulse: Arc<Pulse>, heard: Arc<Heard>, key: String, channels: usize }
struct Stream { stream: P, ear: *mut Ear, source: Source }
pub struct Ears { pulse: Arc<Pulse>, heard: Arc<Heard>, main: P, context: P, streams: HashMap<String, Stream> }

unsafe extern "C" fn read(stream: P, _: usize, ear: P) {
    unsafe {
        let ear = &*(ear as *const Ear);
        let (mut data, mut bytes) = (std::ptr::null(), 0usize);
        if (ear.pulse.stream_peek)(stream, &mut data, &mut bytes) < 0 || bytes == 0 { return; }
        if !data.is_null() {
            let mut peaks = vec![0f32; ear.channels];
            for i in 0..bytes / 4 { let p = &mut peaks[i % ear.channels]; *p = p.max((data as *const f32).add(i).read_unaligned().abs()); }
            ear.heard.put(&ear.key, &peaks);
        }
        (ear.pulse.stream_drop)(stream);
    }
}

/// "Front left" → "front-left", as in `channel_name` of the sound server part.
fn position(name: &str) -> String {
    match name { "Centre" => "front-center".into(), "Subwoofer" => "lfe".into(), "Level" => "mono".into(), x => x.to_lowercase().replace(' ', "-") }
}

impl Ears {
    pub fn new(heard: Arc<Heard>) -> Option<Ears> {
        let pulse = Arc::new(Pulse::load()?);
        unsafe {
            let main = (pulse.threaded_mainloop_new)();
            if main.is_null() { return None; }
            let context = (pulse.context_new)((pulse.threaded_mainloop_get_api)(main), c"AudioDeck levels".as_ptr());
            if context.is_null() || (pulse.context_connect)(context, std::ptr::null(), NO_AUTOSPAWN, std::ptr::null_mut()) < 0 || (pulse.threaded_mainloop_start)(main) < 0 {
                if !context.is_null() { (pulse.context_unref)(context); }
                (pulse.threaded_mainloop_free)(main);
                return None;
            }
            let ears = Ears { pulse, heard, main, context, streams: HashMap::new() };
            for _ in 0..40 { if ears.state() >= READY { break; } std::thread::sleep(Duration::from_millis(25)); }
            Some(ears)
        }
    }
    fn state(&self) -> c_int { unsafe { (self.pulse.threaded_mainloop_lock)(self.main); let s = (self.pulse.context_get_state)(self.context); (self.pulse.threaded_mainloop_unlock)(self.main); s } }
    pub fn broken(&self) -> bool { self.state() != READY }

    pub fn tick(&mut self, wanted: &super::Wanted) {
        if self.broken() { return; }
        unsafe { (self.pulse.threaded_mainloop_lock)(self.main); }
        let old: Vec<String> = self.streams.iter().filter(|(k, s)| wanted.get(*k) != Some(&s.source)).map(|(k, _)| k.clone()).collect();
        for k in old { if let Some(s) = self.streams.remove(&k) { self.close(s); } }
        for (k, s) in wanted { if !self.streams.contains_key(k) && let Some(x) = self.open(k, s) { self.streams.insert(k.clone(), x); } }
        unsafe { (self.pulse.threaded_mainloop_unlock)(self.main); }
    }

    /// Both only with the main loop locked.
    fn open(&self, key: &str, source: &Source) -> Option<Stream> {
        let (device, names, app) = match source {
            Source::Out { id, channels } => (format!("{id}.monitor"), channels.clone(), None),
            Source::In { id, channels } => (id.clone(), channels.clone(), None),
            Source::App { id, .. } => (String::new(), vec!["Level".to_string()], Some(id.parse().ok()?)),
        };
        let device = CString::new(device).ok()?;
        let positions = CString::new(names.iter().map(|n| position(n)).collect::<Vec<_>>().join(",")).ok()?;
        unsafe {
            let mut map = Map { channels: 0, map: [0; 32] };
            let channels = names.len().clamp(1, 32);
            let map = if !(self.pulse.channel_map_parse)(&mut map, positions.as_ptr()).is_null() && map.channels as usize == channels { &map as *const Map } else { std::ptr::null() };
            let spec = Spec { format: FLOAT32LE, rate: 25, channels: channels as u8 };
            // the name keeps it out of every volume control's list of apps
            let stream = (self.pulse.stream_new)(self.context, c"Peak detect".as_ptr(), &spec, map);
            if stream.is_null() { return None; }
            if let Some(i) = app { (self.pulse.stream_set_monitor_stream)(stream, i); }
            let ear = Box::into_raw(Box::new(Ear { pulse: self.pulse.clone(), heard: self.heard.clone(), key: key.into(), channels }));
            (self.pulse.stream_set_read_callback)(stream, Some(read), ear as P);
            let attr = Attr { maxlength: u32::MAX, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: 4 * channels as u32 };
            // an output that is asleep stays asleep; a microphone has to run to have a level
            let device = if app.is_some() { std::ptr::null() } else { device.as_ptr() };
            let sleep = if matches!(source, Source::In { .. }) { 0 } else { DONT_INHIBIT_AUTO_SUSPEND };
            let s = Stream { stream, ear, source: source.clone() };
            if (self.pulse.stream_connect_record)(stream, device, &attr, DONT_MOVE | PEAK_DETECT | ADJUST_LATENCY | sleep) < 0 { self.close(s); return None; }
            Some(s)
        }
    }
    fn close(&self, s: Stream) {
        unsafe {
            (self.pulse.stream_set_read_callback)(s.stream, None, std::ptr::null_mut());
            (self.pulse.stream_disconnect)(s.stream);
            (self.pulse.stream_unref)(s.stream);
            drop(Box::from_raw(s.ear));
        }
    }
}
impl Drop for Ears {
    fn drop(&mut self) {
        unsafe {
            (self.pulse.threaded_mainloop_lock)(self.main);
            for (_, s) in std::mem::take(&mut self.streams) { self.close(s); }
            (self.pulse.context_disconnect)(self.context);
            (self.pulse.context_unref)(self.context);
            (self.pulse.threaded_mainloop_unlock)(self.main);
            (self.pulse.threaded_mainloop_stop)(self.main);
            (self.pulse.threaded_mainloop_free)(self.main);
        }
    }
}
