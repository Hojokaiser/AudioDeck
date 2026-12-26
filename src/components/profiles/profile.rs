//! Device profiles: what a sound card is, how to find it and how to talk to it.
//! devices/<Vendor>/<Model>/{device.json, app.json, panels/, presets/, images/}. See docs/AUTHORING.md.

use crate::detect::Detected;
use crate::template;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value as Json;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

fn is_default<T: Default + PartialEq>(v: &T) -> bool { *v == T::default() }


#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub vendor: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub description: Option<String>,
    pub version: String,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub authors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub base: Option<String>,
    /// What the device is, see TYPES. Empty: AudioDeck guesses from its name.
    #[serde(rename = "type", skip_serializing_if = "String::is_empty")] pub kind: String,
    /// What can be worn with it, see WEAR; the first is the usual one. Empty: what suits the type.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub wear: Vec<String>,
    /// The sockets on the device. None: what the computer finds. Empty: it has none.
    #[serde(skip_serializing_if = "Option::is_none")] pub sockets: Option<Vec<SocketDef>>,
    /// Mixer controls the device has but Linux's driver doesn't offer yet: shown greyed out until it does.
    #[serde(rename = "match")] pub matches: Vec<MatchRule>,
    pub transports: BTreeMap<String, Transport>,
    pub commands: IndexMap<String, Command>,
    pub values: IndexMap<String, ValueDef>,
    #[serde(skip_serializing_if = "Option::is_none")] pub setup: Option<Setup>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub variants: Vec<Variant>,

    #[serde(skip)] pub id: String,
    #[serde(skip)] pub folder: PathBuf,
    #[serde(skip)] pub source: String,
    /// This folder, then its base folders (panels and images fall back to them).
    #[serde(skip)] pub folders: Vec<PathBuf>,
}

fn no(b: &bool) -> bool { !b }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SocketDef {
    pub name: String,
    /// front, back, side or empty.
    #[serde(skip_serializing_if = "String::is_empty")] pub place: String,
    #[serde(skip_serializing_if = "String::is_empty")] pub color: String,
    /// Sound comes out of it.
    #[serde(skip_serializing_if = "no")] pub out: bool,
    #[serde(skip_serializing_if = "no")] pub digital: bool,
    /// What it looks like (`jacks::KINDS`): rca, post, xlr, 6.35… Empty: a 3.5 mm jack, or optical when digital.
    #[serde(skip_serializing_if = "String::is_empty")] pub kind: String,
    /// What it carries alone: left, right or mono. Empty: stereo or several channels.
    #[serde(skip_serializing_if = "String::is_empty")] pub channel: String,
    /// The on/off value of the device that says whether something is plugged in.
    #[serde(skip_serializing_if = "String::is_empty")] pub sense: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchRule {
    pub bus: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub vid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub pid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub interface: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub vendor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub codec: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transport {
    #[serde(rename = "type")] pub kind: String,
    pub report_size: usize,
    pub report_id: u8,
    pub timeout_ms: u64,
    pub settle_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")] pub note: Option<String>,
}
impl Default for Transport {
    fn default() -> Self { Transport { kind: "none".into(), report_size: 64, report_id: 0, timeout_ms: 150, settle_ms: 30, note: None } }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Command {
    pub send: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub reply: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ValueDef {
    #[serde(rename = "type")] pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub set: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub get: Option<String>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")] pub args: IndexMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub control: Option<String>,
    #[serde(skip_serializing_if = "is_default")] pub index: u32,
    #[serde(skip_serializing_if = "Option::is_none")] pub options: Option<IndexMap<String, f64>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub read_options: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub default: Option<Json>,
    #[serde(skip_serializing_if = "Option::is_none")] pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub max: Option<f64>,
    #[serde(skip_serializing_if = "is_default")] pub remember: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Variant {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub image: Option<String>,
    pub colors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Setup {
    #[serde(skip_serializing_if = "Option::is_none")] pub linux: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub udev_rule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub windows: Option<String>,
}

impl Profile {
    pub fn title(&self) -> String {
        if self.model.trim().is_empty() { self.id.clone() } else { format!("{} {}", self.vendor, self.model).trim().to_string() }
    }
    pub fn is_template(&self) -> bool { self.id.rsplit('/').next().is_some_and(|s| s.starts_with('_')) }
    pub fn transport(&self) -> Option<&Transport> {
        self.transports.get(if cfg!(windows) { "windows" } else { "linux" }).or_else(|| self.transports.get("any"))
    }
    pub fn uses(&self, kind: &str) -> bool { self.transport().is_some_and(|t| t.kind == kind) }
    /// A file of this profile or its bases (the child wins).
    pub fn resolve(&self, rel: &str) -> Option<PathBuf> { self.folders.iter().map(|f| f.join(rel)).find(|p| p.exists()) }
    pub fn has_panels(&self) -> bool { self.folders.iter().any(|f| !json_files(&f.join("panels")).is_empty()) }
}

pub fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    v.sort();
    v
}

// ------------------------------------------------------------------ JSON with comments

/// Blanks out `//` and `/* */` comments and trailing commas, so the standard parser accepts hand-written files.
pub fn strip_json(src: &str) -> String {
    let b: Vec<char> = src.trim_start_matches('\u{feff}').chars().collect();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            '"' => {
                out.push('"');
                i += 1;
                while i < b.len() && b[i] != '"' {
                    if b[i] == '\\' && i + 1 < b.len() { out.push(b[i]); i += 1; }
                    out.push(b[i]);
                    i += 1;
                }
                if i < b.len() { out.push('"'); i += 1; }
            }
            '/' if b.get(i + 1) == Some(&'/') => while i < b.len() && b[i] != '\n' { i += 1 },
            '/' if b.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) { if b[i] == '\n' { out.push('\n') } i += 1; }
                i += 2;
            }
            c @ ('}' | ']') => {
                let t = out.trim_end().len();
                if out[..t].ends_with(',') { out.replace_range(t - 1..t, " "); }
                out.push(c);
                i += 1;
            }
            c => { out.push(c); i += 1; }
        }
    }
    out
}

