//! Recording what a sound device plays or hears, for Chromecast streams and the equalizer's spectrum.
//! Linux: libpulse-simple, which PipeWire speaks. Elsewhere not yet.
#[cfg(target_os = "linux")]
pub struct Recorder { lib: libloading::Library, s: *mut std::ffi::c_void }
#[cfg(target_os = "linux")]
unsafe impl Send for Recorder {}
#[cfg(target_os = "linux")]
impl Recorder {
    pub fn open(source: &str, channels: u8, block: usize) -> Result<Recorder, String> {
        #[repr(C)] struct Spec { format: i32, rate: u32, channels: u8 }
        #[repr(C)] struct Attr { maxlength: u32, tlength: u32, prebuf: u32, minreq: u32, fragsize: u32 }
        type New = unsafe extern "C" fn(*const i8, *const i8, i32, *const i8, *const i8, *const Spec, *const std::ffi::c_void, *const Attr, *mut i32) -> *mut std::ffi::c_void;
        unsafe {
            let lib = libloading::Library::new("libpulse-simple.so.0").map_err(|e| e.to_string())?;
            let new: libloading::Symbol<New> = lib.get(b"pa_simple_new\0").map_err(|e| e.to_string())?;
            let (app, dev, name) = (std::ffi::CString::new("AudioDeck").unwrap(), std::ffi::CString::new(source).unwrap(), std::ffi::CString::new("Wi-Fi streaming").unwrap());
            let spec = Spec { format: 3, rate: 48000, channels }; // signed 16 bit, little endian
            let attr = Attr { maxlength: u32::MAX, tlength: u32::MAX, prebuf: u32::MAX, minreq: u32::MAX, fragsize: block as u32 };
            let mut err = 0;
            let s = new(std::ptr::null(), app.as_ptr(), 2, dev.as_ptr(), name.as_ptr(), &spec, std::ptr::null(), &attr, &mut err);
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
#[cfg(not(target_os = "linux"))]
pub struct Recorder;
#[cfg(not(target_os = "linux"))]
impl Recorder {
    pub fn open(_: &str, _: u8, _: usize) -> Result<Recorder, String> { Err("not on this system yet".into()) }
    pub fn read(&mut self, _: &mut [u8]) -> bool { false }
}

