//! Material Design Icons. Profiles use the PascalCase name ("SurroundSound"), see pictogrammers.com/library/mdi.
use std::collections::HashMap;
use std::sync::LazyLock;

static NAMES: LazyLock<HashMap<String, char>> = LazyLock::new(|| {
    include_str!("../assets/fonts/mdi.txt").lines().filter_map(|l| {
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
