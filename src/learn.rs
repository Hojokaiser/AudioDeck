//! Works out a device's commands by watching what its maker's app sends (USBPcap on Windows, the kernel's USB monitor on Linux).

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct Packet { pub time: f64, pub data: Vec<u8> }

#[derive(Debug, Clone, Default)]
pub struct Learned { pub send: Vec<String>, pub kind: String, pub min: f64, pub max: f64, pub changes: usize, pub choices: Vec<f64>, pub problem: Option<String> }
impl Learned {
    pub fn describe(&self) -> String {
        let f = |v: f64| if v.fract() == 0.0 || v.abs() >= 10.0 { format!("{v:.0}") } else { format!("{v:.2}") };
        match self.kind.as_str() { "bool" => "switch".into(), "enum" => format!("choice of {}", self.choices.len()), _ => format!("slider from {} to {}", f(self.min), f(self.max)) }
    }
}

type Row = (Vec<u8>, usize);

fn hex(d: &[u8]) -> String { d.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ") }
fn distinct(g: &[Row]) -> usize { g.iter().map(|x| &x.0).collect::<HashSet<_>>().len() }
fn group(rows: Vec<Row>, key: impl Fn(&[u8]) -> Vec<u8>) -> Vec<Vec<Row>> {
    let mut out: indexmap::IndexMap<Vec<u8>, Vec<Row>> = indexmap::IndexMap::new();
    for r in rows { out.entry(key(&r.0)).or_default().push(r); }
    out.into_values().collect()
}
/// Rows padded to one length, and the columns that change.
fn varying(g: &[Row]) -> (Vec<usize>, Vec<Vec<u8>>) {
    let len = g.iter().map(|x| x.0.len()).max().unwrap_or(0) + 3; // room for a value whose last bytes are zero (trimmed off)
    let rows: Vec<Vec<u8>> = g.iter().map(|x| { let mut r = x.0.clone(); r.resize(len, 0); r }).collect();
    ((0..len).filter(|i| rows.iter().any(|r| r[*i] != rows[0][*i])).collect(), rows)
}
/// Commands can share a prefix (one "set" per effect): split on the first changing byte until the changes fit one value.
fn leaves(g: Vec<Row>, out: &mut Vec<Vec<Row>>) {
    let v = varying(&g).0;
    let (Some(lo), Some(hi)) = (v.first().copied(), v.last().copied()) else { return };
    if hi - lo < 4 { out.push(g); return; }
    let parts = group(g, |d| vec![d.get(lo).copied().unwrap_or(0)]);
    if parts.len() == 1 { return; }
    for p in parts { if distinct(&p) >= 2 { leaves(p, out); } }
}

/// Every command whose value changed while recording, most likely first. `kind` is what the user said it is.
pub fn infer(packets: &[Packet], kind: Option<&str>) -> Vec<Learned> {
    let fail = |w: &str| vec![Learned { problem: Some(w.into()), ..Default::default() }];
    let mut sorted = packets.to_vec();
    sorted.sort_by(|a, b| a.time.total_cmp(&b.time));
    let list: Vec<Vec<u8>> = sorted.into_iter().filter(|p| !p.data.is_empty()).map(|mut p| { while p.data.len() > 1 && p.data.last() == Some(&0) { p.data.pop(); } p.data }).collect();
    if list.is_empty() { return fail("Nothing was sent to the device. Was the maker's app connected to it?"); }
    let groups = group(list.iter().cloned().enumerate().map(|(i, d)| (d, i)).collect(), |d| d[..d.len().min(2)].to_vec());
    let once = groups.iter().all(|g| distinct(g) < 2);
    let mut parts = vec![];
    for g in groups { if distinct(&g) >= 2 { leaves(g, &mut parts); } }
    let mut found: Vec<(Vec<Row>, Learned)> = parts.into_iter().filter_map(|g| from_group(&g, &list).map(|l| (g, l))).collect();
    // packets that only ever follow a change (the app reading back, or an "apply") aren't settings
    let followers: HashSet<&Vec<u8>> = found.iter().flat_map(|f| &f.0).filter_map(|m| list.get(m.1 + 1)).collect();
    let real: Vec<bool> = found.iter().map(|f| !f.0.iter().all(|m| followers.contains(&m.0))).collect();
    if real.iter().any(|r| *r) { let mut it = real.iter(); found.retain(|_| *it.next().unwrap()); }
    found.sort_by_key(|(g, l)| std::cmp::Reverse((kind == Some(l.kind.as_str()), distinct(g), g.len())));
    if !found.is_empty() { return found.into_iter().map(|f| f.1).collect(); }
    fail(if once { "The setting was only changed once. Change it back and forth a few times while recording." } else { "Too many bytes changed at once to tell which one is the setting. Try changing only this one setting." })
}

fn value(fmt: &str, s: &[u8]) -> f64 {
    match fmt {
        "f32be" => f32::from_be_bytes(s[..4].try_into().unwrap()) as f64, "f32le" => f32::from_le_bytes(s[..4].try_into().unwrap()) as f64,
        "u16le" => u16::from_le_bytes([s[0], s[1]]) as f64, "u32le" => u32::from_le_bytes(s[..4].try_into().unwrap()) as f64, _ => s[0] as f64,
    }
}

fn from_group(g: &[Row], list: &[Vec<u8>]) -> Option<Learned> {
    let (v, rows) = varying(g);
    let (len, lo, hi) = (rows[0].len(), *v.first()?, *v.last()?);
    let read = |fmt: &str, at: usize| rows.iter().map(|r| value(fmt, &r[at..])).collect::<Vec<_>>();
    let mut field = None;
    if lo == hi && rows.iter().all(|r| r[lo] <= 1) { field = Some(("u8", lo, 1)); }
    if field.is_none() && hi - lo < 4 {
        'found: for fmt in ["f32be", "f32le"] {
            for at in hi.saturating_sub(3)..=lo {
                if at + 4 > len { break; }
                let x = read(fmt, at);
                // settings are round numbers: at most two decimals
                if x.iter().all(|v| v.is_finite() && (*v == 0.0 || v.abs() >= 1e-4) && v.abs() <= 1e5 && (v * 100.0 - (v * 100.0).round()).abs() < 1e-3) && x.iter().any(|v| *v != 0.0) { field = Some((fmt, at, 4)); break 'found; }
            }
        }
    }
    let (fmt, at, size) = match field { Some(f) => f, None if lo == hi => ("u8", lo, 1), None if hi - lo < 2 => ("u16le", lo, 2), None if hi - lo < 4 && lo + 4 <= len => ("u32le", lo, 4), _ => return None };
    let vals = read(fmt, at);
    let mut tokens: Vec<String> = (0..len).filter(|i| *i <= at || *i >= at + size).map(|i| if i == at { format!("{{value:{fmt}}}") } else { format!("{:02X}", rows[0][i]) }).collect();
    while tokens.len() > 1 && tokens.last().is_some_and(|t| t == "00") { tokens.pop(); }
    let mut send = vec![tokens.join(" ")];
    // a fixed packet after every change (e.g. "apply") is sent too
    let after: Vec<_> = g.iter().map(|m| list.get(m.1 + 1)).collect();
    if let Some(a) = after[0] && after.iter().all(|x| *x == Some(a)) && !g.iter().any(|m| m.0 == *a) { send.push(hex(a)); }
    let mut order: Vec<f64> = vec![];
    for v in &vals { if !order.contains(v) { order.push(*v); } }
    let mut d = order.clone();
    d.sort_by(f64::total_cmp);
    let (min, max, n) = (d[0], d[d.len() - 1], d.len());
    let l = |kind: &str, min, max, choices| Some(Learned { send: send.clone(), kind: kind.into(), min, max, changes: n, choices, problem: None });
    if vals.iter().all(|v| *v == 0.0 || *v == 1.0) { return l("bool", 0.0, 1.0, vec![]); }
    // a few far-apart raw values (1 and 0x80000000) are a choice, not a slider
    let spread = n >= 2 && (max - min) / (n - 1) as f64 > 1000.0;
    if n <= 4 && (spread || (n <= 3 && !fmt.starts_with('f'))) { return l("enum", min, max, order); }
    l("number", min, max, vec![])
}

/// HID output reports sent to one device in a USBPcap recording (pcap, link type 249). The device is found by its descriptor.
pub fn read_pcap(b: &[u8], vid: &str, pid: &str) -> Result<Vec<Packet>, String> {
    let u16a = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32a = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let mut out = vec![];
    if b.len() < 24 { return Ok(out); }
    let magic = u32a(b, 0);
    if magic != 0xA1B2C3D4 && magic != 0xA1B23C4D { return Err("This isn't a .pcap recording. In Wireshark, save it as \"pcap\", not \"pcapng\".".into()); }
    if u32a(b, 20) != 249 { return Err("This recording wasn't made with USBPcap on Windows.".into()); }
    let want = (u16::from_str_radix(vid, 16).map_err(|e| e.to_string())?, u16::from_str_radix(pid, 16).map_err(|e| e.to_string())?);
    let strip = |d: &[u8], id: u8| if id != 0 && d.first() == Some(&id) { d[1..].to_vec() } else { d.to_vec() };
    let mut target = HashSet::new();
    let mut pending: HashMap<u64, u8> = HashMap::new(); // request → report id, when the data comes in a second stage
    let mut pos = 24;
    while pos + 16 <= b.len() {
        let time = u32a(b, pos) as f64 + u32a(b, pos + 4) as f64 / if magic == 0xA1B23C4D { 1e9 } else { 1e6 };
        let incl = u32a(b, pos + 8) as usize;
        let start = pos + 16;
        pos = start.saturating_add(incl);
        if incl < 27 || pos > b.len() { break; }
        let r = &b[start..pos];
        let head = u16a(r, 0) as usize;
        if head > incl { continue; }
        let irp = u64::from_le_bytes(r[2..10].try_into().unwrap());
        let (from_device, addr, endpoint, transfer) = (r[16] & 1 != 0, (u16a(r, 17), u16a(r, 19)), r[21], r[22]);
        let stage = if transfer == 2 && head >= 28 { r[27] as i32 } else { -1 };
        let data = &r[head..incl.min(head + u32a(r, 23) as usize)];
        if transfer == 2 && from_device && data.len() >= 12 && data[0] == 0x12 && data[1] == 1 {
            if (u16a(data, 8), u16a(data, 10)) == want { target.insert(addr); }
            continue;
        }
        if from_device || !target.contains(&addr) { continue; }
        if transfer == 2 && stage == 0 && data.len() >= 8 {
            // SET_REPORT of an output report
            if data[0] != 0x21 || data[1] != 9 || data[3] != 2 { continue; }
            if data.len() > 8 { out.push(Packet { time, data: strip(&data[8..], data[2]) }) } else { pending.insert(irp, data[2]); }
        } else if transfer == 2 && stage == 1 && !data.is_empty() { if let Some(id) = pending.remove(&irp) { out.push(Packet { time, data: strip(data, id) }); } }
        else if transfer == 1 && endpoint & 0x80 == 0 && !data.is_empty() { out.push(Packet { time, data: data.to_vec() }); }
    }
    Ok(out)
}

/// One event of Linux's USB monitor, as read from /dev/usbmonN: a 48-byte header (struct mon_bin_hdr), then the data.
/// Gives the output report in it, if it was sent to this device.
#[cfg_attr(windows, allow(dead_code))]
fn usbmon_report(h: &[u8; 48], data: &[u8], device: u8) -> Option<Packet> {
    let (kind, transfer, endpoint) = (h[8], h[9], h[10]);
    if kind != b'S' || h[11] != device || h[15] != 0 || data.is_empty() { return None; } // submitted, with data
    let time = i64::from_le_bytes(h[16..24].try_into().unwrap()) as f64 + i32::from_le_bytes(h[24..28].try_into().unwrap()) as f64 / 1e6;
    let data = match transfer {
        2 if h[14] == 0 && h[40] == 0x21 && h[41] == 9 && h[43] == 2 => if h[42] != 0 && data[0] == h[42] { &data[1..] } else { data }, // SET_REPORT of an output report
        1 if endpoint & 0x80 == 0 => data,
        _ => return None,
    };
    Some(Packet { time, data: data.to_vec() })
}

// ------------------------------------------------------------------ recording
pub fn now() -> f64 { std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) }
pub use recorder::*;

