//! Windows Core Audio: endpoints, volumes, default device, sample format, per-app volumes and the
//! driver's own tone controls (device topology).

#![allow(non_snake_case)]

use super::*;
use crate::jacks::Jack;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_FriendlyName, PKEY_DeviceInterface_FriendlyName};
use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR, interface};

pub const POLL: Duration = Duration::from_millis(1500);

/// The hardware id behind an endpoint, e.g. "{1}.USB\VID_041E&PID_323A&MI_00\…".
const PKEY_DEVICE_PATH: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc), pid: 2 };

/// Undocumented but stable since Windows 7: the interface Windows' own Sound settings use to change the default device and format.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, id: PCWSTR, f: *mut *mut WAVEFORMATEX) -> HRESULT;
    fn GetDeviceFormat(&self, id: PCWSTR, default: i32, f: *mut *mut WAVEFORMATEX) -> HRESULT;
    fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, id: PCWSTR, endpoint: *const WAVEFORMATEX, mix: *const WAVEFORMATEX) -> HRESULT;
    fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, a: *mut i64, b: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, id: PCWSTR, a: *mut i64) -> HRESULT;
    fn GetShareMode(&self, id: PCWSTR, m: *mut std::ffi::c_void) -> HRESULT;
    fn SetShareMode(&self, id: PCWSTR, m: *mut std::ffi::c_void) -> HRESULT;
    fn GetPropertyValue(&self, id: PCWSTR, fx: i32, k: *const PROPERTYKEY, v: *mut std::ffi::c_void) -> HRESULT;
    fn SetPropertyValue(&self, id: PCWSTR, fx: i32, k: *const PROPERTYKEY, v: *mut std::ffi::c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const KSDATAFORMAT_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

pub struct Backend { devices: IMMDeviceEnumerator, formats: HashMap<String, Vec<Choice>>, speakers: HashMap<String, Vec<u32>>, /// What programs are called, by their file.
    names: std::cell::RefCell<HashMap<String, String>>,
    /// What each device's driver said last. Asking is slow, so it is asked again only after a while or a change.
    said: HashMap<String, Said> }
struct Said { at: Instant, unplugged: bool, jacks: Vec<Jack>, controls: Vec<DriverControl> }
const KEEP: Duration = Duration::from_secs(5);

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn err(e: windows::core::Error) -> String { e.message() }
unsafe fn take(p: PWSTR) -> String { unsafe { if p.is_null() { return String::new(); } let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s } }

fn property(d: &IMMDevice, key: &PROPERTYKEY) -> String {
    unsafe {
        let Ok(store) = d.OpenPropertyStore(STGM_READ) else { return String::new() };
        let Ok(mut v) = store.GetValue(key) else { return String::new() };
        let s = PropVariantToStringAlloc(&v).map(|p| take(p)).unwrap_or_default();
        let _ = PropVariantClear(&mut v);
        s
    }
}

fn channel_names(n: u32) -> Vec<&'static str> {
    match n {
        1 => vec!["Level"], 2 => vec!["Front left", "Front right"], 3 => vec!["Front left", "Front right", "Subwoofer"], 5 => vec!["Front left", "Front right", "Centre", "Rear left", "Rear right"], 4 => vec!["Front left", "Front right", "Rear left", "Rear right"],
        6 => vec!["Front left", "Front right", "Centre", "Subwoofer", "Rear left", "Rear right"],
        8 => vec!["Front left", "Front right", "Centre", "Subwoofer", "Rear left", "Rear right", "Side left", "Side right"],
        _ => vec![],
    }
}

/// A PCM format: `bits` used out of `container`.
fn wave(channels: u16, rate: u32, bits: u16, container: u16, mask: u32) -> WAVEFORMATEXTENSIBLE {
    let block = channels * container / 8;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX { wFormatTag: 0xFFFE, nChannels: channels, nSamplesPerSec: rate, nAvgBytesPerSec: rate * block as u32, nBlockAlign: block, wBitsPerSample: container, cbSize: 22 },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: bits }, dwChannelMask: mask, SubFormat: KSDATAFORMAT_PCM,
    }
}

const RATES: [u32; 6] = [44100, 48000, 88200, 96000, 176400, 192000];

fn format_name(rate: u32, bits: u16) -> String { format!("{bits}-bit, {} kHz", rate as f64 / 1000.0) }

