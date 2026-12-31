//! Live casting, the way Chrome casts a tab: small encrypted pieces of sound (Opus; AAC on Windows) over UDP, played a fixed, short time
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
/// One piece of sound: 10 ms for Opus, 21 ms for AAC, whose pieces are always this long.
const STEP: usize = if cfg!(windows) { 1024 } else { 480 };
/// Pieces in a second.
const SECOND: usize = RATE as usize / STEP;
/// Pieces kept for sending again. The device counts them in one byte, so more can't be told apart.
const KEPT: usize = 250;
/// Recording and packing take about this long on top of the accepted delay (ms). AAC looks ahead further.
pub const OWN: u32 = if cfg!(windows) { 80 } else { 15 };

/// A device that plays, and what it plays.
struct Seat<'a> {
    /// What the user calls it.
    name: &'a str, ip: &'a str, port: u16,
    /// The channel it plays of a group; none: the whole sound, left and right.
    channel: Option<usize>,
    status: &'a Mutex<Status>, line: Mutex<Option<Arc<Line>>>,
    /// Says how late the output is, for video players: one seat does, for the whole output.
    tells: bool,
}
/// What the seats of one output share.
struct Shared<'a> { node: String, stop: &'a AtomicBool, done: AtomicBool, delay: &'a AtomicU32, trims: &'a [AtomicU32], last_sound: Mutex<Option<Instant>>, /// Added to the delay when the network turned out to need more.
    more: AtomicU32 }
impl Shared<'_> {
    fn over(&self) -> bool { self.stop.load(Relaxed) || self.done.load(Relaxed) }
    /// The network is slower than this delay allows: all speakers of the stream get more, up to a point.
    fn slower(&self, than: u32) {
        let more = self.more.load(Relaxed);
        // another speaker of the group asked already
        if than == self.delay.load(Relaxed) + more && more < 400 { self.more.store(more + 100, Relaxed); }
    }
    /// The speaker that plays latest in a group: the output is that much later as a whole.
    fn latest(&self) -> u32 { self.trims.iter().map(|x| x.load(Relaxed)).max().unwrap_or(0) }
}

/// Plays what `source` records on the device until `stop`. `Refused` when the device can't do it at all.
pub fn run(t: &Target, source: &str, stop: &AtomicBool, delay: &AtomicU32, status: &Mutex<Status>) -> Result<(), Fail> {
    let seat = Seat { name: &t.name, ip: &t.ip, port: t.port, channel: None, status, line: Mutex::new(None), tells: true };
    let shared = Shared { node: t.node(), stop, done: AtomicBool::new(false), delay, trims: &[], last_sound: Mutex::new(None), more: AtomicU32::new(0) };
    let failed = Mutex::new(None);
    let result = std::thread::scope(|scope| {
        // talking to the device can wait on it; the sound must never wait on that
        scope.spawn(|| {
            if let Err(e) = control(&seat, &shared) { *failed.lock().unwrap() = Some(e); }
            if let Some(l) = seat.line.lock().unwrap().take() { l.close(); }
            shared.done.store(true, Relaxed);
        });
        let result = listen(source, &[], None, std::slice::from_ref(&seat), &shared);
        shared.done.store(true, Relaxed);
        result
    });
    if let Some(e) = failed.into_inner().unwrap() { return Err(e); }
    result
}