pub fn load_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&strip_json(&text)).map_err(|e| e.to_string())
}

pub fn save_json(path: &Path, v: &impl Serialize) -> Result<(), String> {
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    // write beside, then swap in: a crash can't leave a half-written file
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Profiles written by AudioDeck 0.1 used "Vendor" instead of "vendor". Fix the keys we own; value names stay as they are.
fn upgrade_keys(root: &mut Json) {
    fn lower(v: &mut Json) {
        if let Json::Object(o) = v {
            *o = std::mem::take(o).into_iter().map(|(k, v)| {
                let mut c = k.chars();
                (c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default(), v)
            }).filter(|(_, v)| !v.is_null()).collect();
        }
    }
    if root.get("Vendor").is_none() { return; }
    lower(root);
    for key in ["transports", "commands", "values"] {
        if let Some(Json::Object(o)) = root.get_mut(key) { o.values_mut().for_each(lower); }
    }
    for key in ["match", "variants"] {
        if let Some(Json::Array(a)) = root.get_mut(key) { a.iter_mut().for_each(lower); }
    }
    if let Some(s) = root.get_mut("setup") { lower(s); }
}

pub fn load_profile(path: &Path) -> Result<Profile, String> { parse_profile(&std::fs::read_to_string(path).map_err(|e| e.to_string())?) }
pub fn parse_profile(text: &str) -> Result<Profile, String> {
    let mut v: Json = serde_json::from_str(&strip_json(text)).map_err(|e| e.to_string())?;
    upgrade_keys(&mut v);
    let mut p: Profile = serde_json::from_value(v).map_err(|e| e.to_string())?;
    if p.version.is_empty() { p.version = "1.0.0".into(); }
    Ok(p)
}

// ------------------------------------------------------------------ library

/// The folder Windows gives an app from the Microsoft Store; None for the plain program.
/// Anything a Store app writes elsewhere in AppData lands in a private copy that Explorer and other programs don't see.
#[cfg(windows)]
pub fn store_dir() -> Option<PathBuf> {
    use windows::{core::PWSTR, Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName};
    let (mut name, mut n) = ([0u16; 128], 128u32);
    let r = unsafe { GetCurrentPackageFamilyName(&mut n, Some(PWSTR(name.as_mut_ptr()))) };
    if r.0 != 0 || n < 2 { return None; }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages").join(String::from_utf16_lossy(&name[..n as usize - 1])))
}
/// The Data folder when AudioDeck runs as a PortableApps.com app: AudioDeckPortable\App\AudioDeck\AudioDeck.exe
/// beside App\AppInfo\appinfo.ini. Everything stays in there, so the whole folder can move to another PC.
pub fn portable_dir() -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| if cfg!(windows) { portable_data(&std::env::current_exe().ok()?) } else { None }).clone()
}
fn portable_data(exe: &Path) -> Option<PathBuf> {
    let app = exe.parent()?.parent()?;
    app.join("AppInfo").join("appinfo.ini").is_file().then(|| app.parent().map(|d| d.join("Data")))?
}
pub fn data_dir() -> PathBuf {
    if let Some(d) = portable_dir() { return d; }
    #[cfg(windows)]
    if let Some(d) = store_dir() { return d.join("LocalState"); }
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA").map(PathBuf::from) } else {
        std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("AudioDeck")
}
/// For files that other programs read or write too.
#[cfg(windows)]
pub fn shared_temp() -> PathBuf { store_dir().map_or_else(std::env::temp_dir, |d| d.join("TempState")) }
/// The file to start AudioDeck with. An AppImage is unpacked only while it runs, so that is the AppImage, not the program inside.
pub fn program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    if let (Some(image), Some(dir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        // the names can also come from another AppImage that started us
        if !dir.is_empty() && exe.starts_with(&dir) && Path::new(&image).is_file() { return Ok(image.into()); }
    }
    Ok(exe)
}
pub fn user_root() -> PathBuf { data_dir().join("profiles") }