fn policy() -> Result<IPolicyConfig, String> { unsafe { CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL).map_err(err) } }

/// (rate, bits, channels, mask, id) of the format Windows runs the device in.
fn device_format(id: &str) -> Option<(u32, u16, u16, u32)> {
    unsafe {
        let p = policy().ok()?;
        let w = wide(id);
        let mut f: *mut WAVEFORMATEX = std::ptr::null_mut();
        p.GetDeviceFormat(PCWSTR(w.as_ptr()), 0, &mut f).ok().ok()?;
        if f.is_null() { return None; }
        let b = f.read_unaligned();
        let (bits, mask) = if b.wFormatTag == 0xFFFE && b.cbSize >= 22 { let x = (f as *const WAVEFORMATEXTENSIBLE).read_unaligned(); (x.Samples.wValidBitsPerSample, x.dwChannelMask) }
            else { (b.wBitsPerSample, if b.nChannels == 1 { 4 } else { 3 }) };
        let r = (b.nSamplesPerSec, bits, b.nChannels, mask);
        CoTaskMemFree(Some(f as _));
        Some(r)
    }
}

/// Formats the hardware itself accepts, tried in exclusive mode.
fn supported(d: &IMMDevice, channels: u16, mask: u32) -> Vec<Choice> {
    unsafe {
        let Ok(client) = d.Activate::<IAudioClient>(CLSCTX_ALL, None) else { return vec![] };
        let mut v = vec![];
        for bits in [16u16, 24, 32] {
            for rate in RATES {
                let ok = containers(bits).iter().any(|c| { let w = wave(channels, rate, bits, *c, mask); client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &w.Format, None).is_ok() });
                if ok { v.push(Choice { id: format!("{rate}/{bits}"), name: format_name(rate, bits), available: true }); }
            }
        }
        v
    }
}
fn containers(bits: u16) -> &'static [u16] { match bits { 24 => &[24, 32], 16 => &[16], _ => &[32] } }

/// Speaker layouts (sets as in `speakers`) and the channel mask Windows uses for each.
const LAYOUTS: [(u32, u16, u32); 6] = [(0, 2, 0x3), (1, 3, 0xB), (4, 4, 0x33), (6, 5, 0x37), (7, 6, 0x3F), (15, 8, 0x63F)];

/// Layouts the hardware accepts at the rate and depth it runs at now.
fn layouts(d: &IMMDevice, rate: u32, bits: u16) -> Vec<(u32, WAVEFORMATEXTENSIBLE)> {
    unsafe {
        let Ok(client) = d.Activate::<IAudioClient>(CLSCTX_ALL, None) else { return vec![] };
        let ok = |n: u16, mask: u32| containers(bits).iter().map(|c| wave(n, rate, bits, *c, mask)).find(|w| client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &w.Format, None).is_ok());
        // 5.1 comes in two kinds: surround speakers behind or beside the listener
        LAYOUTS.iter().filter_map(|(set, n, mask)| ok(*n, *mask).or_else(|| if *set == 7 { ok(6, 0x60F) } else { None }).map(|w| (*set, w))).collect()
    }
}

fn set_format(endpoint: &str, w: &WAVEFORMATEXTENSIBLE) -> Result<(), String> {
    // Windows mixes in 32-bit float at the same rate
    let mut mix = wave(w.Format.nChannels, w.Format.nSamplesPerSec, 32, 32, w.dwChannelMask);
    mix.SubFormat = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
    let id = wide(endpoint);
    unsafe { policy()?.SetDeviceFormat(PCWSTR(id.as_ptr()), &w.Format, &mix.Format).ok().map_err(err) }
}