/// Plays a group: every speaker gets the channel of its place. All pieces carry the time they were recorded, on one clock,
/// and every speaker plays them the same time later, so they stay in step.
pub fn run_group(t: &Target, source: &str, stop: &AtomicBool, delay: &AtomicU32, trims: &[AtomicU32], status: &[Mutex<Status>]) -> Result<(), String> {
    let places = t.channels();
    let seats: Vec<Seat> = t.members.iter().zip(status).enumerate().map(|(i, (m, status))| Seat { name: &m.name, ip: &m.ip, port: m.port,
        channel: places.iter().position(|p| p.0 == m.place), status, line: Mutex::new(None), tells: i == 0 }).collect();
    let shared = Shared { node: t.node(), stop, done: AtomicBool::new(false), delay, trims, last_sound: Mutex::new(None), more: AtomicU32::new(0) };
    std::thread::scope(|scope| {
        for seat in &seats {
            let shared = &shared;
            scope.spawn(move || while !shared.over() {
                // one speaker that fails never stops the others; it gets another chance
                let Err(e) = control(seat, shared) else { break };
                if let Some(l) = seat.line.lock().unwrap().take() { l.close(); }
                let (wait, e) = match e { Fail::Refused(e) => (60, e), Fail::Now(e) => (10, e) };
                eprintln!("cast {}: {e}", seat.name);
                *seat.status.lock().unwrap() = Status { note: format!("Doesn't play: {e}. Trying again."), ..Default::default() };
                let begin = Instant::now();
                while begin.elapsed() < Duration::from_secs(wait) && !shared.over() { std::thread::sleep(Duration::from_millis(100)); }
            });
        }
        let result = listen(source, &places, t.fill.then(|| Fill::new(&places)).flatten(), &seats, &shared);
        shared.done.store(true, Relaxed);
        result
    }).map_err(Fail::text)
}

/// Records the output and sends every seat its part, while there is sound.
fn listen(source: &str, map: &[(&str, i32, &str)], mut fill: Option<Fill>, seats: &[Seat], shared: &Shared) -> Result<(), Fail> {
    let wide = if map.is_empty() { 2 } else { map.len() };
    let mut encoders = seats.iter().map(|_| Encoder::new()).collect::<Result<Vec<_>, _>>().map_err(Fail::Refused)?;
    let mut held: Vec<Held> = seats.iter().map(|_| Held::default()).collect();
    let mut down = Down::new(map);
    let numbers: Vec<i32> = map.iter().map(|p| p.1).collect();
    let open = |blocks: usize| Recorder::open_map(source, wide as u8, &numbers, STEP * wide * 2 * blocks).map_err(Fail::Now);
    let stopped = || Fail::Now("the sound stopped".into());
    loop {
        // nothing plays: look ten times a second, that is enough to notice sound
        let mut rec = open(SECOND / 10)?;
        let mut block = vec![0u8; STEP * wide * 2 * (SECOND / 10)];
        loop {
            if shared.over() { return Ok(()); }
            if !rec.read(&mut block) { return Err(stopped()); }
            if loud(&block) { break; }
        }
        *shared.last_sound.lock().unwrap() = Some(Instant::now());
        drop(rec);
        let mut rec = open(1)?;
        let mut block = vec![0u8; STEP * wide * 2];
        let mut clock = Clock::default();
        let mut quiet = Instant::now();
        while quiet.elapsed() < QUIET + Duration::from_secs(2) {
            if shared.over() { return Ok(()); }
            if !rec.read(&mut block) { return Err(stopped()); }
            let (at, stamp) = clock.next(Instant::now());
            if loud(&block) { quiet = Instant::now(); *shared.last_sound.lock().unwrap() = Some(quiet); }
            // the whole sound, before stereo is spread over the other speakers
            let whole = if !map.is_empty() && seats.iter().any(|s| s.channel.is_none()) { down.apply(&block) } else { vec![] };
            if let Some(f) = &mut fill { f.apply(&mut block); }
            for (i, seat) in seats.iter().enumerate() {
                let one;
                let mine = if map.is_empty() { &block } else {
                    one = held[i].put(seat.channel.map_or_else(|| whole.clone(), |c| both_sides(&block, wide, c)), shared.trims.get(i).map_or(0, |x| x.load(Relaxed)));
                    &one
                };
                let l = seat.line.lock().unwrap().clone();
                if let Some(l) = l && let Some(piece) = encoders[i].encode(mine) { l.send(piece, at, stamp); }
            }
        }
    }
}