#[cfg(target_os = "linux")]
mod recorder {
    use super::*;
    use crate::detect::Detected;
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}};

    pub fn available() -> bool { true }

    /// Keeps what is sent to one device; everything else on the bus is dropped as it comes in.
    #[derive(Clone)]
    pub struct Recorder { got: Arc<Mutex<Vec<Packet>>>, run: Arc<AtomicBool> }
    impl Recorder {
        pub fn start(h: &Detected) -> Result<Recorder, String> {
            let number = |f: &str| std::fs::read_to_string(format!("/sys/bus/usb/devices/{}/{f}", h.parent)).ok().and_then(|s| s.trim().parse::<u8>().ok()).ok_or("The device was unplugged");
            let (bus, device) = (number("busnum")?, number("devnum")?);
            let mut pipe = crate::access::usb_traffic(bus)?;
            let rec = Recorder { got: Default::default(), run: Arc::new(AtomicBool::new(true)) };
            let r = rec.clone();
            std::thread::spawn(move || {
                let (mut head, mut data) = ([0u8; 48], vec![]);
                while r.run.load(Relaxed) {
                    let mut p = libc::pollfd { fd: pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                    if unsafe { libc::poll(&mut p, 1, 300) } == 0 { continue; }
                    if pipe.read_exact(&mut head).is_err() { break; }
                    data.resize(u32::from_le_bytes(head[36..40].try_into().unwrap()) as usize, 0);
                    if data.len() > 1 << 22 || pipe.read_exact(&mut data).is_err() { break; }
                    if let Some(p) = usbmon_report(&head, &data, device) { r.got.lock().unwrap().push(p); }
                }
                r.run.store(false, Relaxed); // the pipe closes here, and with it the helper ends
            });
            Ok(rec)
        }
        pub fn running(&self) -> bool { self.run.load(Relaxed) }
        pub fn packets(&self, from: f64, to: f64) -> Vec<Packet> {
            std::thread::sleep(std::time::Duration::from_millis(300));
            self.got.lock().unwrap().iter().filter(|p| p.time >= from && p.time <= to).cloned().collect()
        }
        pub fn stop(&self) { self.run.store(false, Relaxed); }
    }
}