/// The sockets behind an endpoint, as the driver describes them.
fn jacks(all: &[PartInfo], name: &str, dir: Dir, unplugged: bool) -> Vec<Jack> {
    unsafe {
        let mut v = vec![];
        for p in all {
            let Some(k) = activate::<IKsJackDescription>(&p.part) else { continue };
            // without a sensor the driver always claims "connected"
            let senses = activate::<IKsJackDescription2>(&p.part).and_then(|k| k.GetJackDescription2(0).ok()).is_some_and(|x| x.JackCapabilities & 1 != 0);
            let n = k.GetJackCount().unwrap_or(0);
            for i in 0..n {
                let mut j = KSJACK_DESCRIPTION::default();
                if k.GetJackDescription(i, &mut j).is_err() { continue; }
                let there = j.IsConnected.as_bool() && !unplugged;
                let (front, back, hdmi) = (j.GeoLocation == eGeoLocFront, j.GeoLocation == eGeoLocRear || j.GeoLocation == eGeoLocRearPanel, j.GeoLocation == eGeoLocHDMI);
                // several sockets on one endpoint are the speaker pairs of a surround set
                let what = if n == 1 || dir == Dir::In { name.to_string() } else { match j.ChannelMapping { 0x3 => "Front speakers", 0xC => "Centre and subwoofer", 0x30 => "Rear speakers", 0x600 => "Side speakers", _ => name }.to_string() };
                let c = j.Color; // 0x00RRGGBB, 0 when unknown
                v.push(Jack { name: what, place: if front { "Front panel".into() } else if back { "Back panel".into() } else { String::new() }, color: (c != 0).then_some([(c >> 16) as u8, (c >> 8) as u8, c as u8]),
                    plugged: (senses || !there).then_some(there), out: dir == Dir::Out, digital: hdmi || j.ConnectionType == eConnTypeOptical || j.ConnectionType == eConnTypeOtherDigital, kind: if hdmi { "hdmi".into() } else { String::new() }, channel: String::new(), ..Default::default() });
            }
            if !v.is_empty() { break; }
        }
        if v.is_empty() && unplugged { v.push(Jack { name: name.into(), plugged: Some(false), out: dir == Dir::Out, ..Default::default() }); }
        v
    }
}

// ---- driver controls: walk the parts between the jack and the endpoint
struct PartInfo { part: IPart, id: u32, name: String, way: Way, about: String }

/// A number for a part that stays the same and is unique in all of the driver: its own number only is within one half of it.
unsafe fn part_id(p: &IPart) -> u32 {
    unsafe {
        let name = p.GetGlobalId().map(|n| take(n)).unwrap_or_default();
        if name.is_empty() { return p.GetLocalId().unwrap_or(0); }
        name.bytes().fold(0x811c9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x01000193))
    }
}
/// What an input is, for drivers that don't name it.
unsafe fn part_kind(p: &IPart) -> &'static str {
    let Ok(t) = (unsafe { p.GetSubType() }) else { return "" };
    match t {
        KSNODETYPE_MICROPHONE | KSNODETYPE_DESKTOP_MICROPHONE | KSNODETYPE_MICROPHONE_ARRAY | KSNODETYPE_PROCESSING_MICROPHONE_ARRAY => "Microphone",
        KSNODETYPE_LINE_CONNECTOR => "Line In", KSNODETYPE_SPDIF_INTERFACE => "SPDIF In", KSNODETYPE_DIGITAL_AUDIO_INTERFACE => "Digital in", KSNODETYPE_ANALOG_CONNECTOR => "Analog in", _ => "",
    }
}

fn parts(d: &IMMDevice, dir: Dir) -> Vec<PartInfo> {
    let mut out: Vec<PartInfo> = vec![];
    unsafe {
        let start = || -> windows::core::Result<IPart> { d.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetConnectedTo()?.cast() };
        let Ok(first) = start() else { return out };
        let (mut todo, mut seen) = (vec![first], HashSet::new());
        while let Some(p) = todo.pop() {
            let id = part_id(&p);
            if !seen.insert(id) || seen.len() > 300 { continue; }
            // The walk begins at the socket. An output's sound comes from there against the stream (incoming): through the
            // volumes to the mix, and on to the computer and every input played through. A microphone's sound flows on (outgoing).
            let list = if dir == Dir::Out { p.EnumPartsIncoming() } else { p.EnumPartsOutgoing() };
            let mut next = vec![];
            if let Ok(list) = list { for i in 0..list.GetCount().unwrap_or(0) { if let Ok(n) = list.GetPart(i) { next.push(part_id(&n)); todo.push(n); } } }
            let mut name = p.GetName().map(|n| take(n)).unwrap_or_default();
            let link = p.cast::<IConnector>().ok();
            let kind = link.as_ref().and_then(|c| c.GetType().ok());
            // Drivers are often made of two halves with a bridge between them: the way goes on behind it. The first part's
            // other side is the output itself, and a socket's or the computer's is another device in Windows' list.
            if !out.is_empty() && kind == Some(ConnectorType::Physical_Internal) && next.is_empty() && let Some(n) = link.as_ref().and_then(|c| c.GetConnectedTo().ok()).and_then(|c| c.cast::<IPart>().ok()) {
                next.push(part_id(&n));
                todo.push(n);
            }
            // An input without a socket of its own, as Bluetooth or a USB host port inside the device, counts as "internal".
            let end = match kind { None => End::No, Some(t) if t == ConnectorType::Software_IO || t == ConnectorType::Software_Fixed || t == ConnectorType::Network => End::Computer, Some(_) => End::Socket };
            if name.trim().is_empty() && end == End::Socket { name = part_kind(&p).into(); }
            let about = format!("{:?} {:?}", kind.map(|k| k.0), p.GetSubType().ok());
            out.push(PartInfo { part: p, id, name: name.clone(), way: Way { id, name, next, end }, about });
        }
    }
    // an input also flows on into the outputs that play it through: those parts are the output's, not the recording's
    if dir == Dir::In {
        let ways: Vec<Way> = out.iter().map(|p| Way { id: p.way.id, name: String::new(), next: p.way.next.clone(), end: p.way.end }).collect();
        out.retain(|p| ends(&ways, p.id).iter().any(|e| e.end == End::Computer));
    }
    out
}

