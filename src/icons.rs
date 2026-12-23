//! Material Design Icons. Profiles use the PascalCase name ("SurroundSound"), see pictogrammers.com/library/mdi.
use std::collections::HashMap;
use std::sync::LazyLock;

/// A font file packed by build.rs.
#[macro_export]
macro_rules! packed { ($n:literal) => { $crate::icons::unpack(include_bytes!(concat!(env!("OUT_DIR"), "/", $n, ".z"))) } }
pub fn unpack(z: &[u8]) -> Vec<u8> {
    let mut v = vec![];
    std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(z), &mut v).expect("packed by build.rs");
    v
}

static NAMES: LazyLock<HashMap<String, char>> = LazyLock::new(|| {
    String::from_utf8_lossy(&packed!("mdi.txt")).lines().filter_map(|l| {
        let (name, code) = l.split_once(' ')?;
        Some((name.replace('-', ""), char::from_u32(u32::from_str_radix(code, 16).ok()?)?))
    }).collect()
});

pub fn glyph(name: &str) -> Option<char> {
    let n = name.to_ascii_lowercase().replace(['-', '_'], "");
    let n = match n.as_str() {
        "eq" => "equalizer", "engine" => "waveform", "mic" => "microphone", "speakers" => "speaker", "settings" => "cogoutline",
        "reset" => "restore", "folder" => "folderopenoutline", "info" => "informationoutline", "game" => "gamepadvariant",
        "volume" => "volumehigh", "palette" => "paletteoutline", x => x,
    };
    NAMES.get(n).copied()
}