#[cfg(windows)]
mod recorder {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn tool() -> PathBuf { PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join("USBPcap").join("USBPcapCMD.exe") }
    pub fn available() -> bool { tool().is_file() }

    /// USBPcap needs administrator rights, so one elevated helper records every USB hub until a "stop" file appears.
    #[derive(Clone)]
    pub struct Recorder { dir: PathBuf, vid: String, pid: String }
    impl Recorder {
        pub fn running(&self) -> bool { true }
        pub fn start(h: &crate::detect::Detected) -> Result<Recorder, String> {
            let (vid, pid) = (h.vid.clone().unwrap_or_default(), h.pid.clone().unwrap_or_default());
            use std::os::windows::process::CommandExt;
            let dir = crate::profile::shared_temp().join(format!("AudioDeck-recording-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let q = |p: &std::path::Path| p.to_string_lossy().replace('\'', "''");
            let script = format!(r#"$cmd = '{}'
$dir = '{}'
$hubs = (& $cmd --extcap-interfaces 2>$null) -match 'value=(\\\\\.\\USBPcap\d+)' | ForEach-Object {{ ($_ -replace '.*value=([^}}]+)}}.*', '$1') }}
if (-not $hubs) {{ $hubs = 1..6 | ForEach-Object {{ "\\.\USBPcap$_" }} }}
$procs = foreach ($h in $hubs) {{
  $n = $h -replace '.*USBPcap', ''
  Start-Process $cmd -ArgumentList '-d', $h, '-A', '--inject-descriptors', '-s', '512', '-o', "`"$dir\hub$n.pcap`"" -PassThru -WindowStyle Hidden
}}
New-Item "$dir\started" -ItemType File | Out-Null
$deadline = (Get-Date).AddMinutes(30)
while (-not (Test-Path "$dir\stop") -and (Get-Date) -lt $deadline) {{ Start-Sleep -Milliseconds 300 }}
$procs | ForEach-Object {{ Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }}
"#, q(&tool()), q(&dir));
            let file = dir.join("record.ps1");
            std::fs::write(&file, script).map_err(|e| e.to_string())?;
            let run = format!("Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File \"{}\"'", q(&file));
            let ok = std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", &run]).creation_flags(0x08000000).status().is_ok_and(|s| s.success());
            for _ in 0..100 { if !ok || dir.join("started").exists() { break; } std::thread::sleep(Duration::from_millis(100)); }
            if !dir.join("started").exists() { let _ = std::fs::remove_dir_all(&dir); return Err("Recording didn't start. Windows needs your OK to let USBPcap record.".into()); }
            std::thread::sleep(Duration::from_millis(700)); // every hub writes the device descriptors first
            Ok(Recorder { dir, vid, pid })
        }
        pub fn packets(&self, from: f64, to: f64) -> Vec<Packet> {
            std::thread::sleep(Duration::from_millis(600)); // USBPcap writes in small batches
            std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "pcap"))
                .filter_map(|f| read_pcap(&std::fs::read(f.path()).ok()?, &self.vid, &self.pid).ok()).flatten().filter(|p| p.time >= from && p.time <= to).collect()
        }
        pub fn stop(&self) { let _ = std::fs::write(self.dir.join("stop"), ""); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(list: &[&[u8]]) -> Vec<Packet> { list.iter().enumerate().map(|(i, d)| Packet { time: i as f64, data: d.to_vec() }).collect() }
    #[test]
    fn learns_a_switch_with_apply() {
        let l = &infer(&p(&[&[0x26, 1, 9, 1], &[0x23, 0x24], &[0x26, 1, 9, 0], &[0x23, 0x24], &[0x26, 1, 9, 1], &[0x23, 0x24]]), None)[0];
        assert_eq!((l.kind.as_str(), &l.send), ("bool", &vec!["26 01 09 {value:u8}".to_string(), "23 24".to_string()]));
    }
    #[test]
    fn learns_a_float_slider() {
        let rows: Vec<Vec<u8>> = [0.0f32, 0.25, 0.5, 0.77, 1.0].iter().map(|v| [&[0x20, 7, 5][..], &v.to_be_bytes()].concat()).collect();
        let l = &infer(&p(&rows.iter().map(|r| r.as_slice()).collect::<Vec<_>>()), Some("number"))[0];
        assert_eq!((l.kind.as_str(), l.send[0].as_str(), l.min, l.max), ("number", "20 07 05 {value:f32be}", 0.0, 1.0));
    }
    #[test]
    fn explains_failures() {
        assert!(infer(&[], None)[0].problem.as_ref().unwrap().contains("Nothing was sent"));
        assert!(infer(&p(&[&[1, 2, 3]]), None)[0].problem.as_ref().unwrap().contains("only changed once"));
    }
    #[test]
    fn reads_the_linux_usb_monitor() {
        let head = |kind: u8, transfer: u8, endpoint: u8, device: u8, setup: [u8; 8]| { let mut h = [0u8; 48]; h[8..12].copy_from_slice(&[kind, transfer, endpoint, device]); h[16] = 100; h[24..28].copy_from_slice(&500000i32.to_le_bytes()); h[40..].copy_from_slice(&setup); h };
        let set = [0x21, 9, 0, 2, 4, 0, 3, 0];
        let p = usbmon_report(&head(b'S', 2, 0, 92, set), &[0x26, 1, 9], 92).unwrap();
        assert_eq!((p.time, p.data), (100.5, vec![0x26, 1, 9]));
        assert!(usbmon_report(&head(b'S', 2, 0, 93, set), &[0x26, 1, 9], 92).is_none()); // another device
        assert!(usbmon_report(&head(b'C', 2, 0, 92, set), &[0x26, 1, 9], 92).is_none()); // the answer
        assert!(usbmon_report(&head(b'S', 1, 4, 92, [0; 8]), &[1, 2], 92).is_some() && usbmon_report(&head(b'S', 1, 0x84, 92, [0; 8]), &[1, 2], 92).is_none());
        assert!(usbmon_report(&head(b'S', 0, 4, 92, [0; 8]), &[1, 2], 92).is_none()); // sound
    }
    #[test]
    fn reads_a_recording() {
        let mut f = vec![];
        for v in [0xA1B2C3D4u32, 0x00040002, 0, 0, 65535, 249] { f.extend(v.to_le_bytes()); }
        let mut rec = |info: u8, stage: u8, data: &[u8]| {
            let mut h = vec![28u8, 0]; h.extend([7; 8]); h.extend([0; 6]); h.push(info); h.extend([1, 0, 5, 0, 0, 2]); h.extend((data.len() as u32).to_le_bytes()); h.push(stage); h.extend(data);
            for v in [100u32, 500000, h.len() as u32, h.len() as u32] { f.extend(v.to_le_bytes()); }
            f.extend(h);
        };
        rec(1, 3, &[0x12, 1, 0, 2, 0, 0, 0, 64, 0x1E, 0x04, 0x3A, 0x32, 0, 0, 0, 0, 0, 1]);
        rec(0, 0, &[0x21, 9, 0, 2, 4, 0, 3, 0, 0x26, 1, 9]);
        let r = read_pcap(&f, "041E", "323A").unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].time, &r[0].data), (100.5, &vec![0x26, 1, 9]));
    }
}