/// Stereo sound for all speakers: while only left and right have sound, the others get a part of it.
struct Fill { left: usize, right: usize, /// For each other channel: how much of left and right, and whether it is the subwoofer.
    others: Vec<(usize, f32, f32, bool)>, low: [f32; 2], stereo: u32, gain: f32 }
impl Fill {
    fn new(places: &[(&str, i32, &str)]) -> Option<Fill> {
        let at = |n: &str| places.iter().position(|p| p.0 == n);
        let others = places.iter().enumerate().filter(|p| !matches!(p.1.0, "FL" | "FR")).map(|(i, p)| match p.0 {
            "LFE" => (i, 0.5, 0.5, true),
            n if n.ends_with('C') => (i, 0.35, 0.35, false),
            n => (i, sides(n).0, sides(n).1, false),
        }).collect();
        Some(Fill { left: at("FL")?, right: at("FR")?, others, low: [0.0; 2], stereo: 5 * SECOND as u32, gain: 1.0 })
    }
    fn apply(&mut self, block: &mut [u8]) {
        let wide = (self.others.len() + 2) * 2;
        let get = |f: &[u8], c: usize| i16::from_le_bytes([f[c * 2], f[c * 2 + 1]]);
        // sound of its own on any other channel: it is surround, and stays as it was made, also through short pauses
        let surround = block.chunks_exact(wide).any(|f| self.others.iter().any(|o| get(f, o.0).unsigned_abs() > 16));
        self.stereo = if surround { 0 } else { (self.stereo + 1).min(5 * SECOND as u32) };
        let (want, step) = (if self.stereo >= 5 * SECOND as u32 || self.stereo > 0 && self.gain > 0.0 { 1.0 } else { 0.0 }, 1.0 / 2400.0);
        for f in block.chunks_exact_mut(wide) {
            self.gain = (self.gain + if want > self.gain { step } else { -step }).clamp(0.0, 1.0);
            let (l, r) = (get(f, self.left) as f32, get(f, self.right) as f32);
            // the subwoofer only gets what is below 120 Hz
            let k = 0.0156;
            self.low[0] += k * ((l + r) * 0.5 - self.low[0]);
            self.low[1] += k * (self.low[0] - self.low[1]);
            if self.gain == 0.0 { continue; }
            for (c, a, b, sub) in &self.others {
                let v = get(f, *c) as f32 + self.gain * if *sub { self.low[1] } else { l * a + r * b };
                f[c * 2..c * 2 + 2].copy_from_slice(&(v.clamp(-32768.0, 32767.0) as i16).to_le_bytes());
            }
        }
    }
}