/// AUDIODECK_BUNDLED, else next to the program, else the Linux install location, else the source checkout.
pub fn bundled_root() -> PathBuf {
    if let Some(p) = std::env::var_os("AUDIODECK_BUNDLED").map(PathBuf::from).filter(|p| p.is_dir()) { return p; }
    let exe = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    let dir = exe.as_deref().and_then(Path::parent);
    let mut tries = vec![];
    if let Some(d) = dir { tries.push(d.join("profiles")); tries.push(d.join("../share/audiodeck/profiles")); }
    #[cfg(debug_assertions)] // only when developing: a release must not carry the path of the PC it was built on
    tries.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles"));
    tries.iter().find(|p| p.join("devices").is_dir()).unwrap_or(&tries[0]).clone()
}

#[derive(Default, Clone)]
pub struct Library {
    pub profiles: Vec<Profile>,
    pub errors: Vec<String>,
    /// (source, folder): bundled, user, dev (AUDIODECK_PROFILES). Later ones override earlier ones.
    pub roots: Vec<(String, PathBuf)>,
}

impl Library {
    pub fn load(bundled: PathBuf) -> Library {
        let mut roots = vec![("bundled".into(), bundled)];
        roots.extend(crate::components::roots());
        roots.push(("user".into(), user_root()));
        if let Some(d) = std::env::var_os("AUDIODECK_PROFILES").filter(|s| !s.is_empty()) { roots.push(("dev".into(), d.into())); }
        Library::from(roots)
    }
    /// Only the profiles in one folder, without those installed on this computer.
    pub fn only(root: PathBuf) -> Library { Library::from(vec![("bundled".into(), root)]) }
    fn from(roots: Vec<(String, PathBuf)>) -> Library {
        let mut lib = Library { roots, ..Default::default() };
        let mut by_id: BTreeMap<String, Profile> = BTreeMap::new();
        for (source, root) in &lib.roots {
            let devices = root.join("devices");
            let mut files = vec![];
            find_devices(&devices, 0, &mut files);
            for file in files {
                let folder = file.parent().unwrap().to_path_buf();
                let id = folder.strip_prefix(&devices).unwrap().to_string_lossy().replace('\\', "/");
                match load_profile(&file) {
                    Ok(mut p) => { p.id = id.clone(); p.folder = folder; p.source = source.clone(); by_id.insert(id, p); }
                    Err(e) => lib.errors.push(format!("{source}: {id}/device.json — {e}")),
                }
            }
        }
        let originals = by_id.clone();
        for p in by_id.values_mut() { apply_base(p, &originals, &mut lib.errors); }
        lib.profiles = by_id.into_values().collect();
        lib
    }