/// How the drivers describe their parts, as text: shows why something is or isn't in the Mixer.
pub fn report() -> Result<String, String> {
    use std::fmt::Write;
    let mut s = format!("AudioDeck {}\r\n", env!("AUDIODECK_VERSION"));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
        for (flow, dir) in [(eRender, Dir::Out), (eCapture, Dir::In)] {
            let list = all.EnumAudioEndpoints(flow, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)).map_err(err)?;
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(d) = list.Item(i) else { continue };
                let _ = write!(s, "\r\n== {} {}\r\n", if dir == Dir::Out { "Output" } else { "Input" }, property(&d, &PKEY_Device_FriendlyName));
                let all = parts(&d, dir);
                for p in &all {
                    let has = [("volume", activate::<IAudioVolumeLevel>(&p.part).is_some()), ("mute", activate::<IAudioMute>(&p.part).is_some()), ("choice", activate::<IAudioInputSelector>(&p.part).is_some())];
                    let _ = write!(s, "{:08x} \"{}\" {:?} {} -> {}{}\r\n", p.id, p.name, p.way.end, p.about, p.way.next.iter().map(|n| format!("{n:08x}")).collect::<Vec<_>>().join(" "),
                        has.iter().filter(|h| h.1).map(|h| format!(" [{}]", h.0)).collect::<String>());
                }
                for c in driver_controls(&all, dir) { let _ = write!(s, "   in the Mixer: {} {:?} {:?}\r\n", c.name, c.input, c.kind); }
            }
        }
    }
    Ok(s)
}

fn activate<T: Interface>(p: &IPart) -> Option<T> {
    unsafe {
        let mut o = std::ptr::null_mut();
        p.Activate(CLSCTX_ALL.0, &T::IID, Some(&mut o)).ok()?;
        if o.is_null() { None } else { Some(T::from_raw(o)) }
    }
}

fn level(l: &IPerChannelDbLevel) -> Option<DriverKind> {
    unsafe {
        let (mut min, mut max, mut step) = (0f32, 0f32, 0f32);
        l.GetLevelRange(0, &mut min, &mut max, &mut step).ok()?;
        (max > min).then_some(DriverKind::Level { db: l.GetLevel(0).ok()?, min, max, step: if step > 0.0 { step } else { 0.5 } })
    }
}

