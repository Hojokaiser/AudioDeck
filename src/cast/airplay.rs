//! AirPlay (RAOP), as older AirPlay speakers and most speakers of other makers take it: RTSP to agree, sound in small packets
//! over UDP, and clock messages so the speaker plays each at its time. On Linux PipeWire does this; here it is AudioDeck itself.

use crate::net::Target;
use ring::{agreement, rand::{SecureRandom, SystemRandom}};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const RATE: u32 = 44100;
/// Samples in one packet.
pub const STEP: usize = 352;

/// Why a speaker can't be used at all, if so. `Fail::Refused` in words for the user.
fn encryption(t: &Target) -> Result<bool, String> {
    let get = |k: &str| t.info.get(k).map(|s| s.to_lowercase()).unwrap_or_default();
    if matches!(get("pw").as_str(), "true" | "1") { return Err("it asks for a password, which AudioDeck can't give yet".into()); }
    let et = get("et");
    let has = |v: &str| et.split(',').any(|x| x.trim() == v);
    if et.is_empty() || has("0") { Ok(false) } else if has("4") { Ok(true) } else { Err("it only takes sound encrypted Apple's way".into()) }
}

struct Shared { over: AtomicBool, sent: Mutex<VecDeque<(u16, Vec<u8>)>>, clock: (Instant, Duration) }
impl Shared {
    /// This computer's time the way the protocol writes it.
    fn time(&self) -> [u8; 8] {
        let t = self.clock.1 + self.clock.0.elapsed();
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&(t.as_secs().wrapping_add(2_208_988_800) as u32).to_be_bytes());
        b[4..].copy_from_slice(&((((t.subsec_nanos() as u64) << 32) / 1_000_000_000) as u32).to_be_bytes());
        b
    }
}

struct Rtsp { stream: BufReader<TcpStream>, url: String, number: u32, session: String, id: String }
type Answer = (u32, Vec<(String, String)>);
impl Rtsp {
    fn ask(&mut self, method: &str, at: Option<&str>, more: &str, kind: &str, body: &[u8]) -> Result<Answer, String> {
        self.number += 1;
        let mut m = format!("{method} {} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: iTunes/11.0.4 (Windows; N)\r\nClient-Instance: {}\r\nDACP-ID: {}\r\n", at.unwrap_or(&self.url), self.number, self.id, self.id);
        if !self.session.is_empty() { m += &format!("Session: {}\r\n", self.session); }
        m += more;
        if !body.is_empty() { m += &format!("Content-Type: {kind}\r\nContent-Length: {}\r\n", body.len()); }
        let mut m = (m + "\r\n").into_bytes();
        m.extend(body);
        let gone = |e: std::io::Error| format!("it stopped answering ({e})");
        self.stream.get_mut().write_all(&m).map_err(gone)?;
        let mut line = || -> Result<String, String> { let mut l = String::new(); if (&mut self.stream).take(4096).read_line(&mut l).map_err(gone)? == 0 { return Err("it closed the connection".into()); } Ok(l.trim_end().to_string()) };
        let code = line()?.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("its answer wasn't understood")?;
        let mut heads = vec![];
        loop { let l = line()?; if l.is_empty() || heads.len() > 64 { break; } if let Some((k, v)) = l.split_once(':') { heads.push((k.trim().to_lowercase(), v.trim().to_string())); } }
        let long = heads.iter().find(|h| h.0 == "content-length").and_then(|h| h.1.parse::<u64>().ok()).unwrap_or(0).min(1 << 16);
        let mut rest = vec![0; long as usize];
        self.stream.read_exact(&mut rest).map_err(gone)?;
        Ok((code, heads))
    }
    fn must(&mut self, method: &str, more: &str, kind: &str, body: &[u8]) -> Result<Answer, String> {
        match self.ask(method, None, more, kind, body)? {
            a if a.0 == 200 => Ok(a),
            (401 | 403 | 470, _) => Err("it only plays for devices that were paired with it, as Apple's newer speakers do".into()),
            (453, _) => Err("something else is playing on it".into()),
            (c, _) => Err(format!("it refused the sound (answer {c} to {method})")),
        }
    }
}

