//! Profile packs: one zip per device folder, listed in a community index.json.
//! Packs hold data only (JSON, pictures, text); anything else in a zip is rejected, so a pack can never run code.

use crate::detect::{Detected, Device};
use crate::profile::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

/// The library everyone shares: the files of one release on GitHub, made by library.sh.
pub const LIBRARY: &str = "https://github.com/Hojokaiser/AudioDeck/releases/download/library/index.json";

/// The library's address; AUDIODECK_LIBRARY is for trying another one.
pub fn library() -> String { std::env::var("AUDIODECK_LIBRARY").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| LIBRARY.into()) }

/// The page where a new profile is handed in. The person adds the file there themself.
pub fn hand_in_url(p: &Profile) -> String {
    let encode = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let body = format!("Profile: {} {}\n\n**Drag the saved .zip file into this box**, then press the green button.\n\nWhat works, and what doesn't yet:\n\n", p.title(), p.version);
    format!("https://github.com/Hojokaiser/AudioDeck/issues/new?title={}&body={}", encode(&format!("Profile: {}", p.title())), encode(&body))
}

const ALLOWED: [&str; 8] = ["json", "png", "jpg", "jpeg", "svg", "webp", "md", "txt"];
const MAX_PACK: u64 = 64 << 20;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PackInfo {
    pub id: String, pub title: String, pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub description: Option<String>,
    pub authors: Vec<String>,
    #[serde(rename = "match")] pub matches: Vec<MatchRule>,
    /// Absolute, or relative to the index.
    pub url: String, pub sha256: String, pub size: u64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PackIndex {
    pub format: u32, #[serde(skip_serializing_if = "Option::is_none")] pub name: Option<String>, pub packs: Vec<PackInfo>,
    /// Newer parts of AudioDeck itself, see components/mod.rs.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub components: Vec<crate::components::Offer>,
}

impl PackInfo { pub fn suits(&self, d: &Detected) -> bool { self.matches.iter().any(|r| score(r, d) > 0) } }

fn allowed(p: &Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| ALLOWED.contains(&e.to_lowercase().as_str())) }

/// A name that is safe as a folder on Linux and Windows.
pub fn clean(s: &str, fallback: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    let s = s.trim().trim_matches('.').trim();
    if s.is_empty() { fallback.into() } else { s.into() }
}
/// A profile has the same name wherever it comes from, so a file replaces the download instead of standing next to it.
fn pack_id(p: &Profile) -> String { format!("{}/{}", clean(&p.vendor, "Unknown vendor"), clean(&p.model, "Device")) }
/// "Vendor/Model" → its folder below the user's profiles. Refuses anything that would leave it.
fn device_dir(id: &str) -> Result<PathBuf, String> {
    let parts: Vec<_> = id.split('/').collect();
    if parts.is_empty() || parts.len() > 4 || parts.iter().any(|p| p.is_empty() || clean(p, "") != *p) { return Err(format!("\"{id}\" isn't a valid profile name")); }
    Ok(parts.iter().fold(user_root().join("devices"), |d, p| d.join(p)))
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") && !url.starts_with("http://localhost") && !url.starts_with("http://127.0.0.1") { return Err("the address must start with https://".into()); }
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(60))).user_agent("AudioDeck").build().into();
    agent.get(url).call().and_then(|mut r| r.body_mut().with_config().limit(MAX_PACK).read_to_vec()).map_err(|e| e.to_string())
}
pub fn fetch_index(url: &str) -> Result<PackIndex, String> { serde_json::from_slice(&fetch(url)?).map_err(|e| e.to_string()) }

/// Gets a file named in an index, whose address may be relative to it, and checks that it arrived as it was published.
pub fn download(url: &str, sha256: &str, index_url: &str, title: &str) -> Result<Vec<u8>, String> {
    let url = if url.contains("://") { url.to_string() } else { format!("{}/{}", index_url.rsplit_once('/').map_or(index_url, |x| x.0), url) };
    let bytes = fetch(&url)?;
    if !sha(&bytes).eq_ignore_ascii_case(sha256) { return Err(format!("the download of {title} is damaged or was changed, so it wasn't installed")); }
    Ok(bytes)
}
/// Download, verify and install a pack.
pub fn install(pack: &PackInfo, index_url: &str) -> Result<String, String> { install_zip(&download(&pack.url, &pack.sha256, index_url, &pack.title)?, Some(&pack.id)) }
pub fn sha(b: &[u8]) -> String { Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect() }

