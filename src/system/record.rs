//! Recording what a sound device plays or hears, for Chromecast streams and the equalizer's spectrum.
//! Linux: libpulse-simple, which PipeWire speaks. Windows: everything the computer plays, from Windows' own loopback.
#[cfg(target_os = "linux")]
pub struct Recorder { lib: libloading::Library, s: *mut std::ffi::c_void }
#[cfg(target_os = "linux")]
unsafe impl Send for Recorder {}
#[cfg(target_os = "linux")]
impl Recorder {
    pub fn open(source: &str, channels: u8, block: usize) -> Result<Recorder, String> { Self::open_map(source, channels, &[], block) }
    /// With the place of each channel in PulseAudio's numbers, so the sound server doesn't guess and mix them. None: left and right.
    pub fn open_map(source: &str, channels: u8, places: &[i32], block: usize) -> Result<Recorder, String> {
        #[repr(C)] struct Map { channels: u8, map: [i32; 32] }
        #[repr(C)] struct Spec { format: i32, rate: u32, channels: u8 }
        #[repr(C)] struct Attr { maxlength: u32, tlength: u32, prebuf: u32, minreq: u32, fragsize: u32 }
        type New = unsafe extern "C" fn(*const i8, *const i8, i32, *const i8, *const i8, *const Spec, *const Map, *const Attr, *mut i32) -> *mut std::ffi::c_void;
        unsafe {
            let lib = libloading::Library::new("libpulse-simple.so.0").map_err(|e| e.to_string())?;
            let new: libloading::Symbol<New> = lib.get(b"pa_simple_new\0").map_err(|e| e.to_string())?;
            let (app, dev, name) = (std::ffi::CString::new("AudioDeck").unwrap(), std::ffi::CString::new(source).unwrap(), std::ffi::CString::new("Wi-Fi streaming").unwrap());
            let spec = Spec { format: 3, rate: 48000, channels }; // signed 16 bit, little endian
            let attr = Attr { maxlength: u32::MAX, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: block as u32 };
            let mut map = Map { channels, map: [0; 32] };
            for (m, p) in map.map.iter_mut().zip(places) { *m = *p; }
            let mut err = 0;
            let s = new(std::ptr::null(), app.as_ptr(), 2, dev.as_ptr(), name.as_ptr(), &spec, if places.is_empty() { std::ptr::null() } else { &map }, &attr, &mut err);
            if s.is_null() { return Err(format!("its sound can't be recorded ({err})")); }
            drop(new);
            Ok(Recorder { lib, s })
        }
    }
    pub fn read(&mut self, buf: &mut [u8]) -> bool {
        type Read = unsafe extern "C" fn(*mut std::ffi::c_void, *mut std::ffi::c_void, usize, *mut i32) -> i32;
        unsafe { let Ok(f) = self.lib.get::<Read>(b"pa_simple_read\0") else { return false }; let mut e = 0; f(self.s, buf.as_mut_ptr().cast(), buf.len(), &mut e) == 0 }
    }
}
#[cfg(target_os = "linux")]
impl Drop for Recorder {
    fn drop(&mut self) { type Free = unsafe extern "C" fn(*mut std::ffi::c_void); unsafe { if let Ok(f) = self.lib.get::<Free>(b"pa_simple_free\0") { f(self.s); } } }
}
#[cfg(windows)]
pub use loopback::Recorder;

/// Windows can't add outputs without a driver, so a network speaker plays what the computer plays:
/// the sound of the default output, before its volume, wherever the user moves the default to.
#[cfg(windows)]
mod loopback {
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;

