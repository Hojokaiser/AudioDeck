//! Windows' own AAC encoder (Media Foundation), used the way Chromium uses it. Nothing has to be downloaded or shipped.
//! Its library is loaded when needed: some editions of Windows come without it, and AudioDeck has to start there too.

use std::collections::VecDeque;
use std::ffi::c_void;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HRESULT, Interface, PCSTR, w};

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Create = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;
struct Api { sample: Create, media_type: Create, buffer: CreateBuffer, shutdown: Shutdown }
// fields go in their order: the encoder first, then its library
impl Drop for Api { fn drop(&mut self) { let _ = unsafe { (self.shutdown)() }; } }

pub struct Encoder { e: IMFTransform, api: Api, room: u32, time: i64, ready: VecDeque<Vec<u8>> }
impl Encoder {
    pub const NAME: &str = "aac";
    /// AAC-LC.
    pub const PARAMETER: &str = "mp4a.40.2";
    pub fn bits() -> u32 { crate::components::network::data().aac }
    pub fn new() -> Result<Encoder, String> { unsafe { Self::start().map_err(|e| format!("Windows' AAC encoder didn't start ({})", e.message())) } }
    unsafe fn start() -> windows::core::Result<Encoder> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let lib = LoadLibraryW(w!("mfplat.dll"))?;
            let find = |n: &[u8]| GetProcAddress(lib, PCSTR(n.as_ptr())).ok_or_else(windows::core::Error::from_thread);
            let startup: Startup = std::mem::transmute(find(b"MFStartup\0")?);
            let sample: Create = std::mem::transmute(find(b"MFCreateSample\0")?);
            let media_type: Create = std::mem::transmute(find(b"MFCreateMediaType\0")?);
            let buffer: CreateBuffer = std::mem::transmute(find(b"MFCreateMemoryBuffer\0")?);
            let shutdown: Shutdown = std::mem::transmute(find(b"MFShutdown\0")?);
            startup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            let api = Api { sample, media_type, buffer, shutdown };
            let e: IMFTransform = CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
            let kind = |sub: &windows::core::GUID| -> windows::core::Result<IMFMediaType> {
                let mut p = std::ptr::null_mut();
                (api.media_type)(&mut p).ok()?;
                let t = IMFMediaType::from_raw(p);
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                for (k, v) in [(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000), (&MF_MT_AUDIO_NUM_CHANNELS, 2)] { t.SetUINT32(k, v)?; }
                Ok(t)
            };
            let from = kind(&MFAudioFormat_PCM)?;
            from.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            from.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 48000 * 4)?;
            e.SetInputType(0, &from, 0)?;
            let to = kind(&MFAudioFormat_AAC)?;
            to.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, Self::bits() / 8)?;
            // 1: every piece carries its own description (ADTS), as Cast expects
            to.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 1)?;
            e.SetOutputType(0, &to, 0)?;
            let room = e.GetOutputStreamInfo(0)?.cbSize.max(8192);
            e.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            e.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Encoder { e, api, room, time: 0, ready: VecDeque::new() })
        }
    }
    /// One piece for each block of 1024 samples; the first few blocks give none yet.
    pub fn encode(&mut self, block: &[u8]) -> Option<Vec<u8>> {
        let _ = unsafe { self.put(block) };
        // never more than one waits, or the sound would come later and later
        while self.ready.len() > 2 { self.ready.pop_front(); }
        self.ready.pop_front()
    }
    unsafe fn sample(&self, room: u32) -> windows::core::Result<(IMFSample, IMFMediaBuffer)> {
        unsafe {
            let (mut s, mut b) = (std::ptr::null_mut(), std::ptr::null_mut());
            (self.api.sample)(&mut s).ok()?;
            let s = IMFSample::from_raw(s);
            (self.api.buffer)(room, &mut b).ok()?;
            let b = IMFMediaBuffer::from_raw(b);
            s.AddBuffer(&b)?;
            Ok((s, b))
        }
    }
    unsafe fn put(&mut self, block: &[u8]) -> windows::core::Result<()> {
        unsafe {
            let (s, b) = self.sample(block.len() as u32)?;
            let mut to = std::ptr::null_mut();
            b.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(block.as_ptr(), to, block.len());
            b.Unlock()?;
            b.SetCurrentLength(block.len() as u32)?;
            // in units of 100 ns
            let long = block.len() as i64 / 4 * 10_000_000 / 48000;
            s.SetSampleTime(self.time)?;
            s.SetSampleDuration(long)?;
            self.time += long;
            self.e.ProcessInput(0, &s, 0)?;
            loop {
                let (s, b) = self.sample(self.room)?;
                let mut out = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: std::mem::ManuallyDrop::new(Some(s)), dwStatus: 0, pEvents: std::mem::ManuallyDrop::new(None) }];
                let mut status = 0;
                let done = self.e.ProcessOutput(0, &mut out, &mut status);
                let [mut o] = out;
                std::mem::ManuallyDrop::drop(&mut o.pSample);
                std::mem::ManuallyDrop::drop(&mut o.pEvents);
                // it wants more sound first
                if done.is_err() { return Ok(()); }
                let (mut from, mut n) = (std::ptr::null_mut(), 0);
                b.Lock(&mut from, None, Some(&mut n))?;
                if n > 0 { self.ready.push_back(std::slice::from_raw_parts(from, n as usize).to_vec()); }
                b.Unlock()?;
            }
        }
    }
}
impl Drop for Encoder { fn drop(&mut self) { let _ = unsafe { self.e.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0) }; } }
