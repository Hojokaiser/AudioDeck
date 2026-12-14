//! Profile packs: one zip per device folder, listed in a community index.json.
//! Packs hold data only (JSON, pictures, text); anything else in a zip is rejected, so a pack can never run code.

use crate::detect::{Detected, Device};
use crate::profile::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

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
pub struct PackIndex { pub format: u32, #[serde(skip_serializing_if = "Option::is_none")] pub name: Option<String>, pub packs: Vec<PackInfo> }

impl PackInfo { pub fn suits(&self, d: &Detected) -> bool { self.matches.iter().any(|r| score(r, d) > 0) } }

fn allowed(p: &Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| ALLOWED.contains(&e.to_lowercase().as_str())) }

/// A name that is safe as a folder on Linux and Windows.
pub fn clean(s: &str, fallback: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).collect();
    let s = s.trim().trim_matches('.').trim();
    if s.is_empty() { fallback.into() } else { s.into() }
}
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

/// Download, verify and install a pack.
pub fn install(pack: &PackInfo, index_url: &str) -> Result<String, String> {
    let url = if pack.url.contains("://") { pack.url.clone() } else { format!("{}/{}", index_url.rsplit_once('/').map_or(index_url, |x| x.0), pack.url) };
    let bytes = fetch(&url)?;
    if !hex(&Sha256::digest(&bytes)).eq_ignore_ascii_case(&pack.sha256) { return Err(format!("the download of {} is damaged or was changed, so it wasn't installed", pack.title)); }
    install_zip(&bytes, Some(&pack.id))
}
fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }

pub fn install_zip(bytes: &[u8], id: Option<&str>) -> Result<String, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).map(|f| String::from_utf8_lossy(f.name_raw()).replace('\\', "/"))).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    let (at, main) = names.iter().enumerate().filter(|(_, n)| n.rsplit('/').next() == Some("device.json")).min_by_key(|(_, n)| n.len()).ok_or("the zip has no device.json")?;
    let prefix = main.strip_suffix("device.json").unwrap().to_string(); // allow a top-level folder inside the zip
    let mut files = vec![];
    let mut total = 0;
    for (i, name) in names.iter().enumerate() {
        let Some(rel) = name.strip_prefix(&prefix) else { continue };
        if rel.is_empty() || rel.ends_with('/') { continue; }
        if !allowed(Path::new(rel)) { return Err(format!("packs may only contain data files; \"{rel}\" is not allowed")); }
        if rel.split('/').any(|p| p.is_empty() || clean(p, "") != p) { return Err(format!("unsafe path in the zip: {rel}")); }
        let mut data = vec![];
        z.by_index(i).map_err(|e| e.to_string())?.take(MAX_PACK).read_to_end(&mut data).map_err(|e| e.to_string())?;
        total += data.len() as u64;
        if total > MAX_PACK { return Err("the zip is too big for a profile".into()); }
        files.push((i, rel.to_string(), data));
    }
    let device = parse_profile(&String::from_utf8_lossy(&files.iter().find(|f| f.0 == at).unwrap().2)).map_err(|e| format!("device.json: {e}"))?;
    let id = id.map(String::from).unwrap_or_else(|| format!("{}/{}", clean(&device.vendor, "Unknown vendor"), clean(&device.model, "Device")));
    let target = device_dir(&id)?;
    let staging = target.with_extension("installing");
    let io = |e: std::io::Error| e.to_string();
    let _ = std::fs::remove_dir_all(&staging);
    for (_, rel, data) in files {
        let f = staging.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(&f, data)).map_err(io)?;
    }
    if target.exists() { std::fs::remove_dir_all(&target).map_err(io)?; }
    std::fs::rename(&staging, &target).map_err(io)?;
    Ok(id)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v { if p.is_dir() { walk(&p, out) } else if allowed(&p) { out.push(p) } }
}

pub fn export_zip(p: &Profile) -> Result<Vec<u8>, String> {
    let mut files = vec![];
    walk(&p.folder, &mut files);
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for f in files {
        let rel = f.strip_prefix(&p.folder).unwrap().to_string_lossy().replace('\\', "/");
        z.start_file(rel, zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        z.write_all(&std::fs::read(&f).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

pub fn uninstall(id: &str) -> Result<(), String> { std::fs::remove_dir_all(device_dir(id)?).map_err(|e| e.to_string()) }

/// Release files for a profiles repository: a zip per device and index.json.
pub fn make_index(root: &Path, out: &Path, name: Option<String>) -> Result<PackIndex, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let lib = Library::load(root.into());
    let mut index = PackIndex { format: 1, name, packs: vec![] };
    for p in lib.profiles.iter().filter(|p| p.source == "bundled") {
        let file = p.id.replace('/', "_").replace(' ', "-") + ".zip";
        let bytes = export_zip(p)?;
        std::fs::write(out.join(&file), &bytes).map_err(|e| e.to_string())?;
        index.packs.push(PackInfo { id: p.id.clone(), title: p.title(), version: p.version.clone(), description: p.description.clone(), authors: p.authors.clone(), matches: p.matches.clone(), url: file, sha256: hex(&Sha256::digest(&bytes)), size: bytes.len() as u64 });
    }
    save_json(&out.join("index.json"), &index)?;
    Ok(index)
}

// ------------------------------------------------------------------ new and edited profiles

/// A starter profile for hardware that has none.
pub fn create(d: &Device, vendor: &str, model: &str) -> Result<String, String> {
    let (vendor, model) = (clean(vendor, "Unknown vendor"), clean(model, "Device"));
    let id = format!("{vendor}/{model}");
    let folder = device_dir(&id)?;
    if folder.join("device.json").exists() { return Err(format!("You already have a profile called {id}.")); }
    let mut p = Profile { vendor, model, version: "0.1.0".into(), description: Some("Made with AudioDeck's Teach guide.".into()), ..Default::default() };
    if let Some(h) = &d.hid {
        p.matches.push(MatchRule { bus: "usb-hid".into(), vid: h.vid.clone(), pid: h.pid.clone(), interface: h.interface, ..Default::default() });
        p.transports.insert("any".into(), Transport { kind: "hid".into(), ..Default::default() });
        p.setup = Some(Setup { linux: Some("AudioDeck needs your permission to change this device's settings.".into()), ..Default::default() });
    } else { return Err("This device has no control interface to learn from. Everything its driver offers is on the Hardware mixer page already.".into()); }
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
    fn names() {
        assert_eq!(value_key("Bass level"), "BassLevel");
        assert_eq!(value_key("3D"), "Setting3D");
        assert_eq!((nice(0.0, true), nice(37.0, false), nice(-9.5, true)), (0.0, 40.0, -10.0));
        assert_eq!(clean("a/b:c..", "x"), "abc");
    }
}