    const RATE: u32 = 48000;
    struct Open { client: IAudioClient, capture: IAudioCaptureClient, id: String }
    pub struct Recorder { devices: IMMDeviceEnumerator, open: Option<Open>, tried: Instant, waiting: VecDeque<u8>, begin: Instant, given: u64, rate: u32,
        /// Of a group's channels: how many, and which are left and right. The computer's sound arrives as stereo.
        wide: usize, sides: (Option<usize>, Option<usize>) }
    impl Recorder {
        pub fn open(source: &str, channels: u8, _: usize) -> Result<Recorder, String> { Self::start_at(source, channels, &[], RATE) }
        pub fn open_map(source: &str, channels: u8, places: &[i32], _: usize) -> Result<Recorder, String> { Self::start_at(source, channels, places, RATE) }
        /// Stereo at another rate; Windows converts.
        pub fn open_at(source: &str, rate: u32) -> Result<Recorder, String> { Self::start_at(source, 2, &[], rate) }
        fn start_at(source: &str, channels: u8, places: &[i32], rate: u32) -> Result<Recorder, String> {
            // places in PulseAudio's numbers: 1 is left, 2 is right
            let side = |n: i32| places.iter().position(|p| *p == n);
            if !source.starts_with("audiodeck-cast-") || channels != 2 && places.len() != channels as usize { return Err("not on this system yet".into()); }
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.message())?;
                let open = Self::start(&devices, rate).map_err(|e| format!("its sound can't be recorded ({})", e.message()))?;
                Ok(Recorder { devices, open: Some(open), tried: Instant::now(), waiting: VecDeque::new(), begin: Instant::now(), given: 0, rate,
                    wide: channels as usize, sides: if places.is_empty() { (Some(0), Some(1)) } else { (side(1), side(2)) } })
            }
        }
        unsafe fn default(devices: &IMMDeviceEnumerator) -> windows::core::Result<(IMMDevice, String)> {
            unsafe {
                let d = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let p = d.GetId()?;
                let id = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                Ok((d, id))
            }
        }
        unsafe fn start(devices: &IMMDeviceEnumerator, rate: u32) -> windows::core::Result<Open> {
            unsafe {
                let (d, id) = Self::default(devices)?;
                let client: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
                // 16 bit stereo, whatever the output runs at: Windows converts
                let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &f, None)?;
                let capture = client.GetService()?;
                client.Start()?;
                Ok(Open { client, capture, id })
            }
        }
        /// Takes what Windows has ready. An error: the output is gone.
        unsafe fn fetch(o: &Open, into: &mut VecDeque<u8>) -> windows::core::Result<()> {
            unsafe {
                while o.capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                    o.capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                    let len = n as usize * 4;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() { into.extend(std::iter::repeat_n(0u8, len)); } else { into.extend(std::slice::from_raw_parts(data, len)); }
                    o.capture.ReleaseBuffer(n)?;
                }
                Ok(())
            }
        }
        pub fn read(&mut self, buf: &mut [u8]) -> bool {
            loop {
                unsafe {
                    // another output became the default, or this one is gone: go on with the one there is now
                    if self.tried.elapsed() > Duration::from_secs(2) {
                        self.tried = Instant::now();
                        let now = Self::default(&self.devices).map(|d| d.1).unwrap_or_default();
                        if self.open.as_ref().is_none_or(|o| o.id != now) { self.close(); self.open = Self::start(&self.devices, self.rate).ok(); }
                    }
                    if let Some(o) = &self.open && Self::fetch(o, &mut self.waiting).is_err() { self.close(); }
                }
                let need = buf.len() / self.wide * 2;
                // never more than a second waits, even if sending got stuck
                let most = self.rate as usize * 4;
                if self.waiting.len() > most.max(need) { let n = (self.waiting.len() - need) / 4 * 4; self.waiting.drain(..n); }
                let due = (self.begin.elapsed().as_secs_f64() * self.rate as f64) as u64;
                // Windows gives nothing while nothing plays: the silence is made here, in step with the clock
                if self.waiting.len() < need && due > self.given + (need / 4) as u64 + self.rate as u64 / 20 { self.waiting.resize(need, 0); }
                if self.waiting.len() >= need {
                    let mut from = self.waiting.drain(..need);
                    for f in buf.chunks_exact_mut(self.wide * 2) {
                        f.fill(0);
                        for side in [self.sides.0, self.sides.1] { for k in 0..2 { let x = from.next().unwrap_or(0); if let Some(c) = side { f[c * 2 + k] = x; } } }
                    }
                    drop(from);
                    self.given += (need / 4) as u64;
                    // the sound card's clock isn't the computer's: begin counting anew before they drift apart
                    if self.given > due { (self.begin, self.given) = (Instant::now(), 0); }
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        fn close(&mut self) { if let Some(o) = self.open.take() { unsafe { let _ = o.client.Stop(); } } }
    }
    impl Drop for Recorder { fn drop(&mut self) { self.close(); } }
}
