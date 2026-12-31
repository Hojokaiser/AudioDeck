//! The parts AudioDeck is made of. Each has its own folder, its own version, and one file with everything about it that
//! can change without a new AudioDeck. That file is built in; a newer one can be downloaded and then takes its place.
//! Downloads hold settings and pictures only, never programs.

pub mod equalizer;
pub mod network;
pub mod noise;
pub mod profiles;
mod settings;
pub mod surround;
pub mod themes;

use profiles::packs;
use profiles::profile::{bundled_root, data_dir, strip_json};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub struct Component {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// What an update can bring.
    pub about: &'static str,
    built_in: &'static str,
    /// The folder of `profiles` that belongs to it.
    folder: Option<&'static str>,
    check: fn(&str) -> Result<(), String>,
}
pub static ALL: [Component; 6] = [
    Component { id: "equalizer", name: "Equalizer", icon: "Equalizer", about: "Presets and the colours of the bands", built_in: include_str!("equalizer/equalizer.json"), folder: None, check: equalizer::check },
    Component { id: "noise", name: "Noise cancellation engine", icon: "AccountVoice", about: "Starting levels, and how quickly the noise gate opens and closes", built_in: include_str!("noise/noise.json"), folder: None, check: noise::check },
    Component { id: "surround", name: "Virtual 7.1", icon: "SurroundSound", about: "Where the speakers stand at first, and how each direction reaches your ears", built_in: include_str!("surround/surround.json"), folder: None, check: surround::check },
    Component { id: "network", name: "Network speakers", icon: "CastAudio", about: "How far behind each way of sending plays, and the quality of live sound", built_in: include_str!("network/network.json"), folder: None, check: network::check },
    Component { id: "themes", name: "Theme engine", icon: "PaletteOutline", about: "Themes, their pictures and the ready colours", built_in: include_str!("themes/themes.json"), folder: Some("skins"), check: themes::check },
    Component { id: "profiles", name: "Device profile engine", icon: "ExpansionCard", about: "The device profiles that come with AudioDeck. The ones you download have their own versions, under My devices.", built_in: include_str!("profiles/profiles.json"), folder: Some("devices"), check: |_| Ok(()) },
];
pub fn get(id: &str) -> &'static Component { ALL.iter().find(|c| c.id == id).expect("component") }

/// The time of the last change, yyyy.MM.dd.HH.mm, and the oldest AudioDeck that understands the file.
#[derive(Debug, Clone, Deserialize)]
pub struct Head { pub version: String, pub needs: String }

/// One download in the library's index.json.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer { pub id: String, pub version: String, pub needs: String, pub url: String, pub sha256: String, pub size: u64 }

pub fn parse<T: DeserializeOwned>(text: &str) -> Result<T, String> { serde_json::from_str(&strip_json(text)).map_err(|e| e.to_string()) }
/// Only this form compares rightly as text.
fn is_version(v: &str) -> bool { v.len() == 16 && v.bytes().enumerate().all(|(i, b)| if [4, 7, 10, 13].contains(&i) { b == b'.' } else { b.is_ascii_digit() }) }

impl Component {
    pub fn head(&self) -> Head { parse(self.built_in).expect("built-in component") }
    fn file(&self) -> String { format!("{}.json", self.id) }
    fn home(&self) -> PathBuf { data_dir().join("components").join(self.id) }
    /// A downloaded file, if it is sound, newer than the built-in one and made for this AudioDeck or an older one.
    fn accept(&self, text: &str) -> Result<Head, String> {
        let h: Head = parse(text)?;
        if !is_version(&h.version) || !is_version(&h.needs) { return Err("its version isn't written as yyyy.MM.dd.HH.mm".into()); }
        if h.needs.as_str() > env!("AUDIODECK_VERSION") { return Err(format!("it needs AudioDeck {} or newer", h.needs)); }
        if h.version <= self.head().version { return Err("it isn't newer than the built-in one".into()); }
        (self.check)(text)?;
        Ok(h)
    }
    fn updated_in(&self, home: &Path) -> Option<(String, Head)> {
        let text = std::fs::read_to_string(home.join(self.file())).ok()?;
        let h = self.accept(&text).ok()?;
        Some((text, h))
    }
    fn updated(&self) -> Option<(String, Head)> { if cfg!(test) { None } else { self.updated_in(&self.home()) } }
    /// The version in use, and whether it was downloaded.
    pub fn version(&self) -> (String, bool) { self.updated().map_or_else(|| (self.head().version, false), |u| (u.1.version, true)) }
    /// Back to what came with AudioDeck.
    pub fn original(&self) -> Result<(), String> { std::fs::remove_dir_all(self.home()).map_err(|e| e.to_string()) }

