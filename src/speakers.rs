//! Speaker layouts every card can offer, read from the modes the sound server lists for it.
//! A layout is a set of extra speakers around the front pair: subwoofer 1, centre 2, rear 4, side 8.

pub const SUB: u32 = 1;
pub const CENTRE: u32 = 2;
pub const REAR: u32 = 4;
pub const SIDE: u32 = 8;

/// One card mode, taken apart: where the sound leaves, with which speakers, and what is recorded meanwhile.
#[derive(Debug, Clone, PartialEq)]
pub struct Mode { pub id: String, pub socket: Socket, pub set: u32, pub input: String, pub compressed: bool, pub available: bool }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Socket { Analog, Digital, Hdmi(usize) }

/// "output:analog-surround-51+input:analog-stereo" → analog, 5.1. None for modes without a known layout.
pub fn parse(id: &str, available: bool) -> Option<Mode> {
    let (out, input) = id.split_once('+').unwrap_or((id, ""));
    let o = out.strip_prefix("output:")?;
    let (socket, rest) = if let Some(r) = o.strip_prefix("analog-") { (Socket::Analog, r) } else if let Some(r) = o.strip_prefix("iec958-") { (Socket::Digital, r) } else {
        let r = o.strip_prefix("hdmi-")?;
        let (r, n) = match r.split_once("-extra") { Some((r, n)) => (r, n.parse().ok()?), None => (r, 0) };
        (Socket::Hdmi(n), r)
    };
    let compressed = rest.starts_with("ac3-") || rest.starts_with("dts-");
    let set = match rest.trim_start_matches("ac3-").trim_start_matches("dts-") {
        "stereo" => 0, "surround-21" => SUB, "surround-40" => REAR, "surround-41" => REAR | SUB, "surround-50" => REAR | CENTRE,
        "surround" | "surround-51" => REAR | CENTRE | SUB, "surround71" | "surround-71" => SIDE | REAR | CENTRE | SUB, _ => return None,
    };
    Some(Mode { id: id.into(), socket, set, input: input.into(), compressed, available })
}

/// The mode to switch to for a socket and layout: keeps recording as it is and prefers uncompressed sound.
pub fn find<'a>(modes: &'a [Mode], now: Option<&Mode>, socket: Socket, set: u32) -> Option<&'a Mode> {
    let input = now.map_or("", |m| &m.input);
    modes.iter().filter(|m| m.socket == socket && m.set == set).min_by_key(|m| (m.compressed, if m.input == input { 0 } else if m.input.contains("analog") { 1 } else { 2 }))
}

/// The layout to use where the wanted one isn't offered: no speaker is left silent, and nothing is sent to one that isn't there if that can be helped.
pub fn nearest(offered: &[u32], want: u32) -> Option<u32> {
    offered.iter().copied().min_by_key(|s| ((want & !s).count_ones(), (s & !want).count_ones(), s & !want & !SUB))
}

/// "output:analog-stereo" of a mode; empty when it only records, or isn't made of an output and an input.
pub fn output(id: &str) -> &str { let o = id.split('+').next().unwrap_or(""); if o.starts_with("output:") { o } else { "" } }
/// "input:analog-stereo" of a mode; empty when it doesn't record.
pub fn recorded(id: &str) -> &str { id.split('+').find(|x| x.starts_with("input:")).unwrap_or("") }
pub fn input_name(input: &str) -> String {
    match input.trim_start_matches("input:") {
        "" => "Nothing (recording off)".into(),
        x if x.starts_with("iec958") => "Optical / digital in".into(),
        x if x.starts_with("analog") => "Microphone / line in".into(),
        x if x.starts_with("mono") => "Microphone".into(),
        x => x.replace('-', " "),
    }
}

/// The layout closest to `now` in which the clicked speaker (`bit`) is switched over.
pub fn toggled(offered: &[u32], now: u32, bit: u32) -> Option<u32> {
    let want = (now ^ bit) & bit;
    offered.iter().copied().filter(|s| s & bit == want).min_by_key(|s| ((s ^ now).count_ones(), s.count_ones()))
}

/// Speakers a running device plays on, from its channel names.
pub fn of_channels(channels: &[(String, f32)]) -> u32 {
    let has = |n: &str| channels.iter().any(|c| c.0 == n);
    let side = has("Side left");
    has("Subwoofer") as u32 * SUB + has("Centre") as u32 * CENTRE + (has("Rear left") as u32) * REAR + side as u32 * SIDE
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(id: &str) -> Mode { parse(id, true).unwrap() }
    #[test]
    fn modes() {
        assert_eq!((m("output:analog-surround-51+input:analog-stereo").set, m("output:analog-surround-71").set), (7, 15));
        let h = m("output:hdmi-surround71-extra3");
        assert_eq!((h.socket, h.set), (Socket::Hdmi(3), 15));
        assert_eq!(m("output:hdmi-stereo").socket, Socket::Hdmi(0));
        assert!(m("output:iec958-ac3-surround-51").compressed);
        assert!(parse("off", true).is_none() && parse("pro-audio", true).is_none() && parse("input:analog-stereo", true).is_none());
    }
    #[test]
    fn nearest_layout() {
        let x7 = [0, 1, 5, 7, 6];
        assert_eq!(nearest(&x7, 7), Some(7));
        assert_eq!(nearest(&x7, REAR), Some(REAR | SUB)); // the rear pair keeps playing
        assert_eq!(nearest(&x7, CENTRE), Some(REAR | CENTRE));
        assert_eq!(nearest(&[0], 7), Some(0));
        assert_eq!(nearest(&[], 7), None);
    }
    #[test]
    fn halves() {
        assert_eq!((output("output:analog-stereo+input:iec958-stereo"), recorded("output:analog-stereo+input:iec958-stereo")), ("output:analog-stereo", "input:iec958-stereo"));
        assert_eq!((output("input:mono-fallback"), recorded("output:analog-stereo")), ("", ""));
        assert_eq!((output("a2dp-sink"), output("off")), ("", ""));
        assert_eq!(input_name("input:iec958-stereo"), "Optical / digital in");
    }
    #[test]
    fn keeps_recording() {
        let all = [m("output:analog-surround-51"), m("output:analog-surround-51+input:iec958-stereo"), m("output:analog-surround-51+input:analog-stereo")];
        let now = m("output:analog-stereo+input:iec958-stereo");
        assert_eq!(find(&all, Some(&now), Socket::Analog, 7).unwrap().input, "input:iec958-stereo");
        assert!(find(&all, None, Socket::Digital, 7).is_none());
    }
    #[test]
    fn clicking_speakers() {
        let realtek = [0, 1, 4, 5, 6, 7, 15];
        assert_eq!(toggled(&realtek, 0, CENTRE), Some(6));
        assert_eq!(toggled(&realtek, 7, SIDE), Some(15));
        assert_eq!(toggled(&realtek, 15, REAR), Some(1));
        assert_eq!(toggled(&[0], 0, SUB), None);
    }
}