/// How much of a channel belongs to the left and to the right.
fn sides(place: &str) -> (f32, f32) {
    match place { "FL" => (1.0, 0.0), "FR" => (0.0, 1.0), "LFE" => (0.0, 0.0), p if p.ends_with('C') => (0.7, 0.7), p if p.ends_with('L') => (0.7, 0.0), _ => (0.0, 0.7) }
}
/// All channels together as stereo, for a speaker that plays the whole sound.
struct Down { sides: Vec<(f32, f32)>, gain: f32 }
impl Down {
    fn new(places: &[(&str, i32, &str)]) -> Down { Down { sides: places.iter().map(|p| sides(p.0)).collect(), gain: 1.0 } }
    fn apply(&mut self, block: &[u8]) -> Vec<u8> {
        let mixed: Vec<f32> = block.chunks_exact(self.sides.len().max(1) * 2).flat_map(|f| {
            let (mut l, mut r) = (0.0, 0.0);
            for (s, k) in f.chunks_exact(2).zip(&self.sides) { let v = i16::from_le_bytes([s[0], s[1]]) as f32; l += v * k.0; r += v * k.1; }
            [l, r]
        }).collect();
        // many loud channels together are too much for one: turn down at once, and up again within a second
        let peak = mixed.iter().fold(1.0f32, |a, v| a.max(v.abs()));
        let (from, to) = (self.gain, (32000.0 / peak).min(self.gain + 0.01).min(1.0));
        self.gain = to;
        let n = (mixed.len() / 8).max(1) as f32;
        mixed.iter().enumerate().flat_map(|(i, v)| ((v * (from + (to - from) * (i as f32 / n).min(1.0))).clamp(-32768.0, 32767.0) as i16).to_le_bytes()).collect()
    }
}
/// One channel of a block, on both sides.
fn both_sides(block: &[u8], wide: usize, channel: usize) -> Vec<u8> {
    let c = channel * 2;
    block.chunks_exact(wide * 2).flat_map(|f| [f[c], f[c + 1], f[c], f[c + 1]]).collect()
}
/// Holds stereo sound back by some milliseconds.
#[derive(Default)]
struct Held(VecDeque<[u8; 4]>);
impl Held {
    fn put(&mut self, block: Vec<u8>, later: u32) -> Vec<u8> {
        if later == 0 { self.0.clear(); return block; }
        let keep = later as usize * RATE as usize / 1000;
        // another time was set: silence comes in, or the oldest sound goes
        while self.0.len() < keep { self.0.push_front([0; 4]); }
        while self.0.len() > keep { self.0.pop_front(); }
        self.0.extend(block.chunks_exact(4).map(|f| [f[0], f[1], f[2], f[3]]));
        self.0.drain(..block.len() / 4).flatten().collect()
    }
}