fn driver_controls(all: &[PartInfo], dir: Dir) -> Vec<DriverControl> {
    let mut v = vec![];
    let ways: Vec<Way> = all.iter().map(|p| Way { id: p.way.id, name: p.way.name.clone(), next: p.way.next.clone(), end: p.way.end }).collect();
    for p in all {
        let input = if dir == Dir::Out { input_of(&ways, p.id) } else { None };
        let called = input.as_ref().unwrap_or(&p.name);
        // the main volume and mute are AudioDeck's own Volume already
        let main = input.is_none() && (dir == Dir::Out || matches!(p.name.to_lowercase().as_str(), "" | "volume" | "mute" | "master" | "master volume" | "master mute"));
        let mut add = |tag: &str, fallback: &str, kind: Option<DriverKind>| if let Some(kind) = kind.filter(|_| !(main && matches!(tag, "volume" | "mute"))) {
            let name = match tag { "volume" | "mute" if !called.is_empty() => format!("{called} {}", if tag == "mute" { "mute" } else { "level" }), _ => fallback.to_string() };
            v.push(DriverControl { id: format!("{}:{tag}", p.id), name, kind, input: input.clone() });
        };
        unsafe {
            add("bass", "Bass", activate::<IAudioBass>(&p.part).and_then(|x| level(&x)));
            add("mid", "Midrange", activate::<IAudioMidrange>(&p.part).and_then(|x| level(&x)));
            add("treble", "Treble", activate::<IAudioTreble>(&p.part).and_then(|x| level(&x)));
            add("loudness", "Loudness", activate::<IAudioLoudness>(&p.part).and_then(|x| x.GetEnabled().ok()).map(|b| DriverKind::Switch(b.as_bool())));
            add("agc", "Automatic gain control", activate::<IAudioAutoGainControl>(&p.part).and_then(|x| x.GetEnabled().ok()).map(|b| DriverKind::Switch(b.as_bool())));
            add("volume", "Level", activate::<IAudioVolumeLevel>(&p.part).and_then(|x| level(&x)));
            add("mute", "Mute", activate::<IAudioMute>(&p.part).and_then(|x| x.GetMute().ok()).map(|b| DriverKind::Switch(b.as_bool())));
        }
    }
    v
}

fn process_file(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        if ok { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() }
    }
}
/// "C:\\…\\msedge.exe" → "Msedge"
fn file_name(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or("");
    let stem = file.strip_suffix(".exe").unwrap_or(file);
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// The description a program carries in its file, as the Task Manager shows it.
fn described(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    unsafe {
        let file = wide(path);
        let size = GetFileVersionInfoSizeW(PCWSTR(file.as_ptr()), None);
        if size == 0 { return None; }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(file.as_ptr()), None, size, data.as_mut_ptr() as _).ok()?;
        let ask = |key: &str| {
            let (key, mut p, mut n) = (wide(key), std::ptr::null_mut(), 0u32);
            (VerQueryValueW(data.as_ptr() as _, PCWSTR(key.as_ptr()), &mut p, &mut n).as_bool() && !p.is_null() && n > 0).then_some((p as *const u16, n as usize))
        };
        // the languages the file has, each as two numbers; then the usual English ones
        let mut langs = vec![];
        if let Some((p, n)) = ask("\\VarFileInfo\\Translation") && n >= 4 { langs.push((p.read_unaligned(), p.add(1).read_unaligned())); }
        langs.extend([(0x409, 0x4b0), (0x409, 0x4e4)]);
        langs.into_iter().find_map(|(l, c)| {
            let (p, n) = ask(&format!("\\StringFileInfo\\{l:04x}{c:04x}\\FileDescription"))?;
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).trim_end_matches('\0').trim().to_string();
            (!s.is_empty()).then_some(s)
        })
    }
}