fn names(z: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<Vec<String>, String> {
    (0..z.len()).map(|i| z.by_index(i).map(|f| String::from_utf8_lossy(f.name_raw()).replace('\\', "/"))).collect::<Result<_, _>>().map_err(|e| e.to_string())
}
/// The files below `prefix`, by their path from there. Only data files, and none that would land somewhere else.
pub fn unpack(bytes: &[u8], prefix: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut files = vec![];
    let mut total = 0;
    for (i, name) in names(&mut z)?.iter().enumerate() {
        let Some(rel) = name.strip_prefix(prefix) else { continue };
        if rel.is_empty() || rel.ends_with('/') { continue; }
        if !allowed(Path::new(rel)) { return Err(format!("packs may only contain data files; \"{rel}\" is not allowed")); }
        if rel.split('/').any(|p| p.is_empty() || clean(p, "") != p) { return Err(format!("unsafe path in the zip: {rel}")); }
        let mut data = vec![];
        z.by_index(i).map_err(|e| e.to_string())?.take(MAX_PACK).read_to_end(&mut data).map_err(|e| e.to_string())?;
        total += data.len() as u64;
        if total > MAX_PACK { return Err("the zip is too big for a profile".into()); }
        files.push((rel.to_string(), data));
    }
    Ok(files)
}
/// Writes the files beside the folder first, so it is never half there.
pub fn replace_folder(target: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let staging = target.with_extension("installing");
    let _ = std::fs::remove_dir_all(&staging);
    for (rel, data) in files {
        let f = staging.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, data)).map_err(io)?;
    }
    if target.exists() { std::fs::remove_dir_all(target).map_err(io)?; }
    std::fs::rename(&staging, target).map_err(io)
}

pub fn install_zip(bytes: &[u8], id: Option<&str>) -> Result<String, String> {
    let all = names(&mut zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?)?;
    let main = all.iter().filter(|n| n.rsplit('/').next() == Some("device.json")).min_by_key(|n| n.len()).ok_or("the zip has no device.json")?;
    let files = unpack(bytes, main.strip_suffix("device.json").unwrap())?; // allow a top-level folder inside the zip
    let device = parse_profile(&String::from_utf8_lossy(&files.iter().find(|f| f.0 == "device.json").unwrap().1)).map_err(|e| format!("device.json: {e}"))?;
    let id = id.map(String::from).unwrap_or_else(|| pack_id(&device));
    let target = device_dir(&id)?;
    let io = |e: std::io::Error| e.to_string();
    if target.exists() {
        // the old one may hold settings the person taught it themself, so it is kept outside the library
        let old = target.strip_prefix(user_root()).map(|r| data_dir().join("replaced").join(r)).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&old);
        std::fs::create_dir_all(old.parent().unwrap()).and_then(|_| std::fs::rename(&target, &old)).map_err(io)?;
    }
    replace_folder(&target, &files)?;
    Ok(id)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v { if p.is_dir() { walk(&p, out) } else if allowed(&p) { out.push(p) } }
}

