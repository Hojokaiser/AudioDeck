//! What takes the noise out: the filters as PipeWire gets them. The program that cancels noise is built from
//! packaging/flatpak/noise.

use super::data;

/// The noise cancellation the Flatpak and the AppImage bring, see packaging/flatpak/noise. It is made for voices: music loses detail in it.
fn library() -> Option<&'static str> {
    const FLATPAK: &str = "/app/lib/audiodeck/noise.so";
    if cfg!(test) { return Some(FLATPAK); }
    if !cfg!(target_os = "linux") { return None; }
    static LIB: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        if std::path::Path::new(FLATPAK).exists() { return Some(FLATPAK.into()); }
        // An AppImage is gone when its window closes, but the effects stay: they get a copy that stays too.
        let new = std::fs::read(std::env::current_exe().ok()?.canonicalize().ok()?.parent()?.join("../lib/audiodeck/noise.so")).ok()?;
        let copy = crate::profile::data_dir().join("noise.so");
        if std::fs::read(&copy).ok().as_ref() != Some(&new) {
            std::fs::create_dir_all(copy.parent()?).ok()?;
            // a running filter keeps the old file
            std::fs::write(copy.with_extension("new"), new).and_then(|_| std::fs::rename(copy.with_extension("new"), &copy)).ok()?;
        }
        copy.to_str().filter(|p| !p.contains(['"', '\\'])).map(str::to_string)
    }).as_deref()
}
pub fn available() -> bool { library().is_some() }

/// `strength`: 0 to 1.
pub fn cancel_node(n: usize, strength: f32) -> String {
    format!("{{ type = ladspa name = noise_{n} plugin = \"{}\" label = noise control = {{ \"Strength\" = {strength:.3} }} }}", library().unwrap_or_default())
}
/// Opens above one level and closes below the other.
pub fn gate_node(n: usize, open: f32, close: f32) -> String {
    let d = data();
    format!("{{ type = builtin name = gate_{n} label = noisegate control = {{ \"Open Threshold\" = {open:.6} \"Close Threshold\" = {close:.6} \"Attack (s)\" = {} \"Hold (s)\" = {} \"Release (s)\" = {} }} }}", d.gate_attack, d.gate_hold, d.gate_release)
}
