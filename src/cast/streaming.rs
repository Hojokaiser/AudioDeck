//! Live casting, the way Chrome casts a tab: small encrypted pieces of Opus sound over UDP, played a fixed, short time
//! after they were recorded. The device says what it got; what is missing is sent again while there is time.
//!
//! Protocol: Cast Streaming, as described in Google's open source openscreen library (OFFER/ANSWER, RTP, RTCP).

use super::{Cast, Fail, NS_CONNECTION, QUIET, Status, loud};
use crate::net::Target;
use crate::system::record::Recorder;
use ring::{aead, rand::{SecureRandom, SystemRandom}};
use std::collections::VecDeque;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Google's receiver for live sound without a picture.
const APP: &str = "85CDB22F";
const NS: &str = "urn:x-cast:com.google.cast.webrtc";
const RATE: f64 = 48000.0;
/// 10 ms of sound: one piece.
const STEP: usize = 480;
/// Pieces kept for sending again. The device counts them in one byte, so more can't be told apart.
const KEPT: usize = 250;
/// Recording and packing take about this long on top of the accepted delay (ms).
pub const OWN: u32 = 15;

/// Plays what `source` records on the device until `stop`. `Refused` when the device can't do it at all.
pub fn run(t: &Target, source: &str, stop: &AtomicBool, delay: &AtomicU32, status: &Mutex<Status>) -> Result<(), Fail> {
    let mut encoder = Encoder::new().map_err(Fail::Refused)?;
    let line: Mutex<Option<Arc<Line>>> = Mutex::new(None);
    let last_sound: Mutex<Option<Instant>> = Mutex::new(None);
    let (done, failed) = (AtomicBool::new(false), Mutex::new(None));
    let result = std::thread::scope(|scope| {
        // talking to the device can wait on it; the sound must never wait on that
        scope.spawn(|| {
            if let Err(e) = control(t, stop, &done, delay, status, &line, &last_sound) { *failed.lock().unwrap() = Some(e); }
            if let Some(l) = line.lock().unwrap().take() { l.close(); }
            done.store(true, Relaxed);
        });
        let over = || stop.load(Relaxed) || done.load(Relaxed);
        let result = 'all: loop {
            // nothing plays: look ten times a second, that is enough to notice sound
            let mut rec = match Recorder::open(source, 2, STEP * 4 * 10) { Ok(r) => r, Err(e) => break Err(Fail::Now(e)) };
            let mut block = vec![0u8; STEP * 4 * 10];
            loop {
                if over() { break 'all Ok(()); }
                if !rec.read(&mut block) { break 'all Err(Fail::Now("the sound stopped".into())); }
                if loud(&block) { break; }
            }
            *last_sound.lock().unwrap() = Some(Instant::now());
            drop(rec);
            let mut rec = match Recorder::open(source, 2, STEP * 4) { Ok(r) => r, Err(e) => break Err(Fail::Now(e)) };
            let mut block = vec![0u8; STEP * 4];
            let mut clock = Clock::default();
            let mut quiet = Instant::now();
            while quiet.elapsed() < QUIET + Duration::from_secs(2) {
                if over() { break 'all Ok(()); }
                if !rec.read(&mut block) { break 'all Err(Fail::Now("the sound stopped".into())); }
                let (at, stamp) = clock.next(Instant::now());
                if loud(&block) { quiet = Instant::now(); *last_sound.lock().unwrap() = Some(quiet); }
                let l = line.lock().unwrap().clone();
                if let Some(l) = l && let Some(piece) = encoder.encode(&block) { l.send(piece, at, stamp); }
            }
        };
        done.store(true, Relaxed);
        result
    });
    if let Some(e) = failed.into_inner().unwrap() { return Err(e); }
    result
}

/// Opens the device while there is sound, agrees on the delay, and lets it go after a minute of silence.
fn control(t: &Target, stop: &AtomicBool, done: &AtomicBool, delay: &AtomicU32, status: &Mutex<Status>, line: &Mutex<Option<Arc<Line>>>, last_sound: &Mutex<Option<Instant>>) -> Result<(), Fail> {
    let mut cast: Option<Cast> = None;
    let mut retry = Instant::now();
    // someone else plays on the device: leave it to them until the sound here has paused
    let mut taken = false;
    // a device that slept may miss the first pieces: it gets a second try before it counts as unable
    let mut tried = false;
    let (mut offers, mut told) = (0u32, 0u32);
    let drop_line = |line: &Mutex<Option<Arc<Line>>>| if let Some(l) = line.lock().unwrap().take() { l.close(); };
    while !stop.load(Relaxed) && !done.load(Relaxed) {
        let since = last_sound.lock().unwrap().map(|x| x.elapsed());
        let wanted = since.is_some_and(|x| x < QUIET);
        if taken && since.is_none_or(|x| x > Duration::from_secs(3)) { taken = false; }
        let want = delay.load(Relaxed);
        if told != want { told = want; tell_system(&t.node(), want + OWN); }
        if cast.is_none() && wanted && !taken && retry <= Instant::now() {
            status.lock().unwrap().note = "Waking the speaker…".into();
            match Cast::launch(&t.ip, t.port, APP) {
                Ok(c) => { cast = Some(c); std::thread::sleep(Duration::from_millis(500)); }
                Err(Fail::Refused(e)) => return Err(Fail::Refused(e)),
                Err(Fail::Now(e)) => { status.lock().unwrap().note = format!("Can't reach it: {e}. Trying again."); retry = Instant::now() + Duration::from_secs(15); }
            }
        }
        if let Some(c) = &mut cast {
            let current = line.lock().unwrap().clone();
            if !c.alive() { taken = c.taken; drop_line(line); cast = None; }
            else if !wanted { drop_line(line); if let Some(c) = cast.take() { c.end(); } }
            else if current.as_ref().is_none_or(|l| l.delay != want) {
                offers += 1;
                // the device answers to where the first piece after an offer comes from: none of the old ones may follow it
                if current.is_some() { drop_line(line); std::thread::sleep(Duration::from_millis(want.max(150) as u64)); }
                match offer(c, &t.ip, offers, want) {
                    Ok(l) => { let w = l.clone(); std::thread::spawn(move || w.listen()); *line.lock().unwrap() = Some(l); }
                    Err(e) => { if let Some(c) = cast.take() { c.end(); } return Err(e); }
                }
            } else if let Some(l) = current && let Some(answered) = l.lost() {
                drop_line(line);
                if let Some(c) = cast.take() { c.end(); }
                // it never took a single piece: this way doesn't work here. Otherwise the network had a bad moment.
                if !answered && std::mem::replace(&mut tried, true) { return Err(Fail::Refused("it doesn't answer to live sound".into())); }
            }
        }
        {
            let l = line.lock().unwrap().clone();
            let mut s = status.lock().unwrap();
            s.playing = l.is_some();
            s.live = true;
            if let Some(l) = &l { s.delay = l.delay + OWN; (s.late, s.of) = l.late(); s.note.clear(); }
        }
        // `alive` waits for messages itself
        if cast.is_none() { std::thread::sleep(Duration::from_millis(100)); }
    }
    drop_line(line);
    if let Some(c) = cast { c.end(); }
    Ok(())
}

/// Tells the device what comes and how long after the recording it plays, and opens the way to it.
fn offer(c: &mut Cast, ip: &str, number: u32, delay: u32) -> Result<Arc<Line>, Fail> {
    let (mut key, mut mask) = ([0u8; 16], [0u8; 16]);
    let r = SystemRandom::new();
    if r.fill(&mut key).and(r.fill(&mut mask)).is_err() { return Err(Fail::Now("no random numbers".into())); }
    // The pieces are encrypted with AES-128-CTR. ring has that inside AES-GCM, which counts from 2 in the last four bytes.
    mask[12..].copy_from_slice(&[0, 0, 0, 2]);
    let ssrc = 100_000 + number * 10;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let app = c.app.clone();
    let text = serde_json::json!({ "type": "OFFER", "seqNum": number, "offer": { "castMode": "mirroring", "supportedStreams": [{
        "index": 0, "type": "audio_source", "codecName": "opus", "rtpProfile": "cast", "rtpPayloadType": 127, "ssrc": ssrc, "targetDelay": delay,
        "aesKey": hex(&key), "aesIvMask": hex(&mask), "timeBase": "1/48000", "sampleRate": 48000, "channels": 2, "bitRate": Encoder::BITS }] } });
    if number == 1 || !c.greeted { c.greeted = true; c.send(&app, NS_CONNECTION, r#"{"type":"CONNECT"}"#).map_err(Fail::Now)?; }
    c.send(&app, NS, &text.to_string()).map_err(Fail::Now)?;
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(8) {
        let Some((ns, p)) = c.receive().map_err(Fail::Now)? else { continue };
        if ns != NS { continue; }
        let Ok(a) = serde_json::from_str::<serde_json::Value>(&p) else { continue };
        if a["type"] != "ANSWER" { continue; }
        if a["result"] != "ok" { return Err(Fail::Refused(format!("it refused ({})", a["error"]["description"].as_str().unwrap_or("no reason given")))); }
        let Some(port) = a["answer"]["udpPort"].as_u64() else { return Err(Fail::Refused("its answer wasn't understood".into())) };
        return Line::open(&format!("{ip}:{port}"), key, mask, ssrc, delay).map_err(Fail::Now);
    }
    Err(Fail::Refused("it didn't answer the offer".into()))
}

/// Video players hold the picture back by the delay their output reports.
#[cfg(target_os = "linux")]
pub fn tell_system(node: &str, ms: u32) {
    let _ = crate::system::pipewire_tool("pw-cli").args(["set-param", node, "ProcessLatency", &format!("{{ ns = {} }}", ms as u64 * 1_000_000)])
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}
#[cfg(not(target_os = "linux"))]
pub fn tell_system(_: &str, _: u32) {}

/// When each piece was recorded. Blocks arrive unevenly, and the sound card's clock isn't quite the computer's:
/// the earliest arrivals tell the true time, and the timeline follows them slowly.
#[derive(Default)]
struct Clock { origin: Option<Instant>, base: f64, samples: u64, low: f64, seen: u32, settled: bool }
impl Clock {
    /// For the block that just arrived: when its recording began, and its time stamp in samples.
    fn next(&mut self, now: Instant) -> (Instant, u32) {
        // a little ahead of now, so the first block's time is never before it
        let origin = *self.origin.get_or_insert_with(|| now.checked_sub(Duration::from_secs(1)).unwrap_or(now));
        let off = now.duration_since(origin).as_secs_f64() - (self.samples + STEP as u64) as f64 / RATE;
        self.low = if self.seen == 0 { off } else { self.low.min(off) };
        self.seen += 1;
        if !self.settled { self.base = self.low; }
        if self.seen == 100 {
            let err = self.low - self.base;
            // the sound paused, or came in a rush: jump. Otherwise half a millisecond a second at most.
            if err > 0.04 { self.samples += (err * RATE) as u64; } else if err < -0.04 { self.base += err; } else { self.base += err.clamp(-0.0005, 0.0005); }
            (self.seen, self.settled) = (0, true);
        }
        let at = origin + Duration::from_secs_f64((self.base + self.samples as f64 / RATE).max(0.0));
        let stamp = self.samples as u32;
        self.samples += STEP as u64;
        (at, stamp)
    }
}

struct Piece { id: u32, stamp: u32, at: Instant, data: Vec<u8>, again: Option<Instant> }
struct State {
    pieces: VecDeque<Piece>, next: u32, sequence: u16, first: Option<u32>,
    /// Everything before this piece has arrived.
    arrived: u32, late: VecDeque<bool>,
    sent: u32, bytes: u32, begin: Instant, heard: Option<Instant>,
}
/// The way to one device, for one agreed delay.
pub struct Line { socket: UdpSocket, key: aead::LessSafeKey, mask: [u8; 16], ssrc: u32, pub delay: u32, closed: AtomicBool, clock: (Instant, Duration), state: Mutex<State> }
impl Line {
    fn open(to: &str, key: [u8; 16], mask: [u8; 16], ssrc: u32, delay: u32) -> Result<Arc<Line>, String> {
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        socket.connect(to).map_err(|e| e.to_string())?;
        socket.set_read_timeout(Some(Duration::from_millis(50))).map_err(|e| e.to_string())?;
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &key).map_err(|_| "no key")?);
        let state = State { pieces: VecDeque::new(), next: 0, sequence: 0, first: None, arrived: 0, late: VecDeque::new(), sent: 0, bytes: 0, begin: Instant::now(), heard: None };
        // the clock sent along must not jump when the computer's time is set
        let clock = (Instant::now(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default());
        Ok(Arc::new(Line { socket, key, mask, ssrc, delay, closed: AtomicBool::new(false), clock, state: Mutex::new(state) }))
    }
    fn close(&self) { self.closed.store(true, Relaxed); }
    fn send(&self, mut data: Vec<u8>, at: Instant, stamp: u32) {
        let mut s = self.state.lock().unwrap();
        let id = s.next;
        // each piece has its own nonce: its number over the secret mask
        let mut nonce: [u8; 12] = self.mask[..12].try_into().unwrap();
        for (n, b) in nonce[8..].iter_mut().zip(id.to_be_bytes()) { *n ^= b; }
        if self.key.seal_in_place_separate_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut data).is_err() { return; }
        let first = *s.first.get_or_insert(stamp);
        s.next += 1;
        s.sent = s.sent.wrapping_add(1);
        s.bytes = s.bytes.wrapping_add(data.len() as u32);
        s.pieces.push_back(Piece { id, stamp: stamp.wrapping_sub(first), at, data, again: None });
        if s.pieces.len() > KEPT { s.pieces.pop_front(); }
        if id == 0 { s.begin = Instant::now(); self.report(&s); }
        let last = s.pieces.len() - 1;
        self.packet(&mut s, last);
    }
    fn packet(&self, s: &mut State, i: usize) {
        s.sequence = s.sequence.wrapping_add(1);
        let p = &s.pieces[i];
        let mut b = Vec::with_capacity(19 + p.data.len());
        b.extend([0x80, 0xff]);
        b.extend(s.sequence.to_be_bytes()); b.extend(p.stamp.to_be_bytes()); b.extend(self.ssrc.to_be_bytes());
        // a piece that stands on its own, in a single packet
        b.extend([0xc0, p.id as u8, 0, 0, 0, 0, p.id as u8]);
        b.extend(&p.data);
        let _ = self.socket.send(&b);
    }
    /// Which time stamp belongs to which moment: the device plays by this.
    fn report(&self, s: &State) {
        let Some(p) = s.pieces.back() else { return };
        let now = Instant::now();
        let time = self.clock.1 + now.duration_since(self.clock.0);
        let stamp = p.stamp.wrapping_add((now.saturating_duration_since(p.at).as_secs_f64() * RATE) as u32);
        let mut b = vec![0x80, 200, 0, 6];
        b.extend(self.ssrc.to_be_bytes());
        b.extend((time.as_secs().wrapping_add(2_208_988_800) as u32).to_be_bytes());
        b.extend((((time.subsec_nanos() as u64) << 32) / 1_000_000_000).to_be_bytes()[4..].iter());
        for x in [stamp, s.sent, s.bytes] { b.extend(x.to_be_bytes()); }
        let _ = self.socket.send(&b);
    }
    /// Takes what the device says until the line is closed.
    fn listen(&self) {
        let mut buf = [0u8; 2048];
        let mut reported = Instant::now();
        while !self.closed.load(Relaxed) {
            if let Ok(n) = self.socket.recv(&mut buf) { self.heard(&buf[..n]); }
            let s = self.state.lock().unwrap();
            let every = if s.begin.elapsed() < Duration::from_secs(1) { 100 } else { 500 };
            if reported.elapsed() >= Duration::from_millis(every) { reported = Instant::now(); self.report(&s); }
        }
    }
    fn heard(&self, mut m: &[u8]) {
        let now = Instant::now();
        while m.len() >= 8 {
            let len = 4 + 4 * u16::from_be_bytes([m[2], m[3]]) as usize;
            let part = &m[..len.min(m.len())];
            if part[1] == 206 && part[0] & 31 == 15 && part.len() >= 20 && &part[12..16] == b"CAST" { self.feedback(part, now); }
            m = &m[part.len()..];
        }
    }
    fn feedback(&self, part: &[u8], now: Instant) {
        let mut s = self.state.lock().unwrap();
        s.heard = Some(now);
        // numbers come as one byte, counted on from what had arrived
        let got = s.arrived + part[16].wrapping_sub((s.arrived as u8).wrapping_sub(1)) as u32;
        if got <= s.next {
            let limit = Duration::from_millis(self.delay as u64);
            let new: Vec<bool> = s.pieces.iter().filter(|p| p.id >= s.arrived && p.id < got).map(|p| now.saturating_duration_since(p.at) > limit).collect();
            s.late.extend(new);
            while s.late.len() > 1000 { s.late.pop_front(); }
            s.arrived = got;
        }
        for miss in part[20..].chunks_exact(4).take(part[17] as usize) {
            let id = s.arrived + miss[0].wrapping_sub(s.arrived as u8) as u32;
            let Some(i) = s.pieces.iter().position(|p| p.id == id) else { continue };
            // it asks again until the piece is there; give the last one a moment to arrive
            if s.pieces[i].again.is_some_and(|t| now.duration_since(t) < Duration::from_millis(20)) { continue; }
            s.pieces[i].again = Some(now);
            self.packet(&mut s, i);
        }
    }
    /// Pieces that arrived too late to be heard, of the last ten seconds.
    fn late(&self) -> (u32, u32) { let s = self.state.lock().unwrap(); (s.late.iter().filter(|x| **x).count() as u32, s.late.len() as u32) }
    /// The device went silent: whether it ever answered.
    fn lost(&self) -> Option<bool> {
        let s = self.state.lock().unwrap();
        if s.next == 0 { return None; }
        match s.heard { None => (s.begin.elapsed() > Duration::from_secs(8)).then_some(false), Some(t) => (t.elapsed() > Duration::from_secs(5)).then_some(true) }
    }
}

/// The system's Opus library.
#[cfg(target_os = "linux")]
struct Encoder { lib: libloading::Library, e: *mut std::ffi::c_void }
#[cfg(target_os = "linux")]
impl Encoder {
    const BITS: i32 = 160_000;
    fn new() -> Result<Encoder, String> {
        type New = unsafe extern "C" fn(i32, i32, i32, *mut i32) -> *mut std::ffi::c_void;
        type Set = unsafe extern "C" fn(*mut std::ffi::c_void, i32, ...) -> i32;
        unsafe {
            let lib = libloading::Library::new("libopus.so.0").map_err(|_| "this system has no Opus library (libopus)")?;
            let mut err = 0;
            // 2051: as little delay as Opus can
            let e = lib.get::<New>(b"opus_encoder_create\0").map_err(|e| e.to_string())?(48000, 2, 2051, &mut err);
            if e.is_null() { return Err(format!("Opus didn't start ({err})")); }
            if let Ok(set) = lib.get::<Set>(b"opus_encoder_ctl\0") { set(e, 4002, Self::BITS); }
            Ok(Encoder { lib, e })
        }
    }
    fn encode(&mut self, block: &[u8]) -> Option<Vec<u8>> {
        type Encode = unsafe extern "C" fn(*mut std::ffi::c_void, *const i16, i32, *mut u8, i32) -> i32;
        let pcm: Vec<i16> = block.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        // one packet has to fit into one network packet
        let mut out = vec![0u8; 1200];
        let n = unsafe { self.lib.get::<Encode>(b"opus_encode\0").ok()?(self.e, pcm.as_ptr(), STEP as i32, out.as_mut_ptr(), out.len() as i32) };
        (n > 0).then(|| { out.truncate(n as usize); out })
    }
}
#[cfg(target_os = "linux")]
impl Drop for Encoder { fn drop(&mut self) { type Free = unsafe extern "C" fn(*mut std::ffi::c_void); unsafe { if let Ok(f) = self.lib.get::<Free>(b"opus_encoder_destroy\0") { f(self.e); } } } }
#[cfg(not(target_os = "linux"))]
struct Encoder;
#[cfg(not(target_os = "linux"))]
impl Encoder {
    const BITS: i32 = 160_000;
    fn new() -> Result<Encoder, String> { Err("not on this system yet".into()) }
    fn encode(&mut self, _: &[u8]) -> Option<Vec<u8>> { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn feedback(got: u8, miss: &[u8]) -> Vec<u8> {
        let mut b = vec![0x80 | 15, 206, 0, 4 + miss.len() as u8, 0, 0, 0, 1, 0, 0, 0, 2];
        b.extend(b"CAST"); b.extend([got, miss.len() as u8, 0, 100]);
        for m in miss { b.extend([*m, 0, 0, 0]); }
        b
    }
    #[test]
    fn sends_encrypts_and_sends_again() {
        let there = UdpSocket::bind("127.0.0.1:0").unwrap();
        there.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut mask = [7u8; 16];
        mask[12..].copy_from_slice(&[0, 0, 0, 2]);
        let l = Line::open(&there.local_addr().unwrap().to_string(), [3; 16], mask, 5, 100).unwrap();
        let mut buf = [0u8; 2000];
        let mut take = || { let n = there.recv(&mut buf).unwrap(); buf[..n].to_vec() };
        let put = |i: u32| l.send(vec![i as u8; 40], Instant::now(), 9000 + i * 480);
        put(0);
        assert_eq!(take()[1], 200, "the time comes first");
        let first = take();
        assert_eq!((first[1], &first[4..8], &first[12..19]), (0xff, &[0u8; 4][..], &[0xc0, 0, 0, 0, 0, 0, 0][..]));
        // the same key stream again gives the sound back
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &[3; 16]).unwrap());
        for id in 1..300u32 {
            put(id);
            let p = take();
            assert_eq!(p[13], id as u8);
            if id != 299 { continue; }
            let mut nonce = [7u8; 12];
            for (n, b) in nonce[8..].iter_mut().zip(id.to_be_bytes()) { *n ^= b; }
            let mut d = p[19..].to_vec();
            let _ = key.seal_in_place_separate_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::empty(), &mut d).unwrap();
            assert_eq!(d, vec![id as u8; 40]);
        }
        // nothing has arrived yet: the device says 255, "the one before the first"
        l.heard(&feedback(255, &[]));
        assert_eq!(l.state.lock().unwrap().arrived, 0);
        l.heard(&feedback(199, &[]));
        assert_eq!(l.state.lock().unwrap().arrived, 200);
        assert_eq!(l.lost(), None);
        // on past 255: piece 260 (4 as a byte) is there, 262 is missing
        l.heard(&feedback(4, &[6]));
        assert_eq!(l.state.lock().unwrap().arrived, 261);
        assert_eq!(take()[13], 6);
        // asked again at once: not sent a third time
        l.heard(&feedback(4, &[6]));
        there.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        assert!(there.recv(&mut [0; 2000]).is_err());
        l.heard(&[206; 5]); l.heard(&feedback(9, &[1])[..21]); // broken ones do no harm
    }
    #[test]
    fn clock_follows_uneven_sound() {
        let t0 = Instant::now() + Duration::from_secs(5);
        let mut c = Clock::default();
        let ms = |x: f64| Duration::from_secs_f64(x / 1000.0);
        // two blocks at a time, as the sound server hands them over
        let mut last = (t0, 0);
        for i in 0..400u32 { last = c.next(t0 + ms(((i / 2) * 20 + 20) as f64)); }
        assert_eq!(last.1, 399 * 480);
        let off = last.0.duration_since(t0).as_secs_f64() * 1000.0 - 3990.0;
        assert!((0.0..=10.5).contains(&off), "{off}");
        // half a second of nothing: the time stamps jump with it
        for i in 400..800u32 { last = c.next(t0 + ms(((i / 2) * 20 + 520) as f64)); }
        assert!((last.1 as i64 - 849 * 480).abs() < 960, "{}", last.1);
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn opus_packs_sound() {
        let Ok(mut e) = Encoder::new() else { return };
        let n = e.encode(&vec![9; STEP * 4]).unwrap().len();
        assert!(n > 2 && n < 1200, "{n}");
    }
    /// The whole way, from an output to the Cast device named in CAST, if nothing else plays there. Needs a `pw-loopback`
    /// that makes the output "wifi-stream.chromecast-test" and the source "audiodeck-cast-wifi-stream.chromecast-test".
    #[test]
    #[ignore]
    fn live_to_a_cast_device() {
        let want = std::env::var("CAST").unwrap();
        let mut f = crate::net::Finder::new(|| {});
        f.search(true);
        let begin = Instant::now();
        let mut t = loop {
            if let Some(t) = f.found().iter().find(|x| x.kind == crate::net::Kind::Chromecast && x.name.contains(&want)) { break Target::from_found(t); }
            assert!(begin.elapsed() < Duration::from_secs(10), "not found");
            std::thread::sleep(Duration::from_millis(200));
        };
        f.search(false);
        let mut c = Cast::connect(&t.ip, t.port, APP).unwrap();
        c.send("receiver-0", NS_CONNECTION, r#"{"type":"CONNECT"}"#).unwrap();
        c.send("receiver-0", super::super::NS_RECEIVER, r#"{"type":"GET_STATUS","requestId":1}"#).unwrap();
        let begin = Instant::now();
        let state = loop {
            assert!(begin.elapsed() < Duration::from_secs(5), "no status");
            if let Some((_, p)) = c.receive().unwrap() && p.contains("RECEIVER_STATUS") { break p; }
        };
        assert!(!state.contains("\"transportId\"") || state.contains("\"isIdleScreen\":true"), "it plays something else");
        drop(c);
        t.name = "test".into();
        let (stop, delay, status) = (AtomicBool::new(false), AtomicU32::new(std::env::var("DELAY").map_or(150, |d| d.parse().unwrap())), Mutex::new(Status::default()));
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..26 {
                    std::thread::sleep(Duration::from_secs(1));
                    if let Some(d) = [(9, 80), (14, 200), (19, 100)].iter().find(|x| x.0 == i) { delay.store(d.1, Relaxed); }
                    if i % 2 == 0 { eprintln!("{i:>2} s {:?}", status.lock().unwrap()); }
                }
                stop.store(true, Relaxed);
            });
            let r = run(&t, "audiodeck-cast-wifi-stream.chromecast-test", &stop, &delay, &status);
            eprintln!("ended: {:?}", r.map_err(Fail::text));
            stop.store(true, Relaxed);
        });
    }
}
