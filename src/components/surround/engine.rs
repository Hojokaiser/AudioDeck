//! How a sound from a place in the room reaches each ear, as PipeWire filters.

use super::*;

/// 0 to 180 degrees in steps of 10.
pub const DIRECTIONS: usize = 19;

/// 16-bit numbers in base64.
pub fn decode(text: &str) -> Option<Vec<i16>> {
    let (mut bytes, mut bits, mut n) = (vec![], 0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => return None };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 { n -= 8; bytes.push((bits >> n) as u8); }
    }
    Some(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

/// The output apps play into for an output's Virtual 7.1.
pub fn node_of(id: &str) -> String { format!("surround.{}", crate::effects::tag_of(id)) }

/// Which measurement a place takes, and whether it is on the left.
fn direction(s: Spot) -> (usize, bool) { ((s.x.abs().atan2(s.y).to_degrees() / 10.0).round() as usize, s.x < 0.0) }

/// An output with eight channels that plays on into the headphones, before their equalizer.
#[cfg(target_os = "linux")]
pub fn module(id: &str, name: &str, setup: &Setup) -> String {
    let d = data();
    let all = decode(&d.responses).unwrap_or_default();
    let ear = |dir: usize, far: bool| all[(dir * 2 + far as usize) * d.samples..][..d.samples].iter().map(|v| format!("{:.5}", *v as f32 / 32768.0)).collect::<Vec<_>>().join(",");
    // nearer speakers are louder and earlier, as in a room
    let places = setup.places();
    let near = places.iter().filter(|p| p.0 != "Subwoofer").map(|p| p.1.distance()).fold(f32::MAX, f32::min);
    let (mut nodes, mut links, mut ins) = (String::new(), String::new(), String::new());
    for (i, (speaker, _)) in SPEAKERS.iter().enumerate() {
        nodes.push_str(&format!("          {{ type = builtin name = in_{i} label = copy }}\n"));
        ins.push_str(&format!("\"in_{i}:In\" "));
        let at = places[*speaker];
        for side in ["L", "R"] {
            // low notes have no direction
            if *speaker == "Subwoofer" { links.push_str(&format!("          {{ output = \"in_{i}:Out\" input = \"mix{side}:In {}\" }}\n", i + 1)); continue; }
            let (dir, left) = direction(at);
            let far = left != (side == "L") && dir % (DIRECTIONS - 1) != 0;
            nodes.push_str(&format!("          {{ type = builtin name = ear{side}_{i} label = convolver config = {{ gain = {:.4} delay = {:.6} filename = \"/ir:{},{}\" }} }}\n",
                d.gain * near / at.distance(), (at.distance() - near) / 343.0, d.rate, ear(dir, far)));
            links.push_str(&format!("          {{ output = \"in_{i}:Out\" input = \"ear{side}_{i}:In\" }}\n          {{ output = \"ear{side}_{i}:Out\" input = \"mix{side}:In {}\" }}\n", i + 1));
        }
    }
    for side in ["L", "R"] { nodes.push_str(&format!("          {{ type = builtin name = mix{side} label = mixer control = {{ \"Gain 4\" = {:.3} }} }}\n", d.subwoofer)); }
    let (node, name) = (node_of(id), name.replace(['"', '\\'], ""));
    let order = SPEAKERS.map(|s| s.1).join(" ");
    format!("  {{ name = libpipewire-module-filter-chain\n    args = {{\n      node.description = \"{name} · Virtual 7.1\"\n      media.name = \"AudioDeck · Virtual 7.1\"\n      filter.graph = {{\n        nodes = [\n{nodes}        ]\n        links = [\n{links}        ]\n        inputs = [ {ins}]\n        outputs = [ \"mixL:Out\" \"mixR:Out\" ]\n      }}\n      capture.props = {{ node.name = \"{node}\" media.class = Audio/Sink audio.channels = 8 audio.position = [ {order} ] }}\n      playback.props = {{ node.name = \"{}\" node.passive = true audio.channels = 2 audio.position = [ FL FR ] target.object = \"{id}\" }}\n    }}\n  }}\n",
        node.replacen("surround.", "surround-out.", 1))
}

/// The rates Windows runs headphones at. Equalizer APO only takes measurements in the output's own rate.
#[cfg(any(windows, test))]
const RATES: [u32; 5] = [44100, 48000, 88200, 96000, 192000];
/// The measurements at another rate, as loud as before.
#[cfg(any(windows, test))]
fn at_rate(from: &[i16], old: u32, new: u32) -> Vec<f32> {
    let step = old as f32 / new as f32;
    // only what both rates can carry
    let cut = (1.0 / step).min(1.0);
    (0..(from.len() as f32 / step).ceil() as usize).map(|i| {
        let at = i as f32 * step;
        step * cut * from.iter().enumerate().map(|(k, v)| {
            let x = at - k as f32;
            if x.abs() >= 16.0 { return 0.0; }
            let (a, w) = (std::f32::consts::PI * x * cut, 0.5 + 0.5 * (std::f32::consts::PI * x / 16.0).cos());
            *v as f32 / 32768.0 * w * if a.abs() < 1e-4 { 1.0 } else { a.sin() / a }
        }).sum::<f32>()
    }).collect()
}
#[cfg(any(windows, test))]
fn file_name(rate: u32, dir: usize, far: bool) -> String { format!("{rate}-{}{}.wav", dir * 10, if far { "-far" } else { "" }) }
/// The measurements as sound files for Equalizer APO: name and content.
#[cfg(any(windows, test))]
pub fn files() -> Vec<(String, Vec<u8>)> {
    let d = data();
    let all = decode(&d.responses).unwrap_or_default();
    let mut out = vec![];
    for rate in RATES { for (i, one) in all.chunks_exact(d.samples).enumerate() {
        let sound: Vec<u8> = at_rate(one, d.rate, rate).iter().flat_map(|v| v.to_le_bytes()).collect();
        // one channel of 32 bit fractions
        let mut b = b"RIFF".to_vec();
        b.extend((36 + sound.len() as u32).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes()); b.extend(3u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
        b.extend(rate.to_le_bytes()); b.extend((rate * 4).to_le_bytes()); b.extend(4u16.to_le_bytes()); b.extend(32u16.to_le_bytes());
        b.extend(b"data"); b.extend((sound.len() as u32).to_le_bytes()); b.extend(sound);
        out.push((file_name(rate, i / 2, i % 2 == 1), b));
    } }
    out
}
/// The folder of these files, inside Equalizer APO's.
#[cfg(any(windows, test))]
pub const FOLDER: &str = "audiodeck-surround";
/// Virtual 7.1 as Equalizer APO commands: every channel is copied for each ear, goes through its measurement, and all
/// come together as left and right. With 5.1 or stereo only the speakers that get sound take part.
#[cfg(any(windows, test))]
pub fn commands(id: &str, name: &str, setup: &Setup) -> String {
    use std::fmt::Write;
    let d = data();
    let places = setup.places();
    let near = places.iter().filter(|p| p.0 != "Subwoofer").map(|p| p.1.distance()).fold(f32::MAX, f32::min);
    let mut s = format!("\r\n# {} - Virtual 7.1\r\nDevice: {}\r\n", name.replace(['\r', '\n'], " "), id.rsplit_once('.').map_or(id, |x| x.1));
    for (n, rate) in RATES.iter().enumerate() {
        let _ = write!(s, "{}: sampleRate == {rate}\r\n", if n == 0 { "If" } else { "ElseIf" });
        // which speaker each of the output's channels is
        let layouts: [(&str, &[usize]); 3] = [("If", &[0, 1, 2, 3, 4, 5, 6, 7]), ("ElseIf", &[0, 1, 2, 3, 6, 7]), ("ElseIf", &[0, 1])];
        for (word, speakers) in layouts {
            let _ = write!(s, "{word}: inputChannelCount == {}\r\n", speakers.len());
            let mut mix = [String::new(), String::new()];
            for (c, i) in speakers.iter().enumerate() {
                let speaker = SPEAKERS[*i].0;
                let at = places[speaker];
                if speaker == "Subwoofer" { for m in &mut mix { let _ = write!(m, "+{:.3}*{}", d.subwoofer, c + 1); } continue; }
                let (dir, left) = direction(at);
                let _ = write!(s, "Copy: ADL{c}={0} ADR{c}={0}\r\nChannel: ADL{c} ADR{c}\r\nDelay: {1:.3} ms\r\n", c + 1, (at.distance() - near) / 343.0 * 1000.0);
                for (m, side) in mix.iter_mut().zip(["L", "R"]) {
                    let far = left != (side == "L") && dir % (DIRECTIONS - 1) != 0;
                    let _ = write!(s, "Channel: AD{side}{c}\r\nConvolution: {FOLDER}\\{}\r\n", file_name(*rate, dir, far));
                    let _ = write!(m, "+{:.4}*AD{side}{c}", d.gain * near / at.distance());
                }
            }
            let _ = write!(s, "Channel: all\r\nCopy: 1={} 2={}\r\n", mix[0].trim_start_matches('+'), mix[1].trim_start_matches('+'));
            if speakers.len() > 2 { let _ = write!(s, "Copy: {}\r\n", (3..=speakers.len()).map(|c| format!("{c}=0.0")).collect::<Vec<_>>().join(" ")); }
        }
        s.push_str("EndIf\r\n");
    }
    s.push_str("EndIf\r\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directions() {
        assert_eq!(decode("AQD//w=="), Some(vec![1, -1]));
        for (x, y, want) in [(0.0, 2.0, (0, false)), (1.0, 1.732, (3, false)), (-2.0, 0.0, (9, true)), (-1.0, -1.732, (15, true)), (0.0, -2.0, (18, false))] { assert_eq!(direction(Spot { x, y }), want); }
        // the ear on the side of the sound hears it louder
        let d = data();
        let all = decode(&d.responses).unwrap();
        let energy = |i: usize| all[i * d.samples..][..d.samples].iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
        for dir in 1..DIRECTIONS - 1 { assert!(energy(dir * 2) > energy(dir * 2 + 1), "{dir}"); }
    }
    /// Equalizer APO's version: all conditions close, every file it names is there, and nothing got louder on the way.
    #[test]
    fn for_equalizer_apo() {
        let t = commands("{0.0.0.00000000}.{abc}", "Test", &Setup::default());
        let lines = |w: &str| t.lines().filter(|l| l.starts_with(w)).count();
        assert_eq!(lines("If:"), lines("EndIf"));
        assert_eq!(lines("Convolution:"), RATES.len() * (14 + 10 + 4));
        assert!(t.contains("Device: {abc}\r\n") && t.contains("Copy: 3=0.0 4=0.0 5=0.0 6=0.0 7=0.0 8=0.0"));
        let files = files();
        for l in t.lines().filter_map(|l| l.strip_prefix("Convolution: audiodeck-surround\\")) { assert!(files.iter().any(|f| f.0 == l), "{l}"); }
        let d = data();
        let all = decode(&d.responses).unwrap();
        for rate in RATES { for dir in [0, 3, 9] {
            // how loud 1 kHz comes through, before and after
            let loud = |v: &[f32], r: u32| { let (mut a, mut b) = (0.0f32, 0.0f32); for (i, x) in v.iter().enumerate() { let w = i as f32 * 1000.0 * std::f32::consts::TAU / r as f32; a += x * w.cos(); b += x * w.sin(); } a.hypot(b) };
            let one = &all[dir * 2 * d.samples..][..d.samples];
            let (old, new) = (loud(&one.iter().map(|v| *v as f32 / 32768.0).collect::<Vec<_>>(), d.rate), loud(&at_rate(one, d.rate, rate), rate));
            assert!((20.0 * (new / old).log10()).abs() < 0.5, "{rate} {dir}: {old} {new}");
        } }
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn filter() {
        let t = module("alsa_output.usb-Test-00.analog-stereo", "Test \"one\"", &Setup::default());
        if let Some(f) = std::env::var_os("SURROUND_OUT") { std::fs::write(f, &t).unwrap(); }
        assert_eq!(t.matches("label = convolver").count(), 14);
        assert!(t.contains("node.name = \"surround.audiodeck-alsa-output-usb-Test-00\"") && t.contains("target.object = \"alsa_output.usb-Test-00.analog-stereo\"") && t.contains("Test one · Virtual 7.1"));
        assert_eq!(t.matches('{').count(), t.matches('}').count());
    }
}