impl Backend {
    pub fn new(_changed: impl Fn() + Send + 'static) -> Result<Backend, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Ok(Backend { devices: CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?, formats: HashMap::new(), speakers: HashMap::new(), names: Default::default(), said: HashMap::new() })
        }
    }
    fn device(&self, id: &str) -> Result<IMMDevice, String> { let w = wide(id); unsafe { self.devices.GetDevice(PCWSTR(w.as_ptr())).map_err(err) } }

    pub fn snapshot(&mut self) -> Result<State, String> {
        let mut st = State::default();
        for (flow, dir) in [(eRender, Dir::Out), (eCapture, Dir::In)] {
            unsafe {
                let default = self.devices.GetDefaultAudioEndpoint(flow, eConsole).and_then(|d| d.GetId()).map(|p| take(p)).unwrap_or_default();
                let list = self.devices.EnumAudioEndpoints(flow, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)).map_err(err)?;
                for i in 0..list.GetCount().unwrap_or(0) {
                    // a device can disappear at any moment: skip it instead of failing the whole list
                    let Ok(d) = list.Item(i) else { continue };
                    let Ok(id) = d.GetId().map(|p| take(p)) else { continue };
                    let card_name = property(&d, &PKEY_DeviceInterface_FriendlyName);
                    let path = property(&d, &PKEY_DEVICE_PATH);
                    let card = card_id(&path, &card_name);
                    if !st.cards.iter().any(|c| c.id == card) {
                        st.cards.push(Card { id: card.clone(), name: if card_name.is_empty() { "Sound device".into() } else { card_name }, hardware: path.clone(), bluetooth: path.to_uppercase().contains("BTH"), ..Default::default() });
                    }
                    let name = property(&d, &PKEY_Device_FriendlyName);
                    let unplugged = d.GetState().is_ok_and(|s| s == DEVICE_STATE_UNPLUGGED);
                    // "Headphones (Realtek Audio)" → "Headphones"
                    let short = name.split(" (").next().unwrap_or(&name).to_string();
                    if self.said.get(&id).is_none_or(|s| s.unplugged != unplugged || s.at.elapsed() > KEEP) {
                        let all = parts(&d, dir);
                        self.said.insert(id.clone(), Said { at: Instant::now(), unplugged, jacks: jacks(&all, &short, dir, unplugged), controls: if unplugged { vec![] } else { driver_controls(&all, dir) } });
                    }
                    let (sockets, controls) = self.said.get(&id).map(|s| (s.jacks.clone(), s.controls.clone())).unwrap_or_default();
                    if let Some(c) = st.cards.iter_mut().find(|c| c.id == card) { c.jacks.extend(sockets); }
                    if unplugged { continue; }
                    let Ok(vol) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else { continue };
                    let n = vol.GetChannelCount().unwrap_or(0);
                    let names = channel_names(n);
                    // per-channel scalars are relative to nothing else: the master is their maximum
                    let channels = (0..n).map(|c| (names.get(c as usize).map_or_else(|| format!("Channel {}", c + 1), |s| s.to_string()), vol.GetChannelVolumeLevelScalar(c).unwrap_or(0.0))).collect();
                    let f = device_format(&id);
                    let formats = match (self.formats.get(&id), f) {
                        (Some(x), _) => x.clone(),
                        (None, Some((_, _, ch, mask))) => { let x = supported(&d, ch, mask); self.formats.insert(id.clone(), x.clone()); x }
                        _ => vec![],
                    };
                    let speakers = match (self.speakers.get(&id), f) {
                        (Some(x), _) => x.clone(),
                        (None, Some((rate, bits, ..))) if dir == Dir::Out => { let x: Vec<u32> = layouts(&d, rate, bits).into_iter().map(|l| l.0).collect(); self.speakers.insert(id.clone(), x.clone()); x }
                        _ => vec![],
                    };
                    st.endpoints.push(Endpoint {
                        name, card, dir, channels, muted: vol.GetMute().map(|b| b.as_bool()).unwrap_or(false), default: id == default, ports: vec![], port: String::new(),
                        formats, format: f.map(|(r, b, ..)| format!("{r}/{b}")).unwrap_or_default(), controls, layout: String::new(), speakers, id: id.clone(),
                    });
                    self.sessions(&d, &id, dir, &mut st.apps);
                }
            }
        }
        // devices that are gone are forgotten
        self.said.retain(|_, s| s.at.elapsed() < KEEP * 6);
        Ok(st)
    }

    fn sessions(&self, d: &IMMDevice, endpoint: &str, dir: Dir, out: &mut Vec<App>) {
        each_session(d, |id, s, v| unsafe {
            if s.GetState().is_ok_and(|x| x == AudioSessionStateExpired) { return; }
            let pid = s.GetProcessId().unwrap_or(0);
            let system = s.IsSystemSoundsSession() == HRESULT(0);
            // the program's own name for people ("Microsoft Edge"), then what the sound is called, then the file ("Msedge")
            let said = s.GetDisplayName().map(|p| take(p)).unwrap_or_default();
            let said = if said.starts_with('@') { String::new() } else { said };
            let file = if system { String::new() } else { process_file(pid) };
            let name = if system { "System sounds".to_string() } else { [self.program_name(&file), said.clone(), file_name(&file)].into_iter().find(|n| !n.is_empty()).unwrap_or_default() };
            if name.is_empty() { return; }
            let title = if said.eq_ignore_ascii_case(&name) || system { String::new() } else { said };
            out.push(App { id, title, program: name.clone(), name, dir, volume: v.GetMasterVolume().unwrap_or(1.0), muted: v.GetMute().map(|b| b.as_bool()).unwrap_or(false), endpoint: endpoint.into(), movable: false, node: String::new(),
                playing: s.GetState().is_ok_and(|x| x == AudioSessionStateActive) });
        });
    }

    fn program_name(&self, path: &str) -> String {
        if path.is_empty() { return String::new(); }
        self.names.borrow_mut().entry(path.into()).or_insert_with(|| described(path).unwrap_or_default()).clone()
    }

    /// Does something to every sound of an app.
    fn with_session(&self, id: &str, f: impl Fn(&ISimpleAudioVolume) -> windows::core::Result<()>) -> Result<(), String> {
        let (mut found, mut result) = (false, Ok(()));
        for flow in [eRender, eCapture] {
            let Ok(list) = (unsafe { self.devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }) else { continue };
            for i in 0..unsafe { list.GetCount() }.unwrap_or(0) {
                let Ok(d) = (unsafe { list.Item(i) }) else { continue };
                each_session(&d, |sid, _, v| if id.lines().any(|x| x == sid) { found = true; result = f(v).map_err(err); });
            }
        }
        if found { result } else { Err("That app has stopped playing".into()) }
    }

    pub fn run(&mut self, a: &Action) -> Result<(), String> {
        unsafe {
            let none = std::ptr::null();
            match a {
                Action::Volume { endpoint, channels, .. } => {
                    let v: IAudioEndpointVolume = self.device(endpoint)?.Activate(CLSCTX_ALL, None).map_err(err)?;
                    for (i, c) in channels.iter().enumerate() { v.SetChannelVolumeLevelScalar(i as u32, c.clamp(0.0, 1.0), none).map_err(err)?; }
                    Ok(())
                }
                Action::Mute { endpoint, on, .. } => { let v: IAudioEndpointVolume = self.device(endpoint)?.Activate(CLSCTX_ALL, None).map_err(err)?; v.SetMute(*on, none).map_err(err) }
                Action::Default { endpoint, .. } => {
                    let (p, w) = (policy()?, wide(endpoint));
                    for role in [eConsole, eMultimedia, eCommunications] { p.SetDefaultEndpoint(PCWSTR(w.as_ptr()), role).ok().map_err(err)?; }
                    Ok(())
                }
                Action::Format { endpoint, format } => {
                    let (rate, bits) = format.split_once('/').and_then(|(r, b)| Some((r.parse().ok()?, b.parse().ok()?))).ok_or("Unknown format")?;
                    let (_, _, ch, mask) = device_format(endpoint).ok_or("Windows doesn't report this device's format")?;
                    let d = self.device(endpoint)?;
                    let client: IAudioClient = d.Activate(CLSCTX_ALL, None).map_err(err)?;
                    let w = containers(bits).iter().map(|c| wave(ch, rate, bits, *c, mask)).find(|w| client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &w.Format, None).is_ok()).ok_or("The device doesn't support that format")?;
                    set_format(endpoint, &w)
                }
                Action::Speakers { endpoint, set } => {
                    let (rate, bits, ..) = device_format(endpoint).ok_or("Windows doesn't report this device's format")?;
                    let w = layouts(&self.device(endpoint)?, rate, bits).into_iter().find(|l| l.0 == *set).ok_or("The device doesn't support that speaker layout")?.1;
                    self.formats.remove(endpoint); // other layouts allow other rates
                    set_format(endpoint, &w)
                }
                Action::Driver { endpoint, control, value } => {
                    self.said.remove(endpoint);
                    let d = self.device(endpoint)?;
                    let flow = d.cast::<IMMEndpoint>().and_then(|e| e.GetDataFlow()).map_err(err)?;
                    let (id, tag) = control.split_once(':').ok_or("Unknown control")?;
                    let id: u32 = id.parse().map_err(|_| "Unknown control")?;
                    let p = parts(&d, if flow == eRender { Dir::Out } else { Dir::In }).into_iter().find(|p| p.id == id).ok_or("The device no longer has this control")?.part;
                    let on = *value > 0.5;
                    let gone = "The device no longer has this control";
                    match tag {
                        "bass" => activate::<IAudioBass>(&p).ok_or(gone)?.SetLevelUniform(*value, Some(none)),
                        "mid" => activate::<IAudioMidrange>(&p).ok_or(gone)?.SetLevelUniform(*value, Some(none)),
                        "treble" => activate::<IAudioTreble>(&p).ok_or(gone)?.SetLevelUniform(*value, Some(none)),
                        "volume" => activate::<IAudioVolumeLevel>(&p).ok_or(gone)?.SetLevelUniform(*value, Some(none)),
                        "loudness" => activate::<IAudioLoudness>(&p).ok_or(gone)?.SetEnabled(on, Some(none)),
                        "agc" => activate::<IAudioAutoGainControl>(&p).ok_or(gone)?.SetEnabled(on, Some(none)),
                        _ => activate::<IAudioMute>(&p).ok_or(gone)?.SetMute(on, Some(none)),
                    }.map_err(err)
                }
                Action::AppVolume { app, volume, .. } => self.with_session(app, |v| v.SetMasterVolume(volume.clamp(0.0, 1.0), none)),
                Action::AppMute { app, on, .. } => self.with_session(app, |v| v.SetMute(*on, none)),
                Action::Mode { .. } | Action::Port { .. } | Action::AppMove { .. } | Action::Rate(_) | Action::Quantum(_) => Err("Not available on Windows".into()),
            }
        }
    }
}

