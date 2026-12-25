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