    fn install(&self, zip: &[u8], home: &Path) -> Result<String, String> {
        let files = packs::unpack(zip, "")?;
        let main = files.iter().find(|f| f.0 == self.file()).ok_or("the download is incomplete")?;
        let h = self.accept(&String::from_utf8_lossy(&main.1))?;
        if files.iter().any(|f| f.0 != self.file() && !self.folder.is_some_and(|d| f.0.starts_with(&format!("{d}/")))) { return Err("the download holds files that don't belong to it".into()); }
        packs::replace_folder(home, &files)?;
        Ok(h.version)
    }
    /// The download for this component, from what this AudioDeck came with.
    fn pack(&self) -> Result<Vec<u8>, String> {
        let mut files = vec![(self.file(), self.built_in.as_bytes().to_vec())];
        if let Some(d) = self.folder { files.extend(packs::read_folder(&bundled_root().join(d))?.into_iter().map(|(n, b)| (format!("{d}/{n}"), b))); }
        packs::zip_files(files)
    }
}

/// Folders with downloaded themes and profiles; they go over the bundled ones, and the user's own go over them.
pub fn roots() -> Vec<(String, PathBuf)> { ALL.iter().filter(|c| c.folder.is_some() && c.updated().is_some()).map(|c| ("updated".into(), c.home())).collect() }

/// Gets everything newer than what is in use, or only one component. Goes online only when asked to. Returns the names and versions of what it installed.
pub fn update(index_url: &str, only: Option<&str>) -> Result<Vec<String>, String> {
    let index = packs::fetch_index(index_url)?;
    let (mut done, mut bad) = (vec![], vec![]);
    for (c, o) in ALL.iter().filter(|c| only.is_none_or(|o| o == c.id)).filter_map(|c| Some((c, index.components.iter().find(|o| o.id == c.id)?))) {
        if !is_version(&o.version) || o.version <= c.version().0 { continue; }
        if o.needs.as_str() > env!("AUDIODECK_VERSION") { bad.push(format!("{} needs a newer AudioDeck", c.name)); continue; }
        match packs::download(&o.url, &o.sha256, index_url, c.name).and_then(|b| c.install(&b, &c.home())) { Ok(v) => done.push(format!("{} {v}", c.name)), Err(e) => bad.push(format!("{}: {e}", c.name)) }
    }
    if done.is_empty() && !bad.is_empty() { return Err(bad.join(". ")); }
    Ok(done)
}

/// What the library has a newer version of that works with this AudioDeck: the component and that version.
pub fn newer(index: &packs::PackIndex) -> Vec<(&'static str, String)> {
    ALL.iter().filter_map(|c| { let o = index.components.iter().find(|o| o.id == c.id)?; offers(o, &c.version().0, env!("AUDIODECK_VERSION")).then(|| (c.id, o.version.clone())) }).collect()
}
fn offers(o: &Offer, now: &str, app: &str) -> bool { is_version(&o.version) && o.version.as_str() > now && o.needs.as_str() <= app }

/// Adds the downloads of all components to a library made by `packs::make_index`.
pub fn make_packs(out: &Path) -> Result<Vec<Offer>, String> {
    let file = out.join("index.json");
    let mut index: packs::PackIndex = profiles::profile::load_json(&file)?;
    index.components.clear();
    for c in &ALL {
        let (h, b, url) = (c.head(), c.pack()?, format!("component-{}.zip", c.id));
        std::fs::write(out.join(&url), &b).map_err(|e| e.to_string())?;
        index.components.push(Offer { id: c.id.into(), version: h.version, needs: h.needs, url, sha256: packs::sha(&b), size: b.len() as u64 });
    }
    profiles::profile::save_json(&file, &index)?;
    Ok(index.components)
}