    pub fn get(&self, id: &str) -> Option<&Profile> { self.profiles.iter().find(|p| p.id.eq_ignore_ascii_case(id)) }

    /// The best profile for a piece of hardware: exact matches beat wildcards.
    pub fn best(&self, d: &Detected) -> Option<&Profile> {
        let mut best = (0, None);
        for p in &self.profiles {
            for r in &p.matches {
                let s = score(r, d);
                if s > best.0 { best = (s, Some(p)); }
            }
        }
        best.1
    }
}

fn find_devices(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 { return; }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { if p.extension().is_none_or(|x| x != "installing") { find_devices(&p, depth + 1, out); } }
        else if p.file_name().is_some_and(|n| n == "device.json") { out.push(p); }
    }
}

fn apply_base(p: &mut Profile, all: &BTreeMap<String, Profile>, errors: &mut Vec<String>) {
    p.folders = vec![p.folder.clone()];
    let mut seen = HashSet::from([p.id.clone()]);
    let mut next = p.base.clone().filter(|b| !b.is_empty());
    while let Some(id) = next {
        if !seen.insert(id.clone()) { errors.push(format!("{}: base chain loops", p.id)); return; }
        let Some(b) = all.get(&id) else { errors.push(format!("{}: base \"{id}\" not found", p.id)); return; };
        for (k, v) in &b.transports { p.transports.entry(k.clone()).or_insert_with(|| v.clone()); }
        for (k, v) in &b.commands { p.commands.entry(k.clone()).or_insert_with(|| v.clone()); }
        for (k, v) in &b.values { p.values.entry(k.clone()).or_insert_with(|| v.clone()); }
        if p.setup.is_none() { p.setup = b.setup.clone(); }
        if p.image.is_none() { p.image = b.image.clone(); }
        if p.variants.is_empty() { p.variants = b.variants.clone(); }
        if p.vendor.trim().is_empty() { p.vendor = b.vendor.clone(); }
        p.folders.push(b.folder.clone());
        next = b.base.clone().filter(|b| !b.is_empty());
    }
}

fn wildcard(pattern: &str, value: &str) -> bool {
    fn go(p: &[u8], v: &[u8]) -> bool {
        match p.first() {
            None => v.is_empty(),
            Some(b'*') => (0..=v.len()).any(|i| go(&p[1..], &v[i..])),
            Some(c) => v.first().is_some_and(|x| x.eq_ignore_ascii_case(c)) && go(&p[1..], &v[1..]),
        }
    }
    go(pattern.as_bytes(), value.as_bytes())
}

pub fn score(r: &MatchRule, d: &Detected) -> u32 {
    if !r.bus.eq_ignore_ascii_case(&d.bus) { return 0; }
    let mut s = 1;
    for (pat, val) in [(&r.vid, &d.vid), (&r.pid, &d.pid), (&r.vendor, &d.vendor), (&r.codec, &d.codec)] {
        let Some(pat) = pat else { continue };
        let Some(val) = val else { return 0 };
        if !wildcard(pat, val) { return 0; }
        s += if pat.contains('*') { 1 } else { 4 };
    }
    if let Some(i) = r.interface {
        if d.interface != Some(i) { return 0; }
        s += 4;
    }
    s
}

// ------------------------------------------------------------------ validation

pub const TYPES: [&str; 5] = ["sound-card", "headset", "headphones", "earphones", "microphone"];
pub const WEAR: [&str; 3] = ["over-ear", "headset", "in-ear"];