/// A speaker that plays.
pub struct Speaker { rtsp: Rtsp, sound: UdpSocket, control: UdpSocket, shared: Arc<Shared>, threads: Vec<std::thread::JoinHandle<()>>, lossless: bool, latency: u32,
    sequence: u16, stamp: u32, ssrc: u32, first: bool, synced: Option<Instant>, asked: Instant, /// When the sound of `stamp` was recorded, evened out.
    due: Option<Instant> }
impl Speaker {
    /// `latency`: milliseconds from recording to playing.
    pub fn start(t: &Target, latency: u32) -> Result<Speaker, String> {
        let setup = encryption(t)?;
        let ip: IpAddr = t.ip.parse().map_err(|_| "no address".to_string())?;
        let tcp = TcpStream::connect_timeout(&(ip, t.port).into(), Duration::from_secs(5)).map_err(|e| format!("it can't be reached ({e})"))?;
        let own = tcp.local_addr().map_err(|e| e.to_string())?.ip();
        for f in [TcpStream::set_read_timeout, TcpStream::set_write_timeout] { f(&tcp, Some(Duration::from_secs(5))).map_err(|e| e.to_string())?; }
        let mut r = [0u8; 24];
        let random = SystemRandom::new();
        random.fill(&mut r).map_err(|_| "no random numbers".to_string())?;
        let number = |i: usize| u32::from_be_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
        let v = if ip.is_ipv6() { "IP6" } else { "IP4" };
        let session = number(0);
        let host = if own.is_ipv6() { format!("[{own}]") } else { own.to_string() };
        let mut rtsp = Rtsp { stream: BufReader::new(tcp), url: format!("rtsp://{host}/{session}"), number: 0, session: String::new(), id: format!("{:08X}{:08X}", number(4), number(8)) };
        if setup {
            // the speaker shows it is a licensed one; its answer isn't needed
            let key = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &random).and_then(|k| k.compute_public_key()).map_err(|_| "no key".to_string())?;
            let body: Vec<u8> = std::iter::once(1).chain(key.as_ref().iter().copied()).collect();
            rtsp.ask("POST", Some("/auth-setup"), "", "application/octet-stream", &body)?;
        }
        rtsp.ask("OPTIONS", Some("*"), "", "", &[])?;
        let lossless = t.formats()[0].0 == "ALAC";
        let format = if lossless { format!("a=rtpmap:96 AppleLossless\r\na=fmtp:96 {STEP} 0 16 40 10 14 2 255 0 0 {RATE}\r\n") } else { format!("a=rtpmap:96 L16/{RATE}/2\r\n") };
        let sdp = format!("v=0\r\no=iTunes {session} 0 IN {v} {own}\r\ns=iTunes\r\nc=IN {v} {ip}\r\nt=0 0\r\nm=audio 0 RTP/AVP 96\r\n{format}");
        rtsp.must("ANNOUNCE", "", "application/sdp", sdp.as_bytes())?;
        let any = if own.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
        let udp = || -> Result<UdpSocket, String> { let s = UdpSocket::bind(any).map_err(|e| e.to_string())?; s.set_read_timeout(Some(Duration::from_millis(200))).map_err(|e| e.to_string())?; Ok(s) };
        let (sound, control, timing) = (udp()?, udp()?, udp()?);
        let port = |s: &UdpSocket| s.local_addr().map(|a| a.port()).map_err(|e| e.to_string());
        // the speaker asks for the time as soon as it is set up
        let shared = Arc::new(Shared { over: AtomicBool::new(false), sent: Mutex::new(VecDeque::new()), clock: (Instant::now(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()) });
        let transport = format!("Transport: RTP/AVP/UDP;unicast;interleaved=0-1;mode=record;control_port={};timing_port={}\r\n", port(&control)?, port(&timing)?);
        let mut s = Speaker { rtsp, sound, control, shared: shared.clone(), threads: vec![], lossless, latency: RATE / 100 * latency / 10, sequence: r[12] as u16, stamp: number(13), ssrc: number(17), first: true, synced: None, asked: Instant::now(), due: None };
        s.threads.push(std::thread::spawn(move || clock(&timing, ip, &shared)));
        let (_, heads) = s.rtsp.must("SETUP", &transport, "", &[])?;
        let head = |k: &str| heads.iter().find(|h| h.0 == k).map(|h| h.1.as_str()).unwrap_or("");
        s.rtsp.session = head("session").split(';').next().unwrap_or("").to_string();
        let given = |k: &str| head("transport").split(';').find_map(|p| p.trim().strip_prefix(k)?.strip_prefix('=')?.parse::<u16>().ok());
        s.sound.connect((ip, given("server_port").ok_or("it didn't say where the sound goes")?)).map_err(|e| e.to_string())?;
        if let Some(p) = given("control_port") { s.control.connect((ip, p)).map_err(|e| e.to_string())?; }
        let (c, a, sh) = (s.control.try_clone().map_err(|e| e.to_string())?, s.sound.try_clone().map_err(|e| e.to_string())?, s.shared.clone());
        s.threads.push(std::thread::spawn(move || again(&c, &a, &sh)));
        let begin = format!("Range: npt=0-\r\nRTP-Info: seq={};rtptime={}\r\n", s.sequence, s.stamp);
        s.rtsp.must("RECORD", &begin, "", &[])?;
        Ok(s)
    }
    /// `STEP` samples, 16 bit stereo.
    pub fn send(&mut self, block: &[u8]) -> Result<(), String> {
        let now = Instant::now();
        // blocks arrive unevenly: what the speaker is told follows them slowly
        let due = match self.due { Some(d) if now.max(d) - now.min(d) < Duration::from_millis(100) => if now > d { d + (now - d) / 50 } else { d - (d - now) / 50 }, _ => now };
        if self.synced.is_none_or(|s| s.elapsed() >= Duration::from_secs(1)) {
            // samples recorded since the one this packet begins with
            let ahead = (now.saturating_duration_since(due).as_secs_f64() * RATE as f64) as u32;
            let mut b = vec![if self.synced.is_none() { 0x90 } else { 0x80 }, 0xd4, 0, 7];
            b.extend(self.stamp.wrapping_add(ahead).wrapping_sub(self.latency).to_be_bytes());
            b.extend(self.shared.time());
            b.extend(self.stamp.wrapping_add(ahead).to_be_bytes());
            let _ = self.control.send(&b);
            self.synced = Some(now);
        }
        let mut p = vec![0x80, if self.first { 0xe0 } else { 0x60 }];
        p.extend(self.sequence.to_be_bytes()); p.extend(self.stamp.to_be_bytes()); p.extend(self.ssrc.to_be_bytes());
        if self.lossless { p.extend(alac(block)); } else { p.extend(block.chunks_exact(2).flat_map(|s| [s[1], s[0]])); }
        let _ = self.sound.send(&p);
        { let mut l = self.shared.sent.lock().unwrap(); l.push_back((self.sequence, p)); if l.len() > 512 { l.pop_front(); } }
        self.first = false;
        self.sequence = self.sequence.wrapping_add(1);
        self.stamp = self.stamp.wrapping_add(STEP as u32);
        self.due = Some(due + Duration::from_secs_f64(STEP as f64 / RATE as f64));
        // a sign of life; without one some speakers hang up after a minute
        if self.asked.elapsed() > Duration::from_secs(20) { self.asked = now; self.rtsp.ask("OPTIONS", Some("*"), "", "", &[])?; }
        Ok(())
    }
}
impl Drop for Speaker {
    fn drop(&mut self) {
        self.shared.over.store(true, Relaxed);
        let _ = self.rtsp.stream.get_ref().set_read_timeout(Some(Duration::from_secs(1)));
        let _ = self.rtsp.ask("TEARDOWN", None, "", "", &[]);
        for t in self.threads.drain(..) { let _ = t.join(); }
    }
}