fn each_session(d: &IMMDevice, mut f: impl FnMut(String, &IAudioSessionControl2, &ISimpleAudioVolume)) {
    unsafe {
        let Ok(m) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return };
        let Ok(list) = m.GetSessionEnumerator() else { return };
        for i in 0..list.GetCount().unwrap_or(0) {
            let Ok(s) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            let Ok(v) = s.cast::<ISimpleAudioVolume>() else { continue };
            let Ok(id) = s.GetSessionInstanceIdentifier().map(|p| take(p)) else { continue };
            f(id, &s, &v);
        }
    }
}

/// Endpoints of one physical card share everything but the interface and instance suffix.
fn card_id(path: &str, name: &str) -> String {
    let p = path.to_uppercase();
    let hw = p.split_once('.').map_or(&*p, |x| x.1);
    let mut seg = hw.split('\\');
    let (bus, dev, inst) = (seg.next().unwrap_or(""), seg.next().unwrap_or(""), seg.next().unwrap_or(""));
    match bus {
        // USB: MI_xx is the interface; the instance id starts with the port
        "USB" => { let i = inst.rsplit_once('&').map_or(inst, |x| x.0); format!("{bus}\\{}\\{i}", dev.split("&MI_").next().unwrap_or(dev)) }
        // HD Audio: a chip has one function; the instance id tells two graphics cards apart
        "HDAUDIO" | "INTELAUDIO" => format!("{bus}\\{dev}\\{inst}"),
        _ => format!("name:{name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::card_id;
    #[test]
    fn groups_usb_interfaces() {
        assert_eq!(card_id(r"{1}.USB\VID_041E&PID_323A&MI_00\7&1a2b&0&0000", "a"), card_id(r"{1}.USB\VID_041E&PID_323A&MI_01\7&1a2b&0&0001", "b").replace("x", ""));
    }
}

/// Plays the tone on one channel of a device, in the format the device is running at.
pub fn test_tone(e: &Endpoint, channel: usize, freq: f32) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(err)?;
        let id = wide(&e.id);
        let client = all.GetDevice(PCWSTR(id.as_ptr())).and_then(|d| d.Activate::<IAudioClient>(CLSCTX_ALL, None)).map_err(err)?;
        let f = client.GetMixFormat().map_err(err)?;
        let (rate, n, bits) = ((*f).nSamplesPerSec as f32, (*f).nChannels as usize, (*f).wBitsPerSample);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        init.map_err(err)?;
        // the shared mixer works in 32-bit float on every Windows since Vista
        if bits != 32 || channel >= n { return Err("The test sound couldn't be played".into()); }
        let size = client.GetBufferSize().map_err(err)?;
        let out: IAudioRenderClient = client.GetService().map_err(err)?;
        let total = (TONE_SECONDS * rate) as usize;
        let mut at = 0;
        client.Start().map_err(err)?;
        while at < total {
            let room = (size - client.GetCurrentPadding().map_err(err)?).min((total - at) as u32);
            if room == 0 { std::thread::sleep(Duration::from_millis(10)); continue; }
            let buf = std::slice::from_raw_parts_mut(out.GetBuffer(room).map_err(err)? as *mut f32, room as usize * n);
            for (i, frame) in buf.chunks_mut(n).enumerate() { frame.fill(0.0); frame[channel] = tone((at + i) as f32 / rate, freq); }
            out.ReleaseBuffer(room, 0).map_err(err)?;
            at += room as usize;
        }
        std::thread::sleep(Duration::from_millis(220));
        client.Stop().map_err(err)
    }
}