pub fn validate(p: &Profile, icon_ok: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = vec![];
    macro_rules! err { ($($a:tt)*) => { out.push(format!("error: {}", format!($($a)*))) } }
    macro_rules! warn { ($($a:tt)*) => { out.push(format!("warning: {}", format!($($a)*))) } }
    if p.vendor.trim().is_empty() { err!("device.json: \"vendor\" is empty"); }
    if p.model.trim().is_empty() { err!("device.json: \"model\" is empty"); }
    if p.matches.is_empty() && !p.is_template() { warn!("device.json: no \"match\" rules, so the profile can only be opened in preview"); }
    for r in &p.matches { if !["usb-hid", "usb-audio", "hda"].contains(&r.bus.as_str()) { err!("match: unknown bus \"{}\" (use usb-hid, usb-audio or hda)", r.bus); } }
    if !p.kind.is_empty() && !TYPES.contains(&p.kind.as_str()) { err!("device.json: unknown type \"{}\" (use {})", p.kind, TYPES.join(", ")); }
    for w in &p.wear { if !WEAR.contains(&w.as_str()) { err!("device.json: unknown wear \"{w}\" (use {})", WEAR.join(", ")); } }
    for s in p.sockets.iter().flatten() {
        if s.name.trim().is_empty() { err!("device.json: a socket has no name"); }
        if !["", "front", "back", "side"].contains(&s.place.as_str()) { err!("device.json: socket \"{}\": unknown place \"{}\" (use front, back or side)", s.name, s.place); }
        if !s.color.is_empty() && !crate::jacks::COLORS.iter().any(|c| c.0 == s.color) { err!("device.json: socket \"{}\": unknown color \"{}\"", s.name, s.color); }
        if !s.sense.is_empty() && !p.values.contains_key(&s.sense) { err!("device.json: socket \"{}\": senses with \"{}\", which isn't in values", s.name, s.sense); }
    }
    for (os, t) in &p.transports {
        if !["linux", "windows", "any"].contains(&os.as_str()) { err!("transports: unknown key \"{os}\" (use linux, windows or any)"); }
        if !["hid", "alsa", "none"].contains(&t.kind.as_str()) { err!("transports.{os}: unknown type \"{}\"", t.kind); }
        if t.kind == "alsa" && os == "windows" { err!("transports.{os}: ALSA only exists on Linux"); }
    }
    for (name, c) in &p.commands {
        if c.send.is_empty() { err!("commands.{name}: \"send\" is empty"); }
        for t in c.send.iter().chain(&c.reply) { if let Err(e) = template::validate(t) { err!("commands.{name}: {e}"); } }
    }
    for (name, v) in &p.values {
        if !["number", "bool", "enum"].contains(&v.kind.as_str()) { err!("values.{name}: type must be number, bool or enum"); }
        for (role, cmd) in [("set", &v.set), ("get", &v.get)] {
            let Some(cmd) = cmd else { continue };
            let Some(c) = p.commands.get(cmd) else { err!("values.{name}.{role}: command \"{cmd}\" doesn't exist"); continue };
            for t in c.send.iter().chain(&c.reply) {
                for a in template::field_names(t) { if a != "value" && !v.args.contains_key(&a) { err!("values.{name}: command \"{cmd}\" needs args.{a}"); } }
            }
        }
        if v.kind == "enum" && v.control.is_none() && v.options.as_ref().is_none_or(|o| o.is_empty()) { err!("values.{name}: enum needs \"options\""); }
        if v.set.is_none() && v.control.is_none() && !p.sockets.iter().flatten().any(|s| s.sense == *name) { warn!("values.{name}: no \"set\" command or ALSA \"control\", so it can't be changed"); }
    }
    for img in p.image.iter().chain(p.variants.iter().filter_map(|v| v.image.as_ref())) {
        if p.resolve(img).is_none() { warn!("image \"{img}\" not found"); }
    }
    let mut ids = HashSet::new();
    for v in &p.variants { if !ids.insert(v.id.to_lowercase()) { err!("two variants share the id \"{}\"", v.id); } }
    for dir in &p.folders {
        for f in json_files(&dir.join("panels")) {
            let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match load_json::<Json>(&f) {
                Err(e) => err!("panels/{name}: {e}"),
                Ok(v) => {
                    let (mut binds, mut icons) = (vec![], vec![]);
                    walk(&v, &mut binds, &mut icons);
                    for b in binds { if b != "status" && !p.values.contains_key(&b) { err!("panels/{name}: binds \"{b}\" which isn't in values"); } }
                    for i in icons { if !icon_ok(&i) { warn!("panels/{name}: unknown icon \"{i}\" (see pictogrammers.com/library/mdi)"); } }
                }
            }
        }
    }
    if !p.values.is_empty() && !p.has_panels() { warn!("no panels folder, so the app shows a generated page"); }
    out
}