pub fn export_zip(p: &Profile) -> Result<Vec<u8>, String> { zip_up(p, true) }
/// Only what the device can do, without how somebody arranged it.
pub fn hardware_zip(p: &Profile) -> Result<Vec<u8>, String> { zip_up(p, false) }
fn zip_up(p: &Profile, layout: bool) -> Result<Vec<u8>, String> {
    let mut files = read_folder(&p.folder)?;
    if !layout { files.retain(|f| f.0 != "layout.json"); }
    zip_files(files)
}
pub fn read_folder(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files = vec![];
    walk(dir, &mut files);
    files.into_iter().map(|f| Ok((f.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&f).map_err(|e| e.to_string())?))).collect()
}
pub fn zip_files(files: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, data) in files {
        z.start_file(name, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        z.write_all(&data).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

pub fn uninstall(id: &str) -> Result<(), String> { std::fs::remove_dir_all(device_dir(id)?).map_err(|e| e.to_string()) }

/// Release files for a profiles repository: a zip per device and index.json.
pub fn make_index(root: &Path, out: &Path, name: Option<String>) -> Result<PackIndex, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let lib = Library::only(root.into());
    if let Some(e) = lib.errors.first() { return Err(e.clone()); }
    let mut index = PackIndex { format: 1, name, packs: vec![], components: vec![] };
    for p in &lib.profiles {
        if p.id != pack_id(p) { return Err(format!("the folder {} must be called {}", p.id, pack_id(p))); }
        let file = p.id.replace('/', "_").replace(' ', "-") + ".zip";
        let bytes = export_zip(p)?;
        std::fs::write(out.join(&file), &bytes).map_err(|e| e.to_string())?;
        index.packs.push(PackInfo { id: p.id.clone(), title: p.title(), version: p.version.clone(), description: p.description.clone(), authors: p.authors.clone(), matches: p.matches.clone(), url: file, sha256: sha(&bytes), size: bytes.len() as u64 });
    }
    save_json(&out.join("index.json"), &index)?;
    Ok(index)
}

// ------------------------------------------------------------------ new and edited profiles

/// A starter profile for hardware that has none.
pub fn create(d: &Device, vendor: &str, model: &str, kind: &str, wear: &[&str], sockets: Option<Vec<SocketDef>>) -> Result<String, String> {
    let (vendor, model) = (clean(vendor, "Unknown vendor"), clean(model, "Device"));
    let id = format!("{vendor}/{model}");
    let folder = device_dir(&id)?;
    if folder.join("device.json").exists() { return Err(format!("You already have a profile called {id}.")); }
    let mut p = Profile { vendor, model, version: "0.1.0".into(), description: Some("Made with AudioDeck.".into()), kind: kind.into(), wear: wear.iter().map(|w| w.to_string()).collect(), sockets, ..Default::default() };
    if let Some(h) = &d.hid {
        p.matches.push(MatchRule { bus: "usb-hid".into(), vid: h.vid.clone(), pid: h.pid.clone(), interface: h.interface, ..Default::default() });
    } else if let Some(c) = &d.chip {
        p.matches.push(MatchRule { bus: c.bus.clone(), vid: c.vid.clone(), pid: c.pid.clone(), vendor: c.vendor.clone(), codec: c.codec.clone(), ..Default::default() });
    } else { return Err("AudioDeck can't recognise this device again, so it can't keep anything about it.".into()); }
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    save_json(&folder.join("device.json"), &p)?;
    Ok(id)
}

fn edit(p: &Profile, f: impl FnOnce(&mut serde_json::Map<String, Json>)) -> Result<(), String> {
    let file = p.folder.join("device.json");
    let mut root: Json = load_json(&file)?;
    f(root.as_object_mut().ok_or("device.json isn't an object")?);
    save_json(&file, &root)
}

pub fn set_image(p: &Profile, from: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p.folder.join("images")).map_err(|e| e.to_string())?;
    std::fs::copy(from, p.folder.join("images/device.png")).map_err(|e| e.to_string())?;
    edit(p, |root| { root.insert("image".into(), "images/device.png".into()); })
}

/// Back to what AudioDeck finds and guesses itself.
/// How its owner arranged the pages goes along with the profile. Which groups are folded is nobody else's business.
pub fn set_layout(p: &Profile, l: &crate::layout::Layout) -> Result<(), String> { save_json(&p.folder.join("layout.json"), &crate::layout::Layout { folded: vec![], ..l.clone() }) }
pub fn guess_again(p: &Profile) -> Result<(), String> { edit(p, |root| for k in ["type", "wear", "sockets"] { root.shift_remove(k); }) }

/// What the device is, what can be worn with it, and its sockets (None: leave them as they are).
pub fn describe(p: &Profile, kind: &str, wear: &[&str], sockets: Option<&[SocketDef]>) -> Result<(), String> {
    if p.kind == kind && p.wear == wear && sockets.is_none_or(|s| p.sockets.as_deref() == Some(s)) { return Ok(()); }
    edit(p, |root| {
        root.insert("type".into(), kind.into());
        if wear.is_empty() { root.shift_remove("wear"); } else { root.insert("wear".into(), json!(wear)); }
        if let Some(s) = sockets { root.insert("sockets".into(), json!(s)); }
    })
}

/// Adds (or replaces) a learned setting and its command.
pub fn add_learned(p: &Profile, label: &str, l: &crate::learn::Learned, names: &[String]) -> Result<String, String> {
    let key = value_key(label);
    let cmd = format!("learn-{}", key.to_lowercase());
    let mut v = json!({ "type": l.kind, "label": label.trim(), "set": cmd, "remember": true }); // there's no read command, so keep the last value
    if l.kind == "number" { v["min"] = nice(l.min, true).into(); v["max"] = nice(l.max, false).into(); }
    if l.kind == "enum" {
        v["options"] = l.choices.iter().enumerate().map(|(i, c)| (names.get(i).map(|n| n.trim()).filter(|n| !n.is_empty()).map_or_else(|| format!("Choice {}", i + 1), String::from), json!(c))).collect::<serde_json::Map<_, _>>().into();
    }
    edit(p, |root| {
        // learned commands go to the device's control interface
        if p.transports.is_empty() {
            root.insert("transports".into(), json!({ "any": { "type": "hid" } }));
            root.entry("setup").or_insert_with(|| json!({ "linux": "AudioDeck needs your permission to change this device's settings." }));
        }
        for (section, k, val) in [("commands", &cmd, json!({ "send": l.send })), ("values", &key, v)] {
            let s = root.entry(section).or_insert_with(|| json!({}));
            if !s.is_object() { *s = json!({}); }
            s[k.as_str()] = val;
        }
    })?;
    Ok(key)
}