/// Opens the device while there is sound, agrees on the delay, and lets it go after a minute of silence.
fn control(seat: &Seat, shared: &Shared) -> Result<(), Fail> {
    let (status, line) = (seat.status, &seat.line);
    let mut cast: Option<Cast> = None;
    let mut retry = Instant::now();
    // someone else plays on the device: leave it to them until the sound here has paused
    let mut taken = false;
    // a device that slept may miss the first pieces: it gets a second try before it counts as unable
    let mut tried = false;
    let (mut offers, mut told) = (0u32, 0u32);
    // how often the network failed: each time it gets more rest before the next try
    let mut falls = 0u32;
    let drop_line = |line: &Mutex<Option<Arc<Line>>>| if let Some(l) = line.lock().unwrap().take() { l.close(); };
    while !shared.over() {
        let since = shared.last_sound.lock().unwrap().map(|x| x.elapsed());
        let wanted = since.is_some_and(|x| x < QUIET);
        if taken && since.is_none_or(|x| x > Duration::from_secs(3)) { taken = false; }
        let want = shared.delay.load(Relaxed) + shared.more.load(Relaxed);
        let whole = want + OWN + shared.latest();
        if seat.tells && told != whole { told = whole; tell_system(&shared.node, whole); }
        if cast.is_none() && wanted && !taken && retry <= Instant::now() {
            status.lock().unwrap().note = "Waking the speaker…".into();
            match Cast::launch(seat.ip, seat.port, APP) {
                Ok(c) => { status.lock().unwrap().lost = false; cast = Some(c); std::thread::sleep(Duration::from_millis(500)); }
                Err(Fail::Refused(e)) => return Err(Fail::Refused(e)),
                Err(Fail::Now(e)) => { status.lock().unwrap().note = format!("Can't reach it: {e}. Trying again."); status.lock().unwrap().lost = true; retry = Instant::now() + Duration::from_secs(15); }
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
                match offer(c, seat.ip, offers, want) {
                    Ok(l) => { let w = l.clone(); std::thread::spawn(move || w.listen()); *line.lock().unwrap() = Some(l); }
                    Err(e) => { if let Some(c) = cast.take() { c.end(); } return Err(e); }
                }
            } else if current.as_ref().is_some_and(|l| l.hopeless()) {
                // most of it doesn't arrive: sending on would only take the network away from everyone else
                shared.slower(want);
                drop_line(line);
                if let Some(c) = cast.take() { c.end(); }
                retry = Instant::now() + Duration::from_secs((15 << falls.min(2)).min(60));
                falls += 1;
                status.lock().unwrap().note = "Paused, because the network is too busy: most of the sound came too late. Trying again soon.".into();
            } else if let Some(l) = current && let Some(answered) = l.lost() {
                drop_line(line);
                if let Some(c) = cast.take() { c.end(); }
                // it never took a single piece: this way doesn't work here. Otherwise the network had a bad moment.
                if !answered && std::mem::replace(&mut tried, true) { return Err(Fail::Refused("it doesn't answer to live sound".into())); }
                retry = Instant::now() + Duration::from_secs((5 << falls.min(4)).min(60));
                falls += 1;
                status.lock().unwrap().note = "The network lost the speaker. Trying again soon.".into();
            }
        }
        {
            let l = line.lock().unwrap().clone();
            let mut s = status.lock().unwrap();
            s.playing = l.is_some();
            s.live = true;
            if let Some(l) = &l { s.delay = l.delay + OWN + shared.latest(); (s.late, s.of) = l.late(); s.note.clear(); if s.of as usize >= 3 * SECOND && s.late * 20 > s.of { shared.slower(l.delay); } if s.of as usize >= 10 * SECOND && s.late * 20 < s.of { falls = 0; } }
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
    let mut text = serde_json::json!({ "type": "OFFER", "seqNum": number, "offer": { "castMode": "mirroring", "supportedStreams": [{
        "index": 0, "type": "audio_source", "codecName": Encoder::NAME, "codecParameter": Encoder::PARAMETER, "rtpProfile": "cast", "rtpPayloadType": 127, "ssrc": ssrc, "targetDelay": delay,
        "aesKey": hex(&key), "aesIvMask": hex(&mask), "timeBase": "1/48000", "sampleRate": 48000, "channels": 2, "bitRate": Encoder::bits() }] } });
    // only AAC has kinds to tell apart
    if Encoder::PARAMETER.is_empty() && let Some(s) = text["offer"]["supportedStreams"][0].as_object_mut() { s.remove("codecParameter"); }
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
        if self.seen == SECOND as u32 {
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
    /// How many packets may be sent again now, see `AGAIN`.
    spare: f32,
}
/// A busy network loses pieces, and sending them all again makes it busier until nothing gets through for anyone.
/// So at most this share of the sound is sent again, and this many at once.
const AGAIN: (f32, f32) = (0.3, 15.0);
/// What fits into one network packet. Opus always does; a loud moment in AAC may take two.
const PACKET: usize = 1200;
/// The way to one device, for one agreed delay.
pub struct Line { socket: UdpSocket, key: aead::LessSafeKey, mask: [u8; 16], ssrc: u32, pub delay: u32, closed: AtomicBool, clock: (Instant, Duration), state: Mutex<State> }
impl Line {
    fn open(to: &str, key: [u8; 16], mask: [u8; 16], ssrc: u32, delay: u32) -> Result<Arc<Line>, String> {
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        socket.connect(to).map_err(|e| e.to_string())?;
        socket.set_read_timeout(Some(Duration::from_millis(50))).map_err(|e| e.to_string())?;
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &key).map_err(|_| "no key")?);
        let state = State { pieces: VecDeque::new(), next: 0, sequence: 0, first: None, arrived: 0, late: VecDeque::new(), sent: 0, bytes: 0, begin: Instant::now(), heard: None, spare: AGAIN.1 };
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
        s.sent = s.sent.wrapping_add(data.len().div_ceil(PACKET) as u32);
        s.spare = (s.spare + AGAIN.0).min(AGAIN.1);
        s.bytes = s.bytes.wrapping_add(data.len() as u32);
        s.pieces.push_back(Piece { id, stamp: stamp.wrapping_sub(first), at, data, again: None });
        if s.pieces.len() > KEPT { s.pieces.pop_front(); }
        if id == 0 { s.begin = Instant::now(); self.report(&s); }
        let last = s.pieces.len() - 1;
        self.packet(&mut s, last);
    }
    fn packet(&self, s: &mut State, i: usize) {
        let p = &s.pieces[i];
        let last = p.data.chunks(PACKET).len().saturating_sub(1) as u16;
        for (n, part) in p.data.chunks(PACKET).enumerate() {
            s.sequence = s.sequence.wrapping_add(1);
            let mut b = Vec::with_capacity(19 + part.len());
            // the last packet of a piece is marked
            b.extend([0x80, if n as u16 == last { 0xff } else { 0x7f }]);
            b.extend(s.sequence.to_be_bytes()); b.extend(p.stamp.to_be_bytes()); b.extend(self.ssrc.to_be_bytes());
            // a piece that stands on its own, and which of its packets this is
            b.extend([0xc0, p.id as u8]); b.extend((n as u16).to_be_bytes()); b.extend(last.to_be_bytes()); b.push(p.id as u8);
            b.extend(part);
            let _ = self.socket.send(&b);
        }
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
            while s.late.len() > 10 * SECOND { s.late.pop_front(); }
            s.arrived = got;
        }
        for miss in part[20..].chunks_exact(4).take(part[17] as usize) {
            let id = s.arrived + miss[0].wrapping_sub(s.arrived as u8) as u32;
            let Some(i) = s.pieces.iter().position(|p| p.id == id) else { continue };
            // it asks again until the piece is there; give the last one a moment to arrive
            if s.pieces[i].again.is_some_and(|t| now.duration_since(t) < Duration::from_millis(20)) { continue; }
            // its time has passed: it can't be heard any more, and the device goes on without it
            if now.saturating_duration_since(s.pieces[i].at) > Duration::from_millis(self.delay as u64) { continue; }
            if s.spare < 1.0 { break; }
            s.spare -= 1.0;
            s.pieces[i].again = Some(now);
            self.packet(&mut s, i);
        }
    }
    /// Pieces that arrived too late to be heard, of the last ten seconds.
    fn late(&self) -> (u32, u32) { let s = self.state.lock().unwrap(); (s.late.iter().filter(|x| **x).count() as u32, s.late.len() as u32) }
    /// For three seconds or more, most pieces came too late or not at all.
    fn hopeless(&self) -> bool {
        let s = self.state.lock().unwrap();
        let waiting = s.pieces.iter().filter(|p| p.id >= s.arrived && p.at.elapsed() > Duration::from_millis(self.delay as u64 + 1000)).count();
        s.late.len() >= 3 * SECOND && s.late.iter().rev().take(3 * SECOND).filter(|x| **x).count() > SECOND * 3 / 2 || s.heard.is_some() && waiting >= SECOND
    }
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
    const NAME: &str = "opus";
    const PARAMETER: &str = "";
    fn bits() -> u32 { crate::components::network::data().opus }
    fn new() -> Result<Encoder, String> {
        type New = unsafe extern "C" fn(i32, i32, i32, *mut i32) -> *mut std::ffi::c_void;
        type Set = unsafe extern "C" fn(*mut std::ffi::c_void, i32, ...) -> i32;
        unsafe {
            let lib = libloading::Library::new("libopus.so.0").map_err(|_| "this system has no Opus library (libopus)")?;
            let mut err = 0;
            // 2051: as little delay as Opus can
            let e = lib.get::<New>(b"opus_encoder_create\0").map_err(|e| e.to_string())?(48000, 2, 2051, &mut err);
            if e.is_null() { return Err(format!("Opus didn't start ({err})")); }
            if let Ok(set) = lib.get::<Set>(b"opus_encoder_ctl\0") { set(e, 4002, Self::bits() as i32); }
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
#[cfg(windows)]
use super::aac::Encoder;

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
    /// Five seconds to a pretend device on a network that is too busy: `lose` of ten pieces go missing, and it asks for all of them
    /// again every 20 ms. How many packets were sent for the 500 pieces.
    fn sent_on_a_busy_network(lose: u32) -> u32 {
        let there = UdpSocket::bind("127.0.0.1:0").unwrap();
        let l = Line::open(&there.local_addr().unwrap().to_string(), [3; 16], [7; 16], 5, 100).unwrap();
        let t0 = Instant::now();
        for i in 0..500u32 {
            let now = t0 + Duration::from_millis(i as u64 * 10);
            l.send(vec![1; 200], now, i * 480);
            if i % 2 == 0 { continue; }
            // it can name at most 100 at once, and only counts on past those whose time is over
            let from = if lose == 10 { 0 } else { i.saturating_sub(40) };
            let miss: Vec<u8> = (from..=i).filter(|x| x * 7 % 10 < lose).take(100).map(|x| x as u8).collect();
            l.feedback(&feedback((from as u8).wrapping_sub(1), &miss), now);
        }
        let s = l.state.lock().unwrap();
        s.sequence as u32
    }
    #[test]
    fn a_big_piece_takes_two_packets() {
        let there = UdpSocket::bind("127.0.0.1:0").unwrap();
        there.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let l = Line::open(&there.local_addr().unwrap().to_string(), [3; 16], [7; 16], 5, 100).unwrap();
        l.send(vec![1; 1500], Instant::now(), 0);
        let mut b = [0u8; 2000];
        there.recv(&mut b).unwrap(); // the clock
        let mut take = || { let n = there.recv(&mut b).unwrap(); (n, b[1], b[14..18].to_vec()) };
        assert_eq!([take(), take()], [(19 + 1200, 0x7f, vec![0, 0, 0, 1]), (19 + 300, 0xff, vec![0, 1, 0, 1])]);
    }
    #[test]
    fn a_busy_network_is_not_made_busier() {
        let sent = [0, 1, 5, 10].map(sent_on_a_busy_network);
        println!("packets for 500 pieces, with 0, 10, 50 and 100% missing: {sent:?}");
        assert_eq!(sent[0], 500);
        assert!(sent[1] >= 545, "a few missing ones are all sent again: {sent:?}");
        assert!(sent.iter().all(|n| *n <= 670), "{sent:?}");
    }
    #[test]
    fn stops_when_most_is_lost() {
        let there = UdpSocket::bind("127.0.0.1:0").unwrap();
        let ago = |ms: u64| Instant::now().checked_sub(Duration::from_millis(ms)).unwrap();
        for (behind, stop) in [(20, false), (400, true)] {
            let l = Line::open(&there.local_addr().unwrap().to_string(), [3; 16], [7; 16], 5, 100).unwrap();
            for i in 0..200u32 { l.send(vec![1; 200], ago(behind), i * 480); if i % 10 == 9 { l.feedback(&feedback(i as u8, &[]), Instant::now()); } }
            assert!(!l.hopeless(), "two seconds are too short to tell");
            for i in 200..400u32 { l.send(vec![1; 200], ago(behind), i * 480); if i % 10 == 9 { l.feedback(&feedback(i as u8, &[]), Instant::now()); } }
            assert_eq!(l.hopeless(), stop, "{behind} ms behind");
        }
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
    #[test]
    fn takes_one_channel_and_holds_it_back() {
        // two frames of three channels
        let block: Vec<u8> = [1i16, 2, 3, 4, 5, 6].iter().flat_map(|x| x.to_le_bytes()).collect();
        let read = |v: Vec<u8>| v.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
        let mut h = Held::default();
        assert_eq!(read(h.put(both_sides(&block, 3, 1), 0)), [2, 2, 5, 5]);
        // a millisecond is 48 frames: first silence, then the sound
        let out: Vec<i16> = (0..25).flat_map(|_| read(h.put(both_sides(&block, 3, 2), 1))).collect();
        assert_eq!((&out[..96], &out[96..]), (&[0; 96][..], &[3, 3, 6, 6][..]));
        assert_eq!(read(h.put(both_sides(&block, 3, 0), 0)), [1, 1, 4, 4]);
        // the whole sound of left, right and centre
        let loud: Vec<u8> = [100i16, 200, 1000].iter().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(read(Down::new(&crate::net::PLACES[..3]).apply(&loud)), [800, 900]);
        // too loud together: turned down, not cut off
        let full: Vec<u8> = (0..STEP).flat_map(|_| [30000i16; 3]).flat_map(|x| x.to_le_bytes()).collect();
        let mut d = Down::new(&crate::net::PLACES[..3]);
        d.apply(&full);
        assert!(read(d.apply(&full)).iter().all(|x| (31900..32010).contains(x)));
    }
    #[test]
    fn stereo_fills_the_other_speakers() {
        let places: Vec<_> = crate::net::PLACES.into_iter().take(6).collect(); // FL FR FC LFE RL RR
        let mut f = Fill::new(&places).unwrap();
        let mut run = |frame: [i16; 6]| { let mut b: Vec<u8> = (0..STEP).flat_map(|_| frame).flat_map(|x| x.to_le_bytes()).collect(); f.apply(&mut b);
            b[b.len() - 12..].chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect::<Vec<_>>() };
        // surround stays as it is
        for _ in 0..10 { run([1000, 0, 0, 0, 300, 0]); }
        assert_eq!(run([1000, 0, 0, 0, 300, 0]), [1000, 0, 0, 0, 300, 0]);
        // only left and right for five seconds: the others join in
        for _ in 0..510 { run([1000, 0, 0, 0, 0, 0]); }
        assert_eq!(run([1000, 0, 0, 0, 0, 0]), [1000, 0, 350, 499, 700, 0]);
        // and stop when surround comes back
        for _ in 0..10 { run([1000, 0, 0, 0, 300, 0]); }
        assert_eq!(run([1000, 0, 0, 0, 300, 0]), [1000, 0, 0, 0, 300, 0]);
        assert!(Fill::new(&places[2..]).is_none());
    }
    /// A group on pretend speakers at 127.0.0.1, ports PORTS, places PLACES. Writes its PipeWire modules to OUT first.
    #[test]
    #[ignore]
    fn group_on_pretend_speakers() {
        let var = |k: &str| std::env::var(k).unwrap();
        let members = var("PORTS").split(',').zip(var("PLACES").split(',')).zip(var("LATER").split(',')).map(|((port, place), later)| crate::net::Member {
            name: format!("Pretend {place}"), ip: "127.0.0.1".into(), port: port.parse().unwrap(), place: place.into(), later: later.parse().unwrap(), ..Default::default() }).collect();
        let t = Target { kind: "theater".into(), name: "Pretend theater".into(), port: 99, fill: std::env::var("FILL").is_ok(), used: crate::net::Use::Output, members, ..Default::default() };
        std::fs::write(var("OUT"), crate::net::pipewire_modules(std::slice::from_ref(&t), false)).unwrap();
        std::thread::sleep(Duration::from_secs(3));
        eprintln!("asked who is in it: {:?}", super::super::zone("127.0.0.1", t.members[0].port));
        let mut casts = super::super::Casts::default();
        casts.follow(std::slice::from_ref(&t));
        for i in 0..var("SECONDS").parse().unwrap() {
            std::thread::sleep(Duration::from_secs(1));
            if i % 5 == 4 { for (n, m) in t.members.iter().enumerate() { eprintln!("{i} {} {:?}", m.name, casts.member_status(&t.key(), n).unwrap()); } }
        }
        eprintln!("errors {:?}", casts.errors());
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