fn walk(v: &Json, binds: &mut Vec<String>, icons: &mut Vec<String>) {
    match v {
        Json::Object(o) => for (k, v) in o {
            match (k.as_str(), v) {
                ("bind" | "toggle" | "level" | "enable" | "preamp" | "mode" | "output" | "surround", Json::String(s)) => binds.push(s.clone()),
                ("when", x) => if let Some(s) = x["bind"].as_str() { binds.push(s.into()) },
                ("icon", Json::String(s)) => icons.push(s.clone()),
                ("bands", Json::Array(a)) => binds.extend(a.iter().filter_map(|x| x.as_str().map(String::from))),
                ("levels" | "polarity", Json::Object(m)) => binds.extend(m.values().filter_map(|x| x.as_str().map(String::from))),
                _ => walk(v, binds, icons),
            }
        },
        Json::Array(a) => a.iter().for_each(|x| walk(x, binds, icons)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comments_and_trailing_commas() {
        let v: Json = serde_json::from_str(&strip_json("{ // c\n \"a\": \"http://x, }\", /* b */ \"b\": [1, 2, ], }")).unwrap();
        assert_eq!(v["a"], "http://x, }");
        assert_eq!(v["b"][1], 2);
    }
    #[test]
    fn portable_app_keeps_its_data_beside_it() {
        let d = std::env::temp_dir().join(format!("audiodeck-{}-paf", std::process::id()));
        let exe = d.join("App/AudioDeck/AudioDeck.exe");
        assert_eq!(portable_data(&exe), None); // the normal program
        std::fs::create_dir_all(d.join("App/AppInfo")).unwrap();
        std::fs::write(d.join("App/AppInfo/appinfo.ini"), "").unwrap();
        assert_eq!(portable_data(&exe), Some(d.join("Data")));
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn profiles_are_valid() {
        for root in ["profiles", "library"] {
            let lib = Library::only(Path::new(env!("CARGO_MANIFEST_DIR")).join(root));
            assert!(lib.errors.is_empty() && !lib.profiles.is_empty(), "{root}: {:?}", lib.errors);
            for p in &lib.profiles {
                let bad = validate(p, |i| crate::icons::glyph(i).is_some());
                assert!(bad.iter().all(|x| !x.contains("error") && !x.contains("icon")), "{}: {bad:?}", p.id);
            }
        }
    }
    #[test]
    fn chip_profile_beats_template() {
        let lib = Library::only(Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles"));
        let hda = |c: &str| Detected { bus: "hda".into(), vendor: Some("Realtek".into()), codec: Some(c.into()), ..Default::default() };
        assert_eq!(lib.best(&hda("ALC1220")).unwrap().id, "Realtek/ALC1220");
        assert_eq!(lib.best(&hda("ALC892")).unwrap().id, "Realtek/_template");
        assert!(lib.get("Realtek/ALC1220").unwrap().values.contains_key("MasterVolume"));
    }
    #[test]
    fn upgrades_old_key_casing() {
        let mut v: Json = serde_json::json!({"Vendor":"A","Model":"B","Match":[{"Bus":"hda"}],"Values":{"Bass":{"Type":"bool","Control":"X"}}});
        upgrade_keys(&mut v);
        let p: Profile = serde_json::from_value(v).unwrap();
        assert_eq!((p.vendor.as_str(), p.matches[0].bus.as_str(), p.values["Bass"].kind.as_str()), ("A", "hda", "bool"));
    }
}