pub fn forget(p: &Profile, key: &str) -> Result<(), String> {
    edit(p, |root| {
        let cmd = root.get_mut("values").and_then(Json::as_object_mut).and_then(|v| v.shift_remove(key)).and_then(|v| v["set"].as_str().map(String::from));
        if let Some(c) = cmd.filter(|c| c.starts_with("learn-")) { root.get_mut("commands").and_then(Json::as_object_mut).map(|m| m.shift_remove(&c)); }
    })
}

/// "Bass level" → "BassLevel"
pub fn value_key(label: &str) -> String {
    let k: String = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| { let mut c = w.chars(); c.next().unwrap().to_uppercase().chain(c).collect::<String>() }).collect();
    if k.chars().next().is_some_and(char::is_alphabetic) { k } else { format!("Setting{k}") }
}

/// From the lowest to the highest value seen, widened to round numbers (0..1 stays 0..1).
fn nice(v: f64, down: bool) -> f64 {
    if (0.0..=1.0).contains(&v) { return if down { 0.0 } else { 1.0 }; }
    let step = if v.abs() <= 10.0 { 1.0 } else if v.abs() <= 100.0 { 10.0 } else { 100.0 };
    (if down { (v / step).floor() } else { (v / step).ceil() }) * step
}

#[cfg(test)]
mod tests {
    use super::*;
    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, t) in files { z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(t.as_bytes()).unwrap(); }
        z.finish().unwrap().into_inner()
    }
    #[test]
    fn refuses_programs_and_escapes() {
        assert!(install_zip(&zip_of(&[("device.json", "{}"), ("run.sh", "x")]), Some("A/B")).unwrap_err().contains("not allowed"));
        assert!(install_zip(&zip_of(&[("device.json", "{}"), ("../../x.json", "{}")]), Some("A/B")).unwrap_err().contains("unsafe"));
        assert!(install_zip(&zip_of(&[("device.json", "{}")]), Some("../../etc")).is_err());
        assert!(install_zip(&zip_of(&[("readme.txt", "hi")]), None).is_err());
    }
    #[test]
    fn the_arrangement_goes_along() {
        let dir = std::env::temp_dir().join(format!("audiodeck-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("device.json"), "{}").unwrap();
        let p = Profile { folder: dir.clone(), ..Default::default() };
        let mut l = crate::layout::Layout { folded: vec!["Sound".into()], ..Default::default() };
        l.names.insert("equalizer".into(), "My EQ".into());
        set_layout(&p, &l).unwrap();
        let zip = export_zip(&p).unwrap();
        let mut z = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
        let hardware = zip::ZipArchive::new(Cursor::new(hardware_zip(&p).unwrap())).unwrap();
        assert!(hardware.index_for_name("layout.json").is_none() && hardware.index_for_name("device.json").is_some());
        let back: crate::layout::Layout = serde_json::from_reader(z.by_name("layout.json").unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(back.name("equalizer"), Some("My EQ"));
        assert!(back.folded.is_empty());
    }
    #[test]
    fn library_pack_survives_a_round_trip() {
        let out = std::env::temp_dir().join(format!("audiodeck-index-{}", std::process::id()));
        let index = make_index(&Path::new(env!("CARGO_MANIFEST_DIR")).join("library"), &out, None).unwrap();
        let x7 = index.packs.iter().find(|p| p.id == "Creative Labs/Sound Blaster X7").unwrap();
        let bytes = std::fs::read(out.join(&x7.url)).unwrap();
        assert_eq!(sha(&bytes), x7.sha256);
        assert!(x7.suits(&Detected { bus: "usb-hid".into(), vid: Some("041E".into()), pid: Some("323A".into()), interface: Some(4), ..Default::default() }));
        let names: Vec<String> = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap().file_names().map(|n| n.unwrap().to_string()).collect();
        assert!(names.contains(&"device.json".to_string()) && names.iter().any(|n| n.starts_with("panels/")));
        std::fs::remove_dir_all(out).unwrap();
    }
    #[test]
    fn hand_in_page() {
        let u = hand_in_url(&Profile { vendor: "A&B".into(), model: "X 1".into(), ..Default::default() });
        assert!(u.contains("title=Profile%3A%20A%26B%20X%201&body=") && !u.contains(' '));
    }
    #[test]
    fn names() {
        assert_eq!(value_key("Bass level"), "BassLevel");
        assert_eq!(value_key("3D"), "Setting3D");
        assert_eq!((nice(0.0, true), nice(37.0, false), nice(-9.5, true)), (0.0, 40.0, -10.0));
        assert_eq!(clean("a/b:c..", "x"), "abc");
    }
}