/// A component's file, read once and again after `forget`.
pub struct Data<T> { id: &'static str, kept: RwLock<Option<Arc<T>>> }
impl<T: DeserializeOwned> Data<T> {
    pub const fn new(id: &'static str) -> Self { Data { id, kept: RwLock::new(None) } }
    pub fn get(&self) -> Arc<T> {
        if let Some(d) = &*self.kept.read().unwrap() { return d.clone(); }
        let c = get(self.id);
        let d = Arc::new(c.updated().and_then(|u| parse::<T>(&u.0).ok()).unwrap_or_else(|| parse(c.built_in).expect("built-in component")));
        *self.kept.write().unwrap() = Some(d.clone());
        d
    }
    pub fn forget(&self) { *self.kept.write().unwrap() = None; }
}
pub fn forget() { equalizer::forget(); network::forget(); noise::forget(); surround::forget(); themes::forget(); }

#[cfg(test)]
mod tests {
    use super::*;
    fn newer(c: &Component) -> String { c.built_in.replacen(&c.head().version, "2099.01.01.00.00", 1) }
    #[test]
    fn an_update_is_noticed() {
        let o = |v: &str, needs: &str| Offer { id: "network".into(), version: v.into(), needs: needs.into(), ..Default::default() };
        let (now, app) = ("2026.12.30.10.00", "2026.12.30.12.00");
        assert!(offers(&o("2026.12.31.10.00", now), now, app));
        assert!(!offers(&o(now, now), now, app) && !offers(&o("2026.12.31.10.00", "2027.01.01.00.00"), now, app) && !offers(&o("newest", now), now, app));
    }
    fn folder(name: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("audiodeck-{}-{name}", std::process::id())); let _ = std::fs::remove_dir_all(&d); d }

    #[test]
    fn built_in_files_are_sound() {
        for c in &ALL {
            let h = c.head();
            assert!(is_version(&h.version) && is_version(&h.needs), "{}", c.id);
            (c.check)(c.built_in).unwrap_or_else(|e| panic!("{}: {e}", c.id));
            assert!(crate::icons::glyph(c.icon).is_some(), "{}", c.icon);
        }
    }
    #[test]
    fn an_update_takes_over_and_a_bad_one_does_not() {
        let c = get("equalizer");
        let home = folder("update");
        let zip = |files: Vec<(&str, &str)>| packs::zip_files(files.into_iter().map(|(n, t)| (n.to_string(), t.as_bytes().to_vec())).collect()).unwrap();
        // the needed AudioDeck is the one that is being built, whatever VERSION says now
        let good = newer(c).replace(&c.head().needs, env!("AUDIODECK_VERSION"));
        assert_eq!(c.install(&zip(vec![("equalizer.json", &good)]), &home).unwrap(), "2099.01.01.00.00");
        assert_eq!(c.updated_in(&home).unwrap().1.version, "2099.01.01.00.00");
        for (bad, why) in [(c.built_in.replace(&c.head().needs, env!("AUDIODECK_VERSION")).replacen(env!("AUDIODECK_VERSION"), "2020.01.01.00.00", 1), "newer"), (good.replace(&format!("\"needs\": \"{}", env!("AUDIODECK_VERSION")), "\"needs\": \"2099.01.01.00.00"), "needs AudioDeck"), (good.replace("[6, 5, 4", "[60, 5, 4"), "Bass boost"), ("{".into(), "")] {
            let e = c.install(&zip(vec![("equalizer.json", &bad)]), &home).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        assert!(c.install(&zip(vec![("equalizer.json", &good), ("extra.json", "{}")]), &home).unwrap_err().contains("belong"));
        // the good one is still there
        assert!(c.updated_in(&home).is_some());
        std::fs::write(home.join("equalizer.json"), "broken").unwrap();
        assert!(c.updated_in(&home).is_none());
        std::fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn a_pack_holds_its_themes() {
        let files = packs::unpack(&get("themes").pack().unwrap(), "").unwrap();
        assert!(files.iter().any(|f| f.0 == "themes.json") && files.iter().any(|f| f.0 == "skins/dragon/skin.json"));
    }
}