/// Answers when the speaker asks for the time.
fn clock(s: &UdpSocket, ip: IpAddr, shared: &Shared) {
    let mut b = [0u8; 128];
    while !shared.over.load(Relaxed) {
        let Ok((n, from)) = s.recv_from(&mut b) else { continue };
        if from.ip() != ip || n < 32 || b[1] & 0x7f != 0x52 { continue; }
        let got = shared.time();
        let mut a = vec![0x80, 0xd3, b[2], b[3], 0, 0, 0, 0];
        a.extend(&b[24..32]); a.extend(got); a.extend(shared.time());
        let _ = s.send_to(&a, from);
    }
}
/// Sends once more what the speaker missed, as long as it doesn't ask for too much: a busy network must not get busier.
fn again(control: &UdpSocket, _: &UdpSocket, shared: &Shared) {
    let mut b = [0u8; 128];
    let (mut spare, mut since) = (40.0f32, Instant::now());
    while !shared.over.load(Relaxed) {
        let Ok(n) = control.recv(&mut b) else { continue };
        if n < 8 || b[1] & 0x7f != 0x55 { continue; }
        spare = (spare + since.elapsed().as_secs_f32() * 40.0).min(40.0);
        since = Instant::now();
        let (from, count) = (u16::from_be_bytes([b[4], b[5]]), u16::from_be_bytes([b[6], b[7]]));
        for i in 0..count.min(64) {
            if spare < 1.0 { break; }
            let want = from.wrapping_add(i);
            let Some(p) = shared.sent.lock().unwrap().iter().find(|p| p.0 == want).map(|p| p.1.clone()) else { continue };
            spare -= 1.0;
            let mut m = vec![0x80, 0xd6, b[2], b[3]];
            m.extend(p);
            let _ = control.send(&m);
        }
    }
}
/// Apple Lossless allows blocks that aren't packed: every speaker takes them, and nothing has to be computed.
fn alac(block: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(block.len() + 8);
    let (mut held, mut n) = (0u64, 0u32);
    let mut put = |v: u32, bits: u32| { held = held << bits | v as u64; n += bits; while n >= 8 { n -= 8; out.push((held >> n) as u8); } held &= (1 << n) - 1; };
    // two channels, nothing special, with its length, not packed
    for (v, bits) in [(1, 3), (0, 4), (0, 8), (0, 4), (1, 1), (0, 2), (1, 1), (block.len() as u32 / 4, 32)] { put(v, bits); }
    for s in block.chunks_exact(2) { put(u16::from_le_bytes([s[0], s[1]]) as u32, 16); }
    // the end, filled up to a whole byte
    put(7, 3);
    put(0, 7);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    #[test]
    fn unpacked_lossless() {
        let a = alac(&[0x34, 0x12, 0x78, 0x56]);
        // 001 0000 00000000 0000 1 00 1, then the number of samples
        assert_eq!(a[..3], [0x20, 0x00, 0x12]);
        let bits: String = a.iter().map(|b| format!("{b:08b}")).collect();
        assert_eq!(&bits[23..55], &format!("{:032b}", 1));
        assert_eq!(&bits[55..90], &format!("{:016b}{:016b}111", 0x1234, 0x5678));
    }
    #[test]
    fn who_can_be_used() {
        let t = |k: &[(&str, &str)]| Target { info: k.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..Default::default() };
        assert_eq!(encryption(&t(&[("et", "0,1")])), Ok(false));
        assert_eq!(encryption(&t(&[("et", "4")])), Ok(true));
        assert!(encryption(&t(&[("et", "1")])).is_err() && encryption(&t(&[("et", "0"), ("pw", "true")])).is_err());
    }
    /// A pretend speaker on this computer: it agrees, asks for the time, misses a packet, and gets all of the sound.
    #[test]
    fn plays_on_a_pretend_speaker() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        let there = std::thread::spawn(move || {
            let udp = || { let s = UdpSocket::bind("127.0.0.1:0").unwrap(); s.set_read_timeout(Some(Duration::from_secs(3))).unwrap(); s };
            let (sound, control, timing) = (udp(), udp(), udp());
            let at = |s: &UdpSocket| s.local_addr().unwrap().port();
            let (c, _) = door.accept().unwrap();
            let mut c = BufReader::new(c);
            let (mut said, mut b) = (vec![], [0u8; 2048]);
            let mut packets = vec![];
            loop {
                let mut head = String::new();
                loop { let mut l = String::new(); if c.read_line(&mut l).unwrap() == 0 { panic!("closed early") } if l == "\r\n" { break; } head += &l; }
                let get = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
                let mut body = vec![0; get("Content-Length:").map_or(0, |n| n.parse().unwrap())];
                c.read_exact(&mut body).unwrap();
                let verb = head.split(' ').next().unwrap().to_string();
                let more = if verb == "SETUP" { format!("Session: 1\r\nTransport: RTP/AVP/UDP;unicast;mode=record;server_port={};control_port={};timing_port={}\r\n", at(&sound), at(&control), at(&timing)) } else { String::new() };
                c.get_mut().write_all(format!("RTSP/1.0 200 OK\r\nCSeq: {}\r\n{more}\r\n", get("CSeq:").unwrap()).as_bytes()).unwrap();
                said.push((verb.clone(), String::from_utf8_lossy(&body).to_string()));
                if verb == "SETUP" {
                    let t = get("Transport:").unwrap();
                    let port = |k: &str| t.split(';').find_map(|p| p.strip_prefix(k)).unwrap().parse::<u16>().unwrap();
                    let mut ask = vec![0x80, 0xd2, 0, 7]; ask.extend([0; 20]); ask.extend([1, 2, 3, 4, 5, 6, 7, 8]);
                    timing.send_to(&ask, ("127.0.0.1", port("timing_port="))).unwrap();
                    let n = timing.recv(&mut b).unwrap();
                    assert_eq!((n, b[1], &b[8..16]), (32, 0xd3, &[1, 2, 3, 4, 5, 6, 7, 8][..]));
                }
                if verb == "RECORD" {
                    let (n, from) = control.recv_from(&mut b).unwrap();
                    assert_eq!((n, b[0], b[1]), (20, 0x90, 0xd4), "the clock comes first");
                    let lag = u32::from_be_bytes([b[16], b[17], b[18], b[19]]).wrapping_sub(u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
                    assert_eq!(lag, 44100 * 3 / 2);
                    for _ in 0..50 { let n = sound.recv(&mut b).unwrap(); packets.push(b[..n].to_vec()); }
                    let missed = &packets[10];
                    control.send_to(&[0x80, 0xd5, 0, 1, missed[2], missed[3], 0, 1], from).unwrap();
                    let n = loop { let n = control.recv(&mut b).unwrap(); if b[1] == 0xd6 { break n; } };
                    assert_eq!(&b[4..n], &missed[..]);
                }
                if verb == "TEARDOWN" { return (said, packets); }
            }
        });
        let t = Target { kind: "airplay".into(), ip: "127.0.0.1".into(), port, info: [("et", "0,4"), ("cn", "0,1"), ("tp", "UDP")].map(|(a, b)| (a.to_string(), b.to_string())).into(), ..Default::default() };
        let mut s = Speaker::start(&t, 1500).unwrap();
        for i in 0..50u8 { s.send(&[i, 1].repeat(STEP * 2)).unwrap(); std::thread::sleep(Duration::from_millis(8)); }
        std::thread::sleep(Duration::from_millis(100));
        drop(s);
        let (said, packets) = there.join().unwrap();
        assert_eq!(said.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["OPTIONS", "ANNOUNCE", "SETUP", "RECORD", "TEARDOWN"]);
        assert!(said[1].1.contains("L16/44100/2"));
        for (i, p) in packets.iter().enumerate() { assert_eq!((p.len(), p[1], &p[12..14]), (12 + STEP * 4, if i == 0 { 0xe0 } else { 0x60 }, &[1, i as u8][..])); }
    }
}
