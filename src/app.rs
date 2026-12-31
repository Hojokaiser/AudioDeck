//! The window: state, navigation and the glue between devices, the sound server and the pages.

use crate::detect::{self, Device, Kind};
use crate::effects::{Chains, Effects, Support};
use crate::jacks::Jack;
use crate::profile::{self, Library, Profile, Variant};
use crate::session::{Event, Session, Status, Val};
use crate::system::{self, Card, Dir, Endpoint, System};
use crate::ui::panels::*;
use crate::ui::phones::Phones;
use crate::ui::theme::{self, Look, Images, Palette, Skin, body, semi};
use crate::ui::edit::{Catalog, Edit};
use crate::ui::widgets::{self as w, Seg, Spk};
use eframe::egui::{self, *};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub skin: String,
    /// How levels are drawn everywhere: fader, knob or slider.
    pub controls: String,
    /// How on and off is drawn everywhere: "switch" or "tick".
    pub toggles: String,
    /// 1 is the normal size of text and controls.
    pub size: f32,
    pub last_device: Option<String>,
    /// "Default device" in the device list: show whichever device sound plays on now, and move along when that changes.
    pub follow: bool,
    pub index_url: String,
    /// "profile id:key" → value, e.g. headphone type.
    pub prefs: BTreeMap<String, String>,
    pub variants: BTreeMap<String, String>,
    pub advanced: bool,
    pub check_community: bool,
    /// Volume sliders go up to 150 %.
    pub loud: bool,
    /// Volume controls light up with the sound.
    pub meters: bool,
    /// Other AudioDecks on the network can find this computer (Wi-Fi streaming).
    pub visible: bool,
    /// Network devices added on the Wi-Fi streaming page; each is a sound device.
    pub streams: Vec<crate::net::Target>,
    /// "This computer" in the side panel is folded.
    pub fold_computer: bool,
    /// The colour of the whole app, "#RRGGBB". Empty: as the style has it.
    pub accent: String,
    pub effects: Chains,
    /// Virtual 7.1 for headphones (Linux), by `effects::key`.
    pub surround: BTreeMap<String, crate::components::surround::Setup>,
    /// Inputs heard through the speakers (Linux): PipeWire name → on, level.
    pub listen: BTreeMap<String, (bool, f32)>,
    /// Apps recorded into the "AudioDeck mix" input (Linux), by name.
    pub rec_apps: std::collections::BTreeSet<String>,
    pub my_presets: Vec<(String, [f32; 10])>,
}
impl Default for Settings {
    fn default() -> Self { Settings { skin: "studio-light".into(), controls: String::new(), toggles: String::new(), size: 1.0, last_device: None, follow: false, fold_computer: false, accent: String::new(), index_url: String::new(), prefs: BTreeMap::new(), variants: BTreeMap::new(), advanced: false, check_community: true, loud: false, meters: true, visible: true, streams: vec![], effects: Chains::new(), surround: BTreeMap::new(), listen: BTreeMap::new(), rec_apps: Default::default(), my_presets: vec![] } }
}
fn settings_file() -> PathBuf { profile::data_dir().join("settings.json") }

#[derive(Default, Clone)]
pub struct Args { /// The first window, which looks after the network speakers.
    pub first: bool, pub device: Option<String>, pub skin: Option<String>, pub page: Option<String>, pub preview: Vec<(String, Val)>, pub screenshot: Option<PathBuf>, pub size: Option<[f32; 2]> }

/// Where the user's own picture of a device is kept.
pub const PICTURE: &str = "devicePicture";

type Job = Box<dyn FnOnce(&mut App) + Send>;

pub struct App {
    pub ctx: Context,
    args: Args,
    pub set: Settings,
    saved: Option<Instant>,
    pub lib: Library,
    pub devices: Vec<Device>,
    pub dev: Option<Device>,
    pub status: Status,
    pub hub: Hub,
    pub panels: IndexMap<String, PanelDef>,
    panel_errors: IndexMap<String, String>,
    pub nav: AppNav,
    presets: Vec<EqPreset>,
    pub page: String,
    pub skins: Vec<Skin>,
    pub skin: Skin,
    pub pal: Palette,
    pub images: Images,
    pub system: System,
    pub st: system::State,
    /// The same as the system reports it, before screens get their names.
    raw: system::State,
    /// Device key → what each of its screens is called by the computer.
    screens: std::collections::HashMap<String, Vec<String>>,
    pub effects: Effects,
    pub fx: Support,
    sent: Option<(Vec<(String, String)>, Chains, String)>,
    /// When the effects were last changed, and the apps moved into their own equalizer since (with when).
    sent_at: Option<Instant>,
    moved: std::collections::HashMap<(String, String), Instant>,
    #[cfg(target_os = "linux")]
    routes: crate::routes::Routes,
    #[cfg(target_os = "linux")]
    routed: Option<crate::routes::Want>,
    jobs: (Sender<Job>, Receiver<Job>),
    toasts: Vec<(String, bool, Instant)>,
    confirm: Option<(String, String)>,
    pub speaker: Option<Spk>,
    /// How loud everything on screen is.
    pub meter: system::meter::Meter,
    pub finder: crate::net::Finder,
    /// When a speaker that moved was last looked for.
    pub looked: Option<Instant>,
    pub casts: crate::cast::Casts,
    #[cfg(target_os = "linux")]
    outputs: crate::outputs::Outputs,
    pub spectrum: crate::system::spectrum::Spectrum,
    /// Whether any sound is heard in this frame.
    pub moving: bool,
    /// The open device and the speakers the computer last sent sound for.
    pub followed: Option<(String, u32)>,
    /// How the user arranged this device's pages, and what there is to arrange.
    pub layout: crate::layout::Layout,
    pub catalog: Catalog,
    pub edit: Edit,
    /// Where the last block's controls are, while editing.
    pub drawn: Vec<(String, Rect)>,
    /// A folding title is drawn above the block being drawn now, so it leaves out its own.
    pub titled: bool,
    /// What the driver reports about this device's sockets.
    jacks: Option<Vec<Jack>>,
    pub pages: crate::ui::pages::PageState,
    started: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, args: Args) -> App {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut set: Settings = profile::load_json(&settings_file()).unwrap_or_default();
        // on Windows a network speaker plays whatever the computer plays: never by itself after a start. Your groups stay in the list.
        #[cfg(windows)]
        { set.streams.retain(|t| t.kind() == crate::net::Kind::Theater); for t in &mut set.streams { t.used = crate::net::Use::Off; } }
        let wake = |c: &Context| { let c = c.clone(); move || c.request_repaint() };
        let pal = Palette::new(&Skin::default());
        let mut app = App {
            system: System::start(wake(&ctx)), effects: Effects::start(wake(&ctx)), fx: crate::effects::support(), st: Default::default(), raw: Default::default(), screens: Default::default(), sent: None, sent_at: None, moved: Default::default(),
            #[cfg(target_os = "linux")] routes: crate::routes::Routes::start(), #[cfg(target_os = "linux")] routed: None,
            set, saved: None, lib: Library::default(), devices: vec![], dev: None, status: Status::Connecting, hub: Hub::default(), panels: IndexMap::new(), panel_errors: IndexMap::new(), nav: AppNav::default(), presets: vec![],
            followed: None, meter: system::meter::Meter::new(wake(&ctx)), finder: crate::net::Finder::new(wake(&ctx)), looked: None, casts: Default::default(), #[cfg(target_os = "linux")] outputs: Default::default(), spectrum: Default::default(), moving: false, page: args.page.clone().unwrap_or_default(), skins: vec![], skin: Skin::default(), pal, images: Images::default(), jobs: channel(), toasts: vec![], confirm: None, speaker: None, layout: Default::default(), catalog: Catalog::default(), edit: Edit::default(), drawn: vec![], titled: false, jacks: None, pages: Default::default(), started: Instant::now(), args, ctx,
        };
        app.rescan();
        app.watch();
        app.ask_library();
        app
    }

    /// Run `work` in the background, then `done` with its result in the window.
    pub fn spawn<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
        let (tx, ctx) = (self.jobs.0.clone(), self.ctx.clone());
        std::thread::spawn(move || { let r = work(); let _ = tx.send(Box::new(move |a: &mut App| done(a, r))); ctx.request_repaint(); });
    }

    /// Notices devices being plugged in and profile files being edited.
    fn watch(&self) {
        let (tx, ctx) = (self.jobs.0.clone(), self.ctx.clone());
        let roots: Vec<PathBuf> = self.lib.roots.iter().map(|r| r.1.clone()).collect();
        std::thread::spawn(move || {
            let (mut last, mut round) = ((hardware_print(), files_print(&roots)), 0u32);
            loop {
                std::thread::sleep(Duration::from_secs(2));
                // "Quit AudioDeck" in the tray
                if crate::tray::quitting() { ctx.send_viewport_cmd(ViewportCommand::Close); ctx.request_repaint(); return; }
                // reading through the profile files is more work, on an old hard disk above all
                round += 1;
                let now = (hardware_print(), if round % 3 == 0 { files_print(&roots) } else { last.1 });
                if now == last { continue; }
                if tx.send(Box::new(|a: &mut App| { a.images.forget_changed(); a.rescan() })).is_err() { return; }
                ctx.request_repaint();
                last = now;
            }
        });
    }

    pub fn library_url(&self) -> String { let u = self.set.index_url.trim(); if u.is_empty() { crate::packs::library() } else { u.into() } }
    /// Fetches the list of shared profiles, once. It is the same list for everyone: nothing about this computer is sent.
    pub fn ask_library(&mut self) {
        if !self.set.check_community || self.pages.asked { return; }
        self.pages.asked = true;
        let u = self.library_url();
        self.spawn(move || crate::packs::fetch_index(&u), |a, r| {
            a.pages.packs = Some(r);
            a.component_news();
            // told once for each update; the dot beside Settings stays
            let new = a.pages.updates.iter().map(|u| format!("{} {}", u.0, u.1)).collect::<Vec<_>>().join(", ");
            if new.is_empty() || a.set.prefs.get("components:told") == Some(&new) { return; }
            let names: Vec<&str> = a.pages.updates.iter().map(|u| crate::components::get(u.0).name).collect();
            let text = format!("Update available: {}. See Settings, Components.", names.join(", "));
            a.toast(text, false);
            a.set.prefs.insert("components:told".into(), new);
            a.save();
        });
    }
    /// Which components the library has a newer version of.
    pub fn component_news(&mut self) {
        self.pages.updates = match &self.pages.packs { Some(Ok(i)) => crate::components::newer(i), _ => vec![] };
    }
    /// The shared profile for the open device, if it has none yet.
    pub fn offered(&self) -> Option<crate::packs::PackInfo> {
        let d = self.dev.as_ref().filter(|d| !d.preview && d.profile.as_ref().is_none_or(|p| p.is_template()))?;
        let Some(Ok(index)) = &self.pages.packs else { return None };
        index.packs.iter().find(|x| d.hid.iter().chain(d.chip.iter()).any(|h| x.suits(h)) && self.lib.get(&x.id).is_none()).cloned()
    }
    pub fn install_pack(&mut self, x: crate::packs::PackInfo) {
        self.pages.busy = true;
        let url = self.library_url();
        self.spawn(move || crate::packs::install(&x, &url).map(|_| x.title), |a, r| {
            a.pages.busy = false;
            match r {
                Ok(t) => {
                    let had = a.dev.as_ref().and_then(|d| d.profile.as_ref()).map(|p| p.id.clone());
                    a.rescan();
                    // show the new pages at once
                    if let Some(d) = a.dev.clone().filter(|d| !d.preview && d.profile.as_ref().map(|p| p.id.clone()) != had) { a.open(d, true); }
                    a.toast(format!("The profile for {t} is installed"), false);
                }
                Err(e) => a.toast(format!("Not installed: {e}"), true),
            }
        });
    }

    pub fn save(&mut self) { self.saved = Some(Instant::now()); self.ctx.request_repaint_after(Duration::from_millis(600)); }
    fn save_now(&mut self) {
        self.saved = None;
        if let Err(e) = profile::save_json(&settings_file(), &self.set) { self.toast(format!("Your settings couldn't be saved: {e}"), true); }
    }
    pub fn toast(&mut self, t: impl Into<String>, bad: bool) {
        let t = t.into();
        self.toasts.retain(|x| x.0 != t);
        self.toasts.push((t, bad, Instant::now()));
        if self.toasts.len() > 3 { self.toasts.remove(0); }
    }

    // ---------------------------------------------------------------- devices
    pub fn rescan(&mut self) {
        crate::components::forget();
        self.lib = Library::load(profile::bundled_root());
        self.skins = theme::discover(&self.lib.roots);
        self.use_skin();
        #[cfg(target_os = "linux")]
        {
            self.devices = detect::scan(&self.lib);
            self.devices.extend(detect::from_cards(&self.st.cards));
            let more = detect::from_network(&self.set.streams, &self.devices);
            self.devices.extend(more);
        }
        #[cfg(windows)]
        { self.devices = detect::scan_from(&self.lib, &self.st.cards); }
        for d in &mut self.devices {
            let key = format!("{}:about", Self::pref_base(d));
            if let Some(a) = self.set.prefs.get(&key).and_then(|t| serde_json::from_str(t).ok()) { d.tell(a); }
        }
        self.name_screens();
        // a preview stays open
        if let Some(id) = self.dev.as_ref().filter(|d| d.preview).and_then(|d| d.profile.as_ref()).map(|p| p.id.clone()) && let Some(p) = self.lib.get(&id) { let d = Device::preview(p); self.open(d, false); return; }
        if let Some(want) = self.args.device.take() {
            let by = |d: &&Device| d.key.eq_ignore_ascii_case(&want) || d.profile.as_ref().is_some_and(|p| p.id.eq_ignore_ascii_case(&want)) || d.title.eq_ignore_ascii_case(&want);
            let d = self.devices.iter().find(by).cloned().or_else(|| self.lib.get(&want).map(Device::preview));
            if let Some(d) = d { self.open(d, false); return; }
            self.toast(format!("No device or profile called \"{want}\""), true);
        }
        let key = self.dev.as_ref().map(|d| d.key.clone()).or_else(|| self.set.last_device.clone());
        let next = self.devices.iter().find(|d| Some(&d.key) == key.as_ref()).or_else(|| {
            // first start: the card you are listening to
            if !self.st.ready { return None; }
            let card = &self.st.endpoints.iter().find(|e| e.default && e.dir == Dir::Out)?.card;
            self.devices.iter().find(|d| self.card_of(d).is_some_and(|c| c.id == *card))
        }).or(if self.st.ready { self.devices.first() } else { None }).cloned();
        match next {
            Some(d) => self.open(d, false),
            None => { self.dev = None; self.hub = Hub::default(); self.load_pages(); self.catalog = Catalog::default(); self.layout = Default::default(); self.stop_edit(); }
        }
    }

    pub fn card_of(&self, d: &Device) -> Option<&Card> { self.st.cards.iter().find(|c| if d.alsa_card.is_some() { c.alsa == d.alsa_card } else { !d.card.is_empty() && c.id == d.card }) }
    pub fn endpoints_of(&self, d: &Device) -> Vec<Endpoint> {
        let Some(c) = self.card_of(d) else { return vec![] };
        let mut v: Vec<_> = self.st.endpoints.iter().filter(|e| e.card == c.id).cloned().collect();
        v.sort_by_key(|e| e.dir == Dir::In);
        v
    }
    pub fn profile(&self) -> Option<Arc<Profile>> { self.dev.as_ref().and_then(|d| d.profile.clone()) }
    /// The profile's own pages, when they can do something here.
    fn own_pages(d: &Device) -> Option<&Arc<Profile>> { d.profile.as_ref().filter(|p| d.preview || (!p.is_template() && (p.uses("hid") || p.uses("alsa")) && !p.values.is_empty())) }

    pub fn open(&mut self, d: Device, navigate: bool) {
        #[cfg_attr(windows, allow(unused_mut))]
        let mut defs = Self::own_pages(&d).map(|p| p.values.clone()).unwrap_or_default();
        let mut mixer = None;
        #[cfg(target_os = "linux")]
        if let Some((v, p)) = d.alsa_card.and_then(|c| crate::mixer::for_card(c, &self.screens_of(&d))) { defs.extend(v); mixer = Some(p); }
        #[cfg(windows)]
        let _ = &mut mixer;
        let print = |d: &Device, defs: &IndexMap<String, profile::ValueDef>| format!("{} {:?} {:?} {}", d.key, d.alsa_card, d.hid.as_ref().map(|h| &h.address), serde_json::to_string(&(defs, d.profile.as_ref().map(|p| (&p.commands, &p.transports)))).unwrap_or_default());
        let same = self.dev.as_ref().is_some_and(|o| self.hub.session.is_some() && print(o, &self.hub.defs) == print(&d, &defs));
        if !same {
            let ctx = self.ctx.clone();
            self.hub = Hub { session: Some(Session::open(&d, defs.clone(), move || ctx.request_repaint())), defs, ..Default::default() };
            self.status = if d.preview { Status::Preview } else { Status::Connecting };
            self.speaker = None;
            self.jacks = None;
            for (k, v) in &self.args.preview { self.hub.values.insert(k.clone(), v.clone()); }
        }
        if !d.preview && self.set.last_device.as_ref() != Some(&d.key) { self.set.last_device = Some(d.key.clone()); self.save(); }
        if self.dev.as_ref().is_some_and(|o| o.key != d.key) { self.stop_edit(); }
        self.dev = Some(d);
        self.load_pages();
        if let Some(m) = mixer { self.panels.insert("@mixer".into(), m); }
        self.catalog = Catalog::build(&self.panels);
        if self.dev.as_ref().is_some_and(|d| d.kind.worn()) && let Some(b) = self.catalog.blocks.get_mut("@speakers/setup") { b.name = "Headphones".into(); }
        if self.dev.as_ref().is_some_and(|d| !self.screens_of(d).is_empty()) && let Some(b) = self.catalog.blocks.get_mut("@sound/mode") { b.name = "Play on".into(); }
        self.load_layout();
        if navigate || !self.page_exists() { self.page = self.home(); }
    }

    /// Another device, on the same page when it has that too.
    pub fn switch_to(&mut self, d: Device) {
        let was = self.page.clone();
        self.open(d, false);
        let like = match was.as_str() { x if x.starts_with('@') || self.panels.contains_key(x) => was, "speakers" | "headphones" => "@speakers".into(), "equalizer" => "@effects".into(), _ => self.home() };
        self.page = match like.as_str() { "@speakers" => self.catalog.speakers.clone(), "@effects" => self.catalog.equalizer.clone(), _ => None }.unwrap_or(like);
        if !self.page_exists() || !self.side().0.iter().any(|g| g.items.iter().any(|i| i.0 == self.page)) && !matches!(self.page.as_str(), "@apps" | "@devices" | "@teach" | "@settings" | "@tools" | "@setup") { self.page = self.home(); }
    }

    /// What the screens on a graphics card are called: by the user, else by the screen itself. Empty for other devices.
    pub fn screens_of(&self, d: &Device) -> Vec<String> {
        self.screens.get(&d.key).map(|v| v.iter().enumerate().map(|(i, n)| self.set.prefs.get(&Self::screen_key(d, i)).filter(|x| !x.is_empty()).unwrap_or(n).clone()).collect()).unwrap_or_default()
    }
    pub fn screen_key(d: &Device, i: usize) -> String { format!("{}:screen{i}", d.key) }
    /// The sound server only knows "HDMI 2"; people know their screens.
    pub fn name_screens(&mut self) {
        self.st = self.raw.clone();
        #[cfg(target_os = "linux")]
        {
            self.screens = self.devices.iter().filter(|d| d.kind == Kind::Hdmi).filter_map(|d| Some((d.key.clone(), detect::monitor_names(d.alsa_card?)))).collect();
            for d in self.devices.iter().filter(|d| d.kind == Kind::Hdmi) {
                let Some(card) = self.st.cards.iter().find(|c| c.alsa == d.alsa_card) else { continue };
                let (id, names) = (card.id.clone(), self.screens_of(d));
                let Some(crate::speakers::Mode { socket: crate::speakers::Socket::Hdmi(n), .. }) = crate::speakers::parse(&card.mode, true) else { continue };
                let Some(name) = names.get(n).filter(|x| !x.is_empty()) else { continue };
                for e in self.st.endpoints.iter_mut().filter(|e| e.card == id && e.dir == Dir::Out) { e.name = name.clone(); }
            }
        }
    }

    /// The output or input in use unless an app picks another.
    pub fn default_end(&self, dir: Dir) -> Option<Endpoint> { self.st.endpoints.iter().find(|e| e.dir == dir && e.default).cloned() }
    /// The device an output or input belongs to.
    pub fn device_of(&self, e: &Endpoint) -> Option<Device> { self.devices.iter().find(|d| self.card_of(d).is_some_and(|c| c.id == e.card)).cloned() }
    /// "Default device": open the device sound plays on now, on the same page.
    fn follow_default(&mut self) {
        let Some(d) = self.default_end(Dir::Out).and_then(|e| self.device_of(&e)) else { return };
        if self.dev.as_ref().is_none_or(|x| x.key != d.key) { self.switch_to(d); }
    }
    /// Each app with an equalizer of its own goes through it, if it plays where sound goes by default: an app sent to
    /// a device on purpose stays there.
    fn route_apps(&mut self) {
        // the stand-ins need a moment to start after a change
        if self.sent_at.is_none_or(|t| t.elapsed() < Duration::from_millis(2500)) { if self.sent_at.is_some() { self.ctx.request_repaint_after(Duration::from_millis(600)); } return; }
        for a in self.st.apps.clone() {
            let key = crate::effects::app_key(a.dir, &a.name);
            let Some(e) = self.set.effects.get(&key).filter(|c| c.on).and_then(|_| crate::effects::app_endpoint(&key)) else { continue };
            let node = crate::effects::app_node(&e);
            if a.endpoint == node || !a.movable { continue; }
            let default = self.st.endpoints.iter().find(|x| x.dir == a.dir && x.default).map(|x| x.id.clone());
            if !a.endpoint.is_empty() && Some(&a.endpoint) != default.as_ref() { continue; }
            // once, then again only after a while if it didn't take
            let at = (a.id.clone(), node.clone());
            if self.moved.get(&at).is_some_and(|t| t.elapsed() < Duration::from_secs(10)) { continue; }
            self.moved.insert(at, Instant::now());
            self.system.run(crate::system::Action::AppMove { app: a.id, dir: a.dir, endpoint: node });
        }
    }
    fn page_exists(&self) -> bool {
        match self.page.as_str() { "" => false, "@speakers" | "@record" => self.dev.as_ref().is_some_and(|d| !d.preview), "@setup" => self.dev.as_ref().is_some_and(|d| !d.preview), "@mixer" => self.dev.as_ref().is_some_and(|d| !d.preview), x => x.starts_with('@') || self.panels.contains_key(x) || self.panel_errors.contains_key(x) }
    }
    pub fn home(&self) -> String {
        // the Mixer is always listed, even before the card's outputs are known: it is never where a device opens
        if let Some(i) = self.side().0.into_iter().flat_map(|g| g.items).find(|i| i.0 != crate::mixer::PAGE) { return i.0; }
        if self.dev.is_some() { self.catalog.speakers.clone().unwrap_or_else(|| "@speakers".into()) } else { "@devices".into() }
    }

    fn load_pages(&mut self) {
        self.panels.clear();
        self.panel_errors.clear();
        self.nav = AppNav::default();
        self.presets.clear();
        let Some(p) = self.dev.as_ref().and_then(Self::own_pages).cloned() else { return };
        for folder in p.folders.iter().rev() { // base folders first, so the profile's own files win
            for f in profile::json_files(&folder.join("panels")) {
                let id = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                match profile::load_json::<PanelDef>(&f) {
                    Ok(mut d) => { if d.id.trim().is_empty() { d.id = id; } self.panel_errors.shift_remove(&d.id); self.panels.insert(d.id.clone(), d); }
                    Err(e) => { self.panel_errors.insert(id, format!("{}: {e}", f.display())); }
                }
            }
        }
        if self.panels.is_empty() && self.panel_errors.is_empty() { let a = auto_panel(&p); self.panels.insert(a.id.clone(), a); }
        // the page with the speaker setup has one name on every device; Edit can still rename it
        for d in self.panels.values_mut() { if d.sections.iter().flat_map(|s| &s.controls).any(|c| c.kind == "speakers") { d.title = "Speakers".into(); } }
        if let Some(f) = p.resolve("app.json") { match profile::load_json(&f) { Ok(n) => self.nav = n, Err(e) => { self.panel_errors.insert("app".into(), format!("app.json: {e}")); } } }
        if self.nav.navigation.is_empty() {
            let mut ids: Vec<_> = self.panels.keys().chain(self.panel_errors.keys()).cloned().collect();
            ids.sort();
            self.nav.navigation = ids.into_iter().map(|i| NavEntry { panel: Some(i), header: None }).collect();
        }
        if let Some(f) = p.resolve("presets/eq.json") { self.presets = profile::load_json(&f).unwrap_or_default(); }
    }

    pub fn use_skin(&mut self) {
        let want = self.args.skin.as_ref().unwrap_or(&self.set.skin);
        self.skin = self.skins.iter().find(|s| s.id.eq_ignore_ascii_case(want)).or(self.skins.iter().find(|s| s.id == "studio-light")).or(self.skins.first()).cloned().unwrap_or_default();
        self.pal = Palette::new(&self.skin);
        if let Some(c) = self.accent() { self.pal.recolour(c); }
        self.pal.look = Look::of(&self.set.controls);
        self.pal.tick = self.set.toggles == theme::TICK;
        self.pal.apply(&self.ctx);
        self.ctx.set_zoom_factor(self.set.size.clamp(0.8, 2.0));
    }
    pub fn pick_size(&mut self, s: f32) { self.set.size = s; self.ctx.set_zoom_factor(s); self.save(); }
    pub fn pick_tick(&mut self, tick: bool) { self.set.toggles = if tick { theme::TICK } else { theme::SWITCH }.into(); self.pal.tick = tick; self.save(); }
    pub fn pick_look(&mut self, l: Look) { self.set.controls = l.id().into(); self.pal.look = l; self.save(); }
    /// The user's colour for the whole app, if it isn't the style's own.
    pub fn accent(&self) -> Option<Color32> { theme::parse_color(&self.set.accent) }
    pub fn pick_accent(&mut self, c: Option<Color32>) { self.set.accent = c.map(theme::hex).unwrap_or_default(); self.use_skin(); self.save(); }
    /// Art of the style and how to paint it: in the user's colour if there is one.
    fn art(&mut self, ctx: &Context, name: &str) -> Option<(TextureHandle, Color32)> {
        let f = self.skin.image(name)?;
        match self.accent() { Some(c) => Some((self.images.grey(ctx, &f)?, theme::vivid(c))), None => Some((self.images.get(ctx, &f)?, Color32::WHITE)) }
    }
    pub fn pick_skin(&mut self, id: &str) { self.args.skin = None; self.set.skin = id.into(); self.use_skin(); self.save(); }

    /// Choices about one device, stored under its profile or, without one, under the device itself.
    fn pref_key(&self, key: &str) -> Option<String> {
        Some(format!("{}:{key}", Self::pref_base(self.dev.as_ref()?)))
    }
    fn pref_base(d: &Device) -> String { d.profile.as_ref().filter(|p| !p.is_template()).map_or(d.key.clone(), |p| p.id.clone()) }
    pub fn pref(&self, key: &str) -> Option<&String> { self.set.prefs.get(&self.pref_key(key)?) }
    pub fn set_pref(&mut self, key: &str, v: String) { if let Some(k) = self.pref_key(key) { self.set.prefs.insert(k, v); self.save(); } }

    /// Choices made before a device had a profile go along with it.
    pub fn keep_prefs(&mut self, key: &str, id: &str) {
        let old: Vec<_> = self.set.prefs.iter().filter_map(|(k, v)| Some((format!("{id}:{}", k.strip_prefix(key)?.strip_prefix(':')?), v.clone()))).collect();
        self.set.prefs.extend(old);
        self.save();
    }

    /// What the listener wears, as chosen on the page; a headset is drawn as one until told otherwise.
    pub fn phones(&self) -> Phones {
        let can = self.wear();
        let chosen = self.pref("headphoneType").and_then(|v| can.iter().find(|k| k.id() == v));
        *chosen.unwrap_or(&can[0])
    }
    /// What this device can be worn as: part of its profile. Never empty.
    pub fn wear(&self) -> Vec<Phones> {
        let v: Vec<Phones> = self.dev.iter().flat_map(|d| d.wear()).filter_map(|w| Phones::ALL.into_iter().find(|k| k.id() == w)).collect();
        if v.is_empty() { Phones::ALL.to_vec() } else { v }
    }
    pub fn device_picture(&self) -> Option<PathBuf> { self.pref(PICTURE).map(PathBuf::from).filter(|p| p.is_file()) }
    pub fn pick_device_picture(&mut self) {
        let Some(key) = self.pref_key(PICTURE) else { return };
        self.spawn(|| rfd::FileDialog::new().set_title("A picture of your device").add_filter("Pictures", &crate::picture::ENDINGS).add_filter("All files", &["*"]).pick_file().map(|f| Self::copy_picture(&f)), move |a, r| match r {
            Some(Ok(f)) => { a.set.prefs.insert(key, f.to_string_lossy().into_owned()); a.save(); }
            Some(Err(e)) => a.toast(e, true),
            None => {}
        });
    }
    /// A copy, so it still works when the original is moved or deleted. Drawing it anew leaves out where and when a photo was taken.
    fn copy_picture(from: &std::path::Path) -> Result<PathBuf, String> {
        let img = crate::picture::open(from)?;
        let img = if img.width().max(img.height()) > 1000 { img.thumbnail(1000, 1000) } else { img };
        let dir = profile::data_dir().join("pictures");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let to = dir.join(format!("{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())));
        img.to_rgba8().save(&to).map_err(|e| e.to_string())?;
        Ok(to)
    }
    pub fn variant<'a>(&self, p: &'a Profile) -> Option<&'a Variant> { p.variants.iter().find(|v| self.set.variants.get(&p.id) == Some(&v.id)).or(p.variants.first()) }

    /// True when Linux keeps AudioDeck away from this device's settings.
    pub fn needs_access(&self) -> bool {
        self.dev.as_ref().is_some_and(|d| !d.preview && cfg!(target_os = "linux") && d.profile.as_ref().is_some_and(|p| p.uses("hid"))) && matches!(&self.status, Status::Problem(e) if e.to_lowercase().contains("permission"))
    }

    /// Sockets of a device: from the driver when it has sensors, else from the sound server.
    pub fn jacks_of(&self, d: &Device) -> Vec<Jack> {
        let found = self.jacks.clone().filter(|j| !j.is_empty()).or_else(|| self.card_of(d).map(|c| c.jacks.clone())).unwrap_or_default();
        let mut v = crate::jacks::shown(d.sockets(), found, d.kind.worn() || d.kind == Kind::Microphone);
        // sensors that only the device itself knows about
        for j in v.iter_mut().filter(|j| j.plugged.is_none() && !j.sense.is_empty()) { j.plugged = self.hub.values.get(&j.sense).map(Val::on); }
        if d.kind == Kind::Hdmi { for (j, n) in v.iter_mut().filter(|j| j.digital).zip(self.screens_of(d)) { if !n.is_empty() { j.name = n; } } }
        v
    }
    fn plug_news(&mut self, old: &[Jack], new: &[Jack]) {
        for j in new {
            let was = old.iter().find(|o| o.name == j.name && o.place == j.place).and_then(|o| o.plugged);
            if was.is_some() && j.plugged.is_some() && was != j.plugged {
                let at = if j.place.is_empty() { String::new() } else { format!(" ({})", j.place.to_lowercase()) };
                self.toast(format!("{}{at}: {}", j.name, if j.plugged == Some(true) { "plugged in" } else { "unplugged" }), false);
            }
        }
    }

    fn pump(&mut self) {
        while let Ok(j) = self.jobs.1.try_recv() { j(self); }
        let st = self.system.state();
        if st != self.raw {
            let ids = |s: &system::State| s.cards.iter().map(|c| (c.id.clone(), c.alsa)).collect::<Vec<_>>();
            let rescan = st.ready != self.st.ready || ids(&st) != ids(&self.raw);
            let mine = |s: &system::State| self.dev.as_ref().and_then(|d| s.cards.iter().find(|c| !d.card.is_empty() && c.id == d.card)).map(|c| c.jacks.clone());
            let (old, new) = (mine(&self.raw), mine(&st));
            self.raw = st;
            self.name_screens();
            self.follow();
            if cfg!(windows) && let (Some(a), Some(b)) = (old, new) { self.plug_news(&a, &b); }
            if rescan { self.rescan(); }
        }
        while let Some(e) = self.system.error() { self.toast(e, true); }
        while let Ok(e) = self.effects.errors.try_recv() { self.toast(e, true); }
        let events: Vec<_> = self.hub.session.as_ref().map(|s| s.events.try_iter().collect()).unwrap_or_default();
        for e in events {
            match e {
                Event::Status(s) => self.status = s,
                Event::Value(k, v) => if !self.args.preview.iter().any(|x| x.0 == k) {
                    let before = self.dev.clone().filter(|d| self.hub.values.contains_key(&k) && d.sockets().is_some_and(|s| s.iter().any(|s| s.sense == k))).map(|d| (self.jacks_of(&d), d));
                    self.hub.load(k, v);
                    if let Some((old, d)) = before { let new = self.jacks_of(&d); self.plug_news(&old, &new); }
                },
                Event::Db(k, v) => { self.hub.db.insert(k, v); }
                Event::Missing(k) => { self.hub.missing.insert(k); }
                Event::Failed(e) => self.toast(e, true),
                Event::Jacks(j) => { if let Some(old) = self.jacks.take() { self.plug_news(&old, &j); } self.jacks = Some(j); if self.dev.as_ref().is_some_and(|d| d.kind == Kind::Hdmi) { self.name_screens(); } }
            }
        }
        // keep the running effects in step with the settings and the devices that are there
        if self.fx == Support::Yes && self.st.ready && self.st.error.is_none() && self.args.screenshot.is_none() {
            let extra = self.sound_modules();
            // the devices, and on Linux a stand-in for each app with an equalizer of its own
            let mut eps = self.st.endpoints.clone();
            if cfg!(target_os = "linux") { eps.extend(self.set.effects.iter().filter(|x| x.1.on).filter_map(|x| crate::effects::app_endpoint(x.0))); }
            let job = (eps.iter().map(|e| (e.id.clone(), e.layout.clone())).collect::<Vec<_>>(), self.set.effects.clone(), extra.clone());
            if self.sent.as_ref() != Some(&job) {
                if self.sent.as_ref().is_none_or(|s| s.0 != job.0) { self.sent_at = Some(Instant::now()); }
                self.effects.set(eps, self.set.effects.clone(), extra); self.sent = Some(job);
            }
            if cfg!(target_os = "linux") { self.route_apps(); }
        }
        #[cfg(target_os = "linux")]
        if self.st.ready && self.args.screenshot.is_none() {
            // inputs heard, and the apps in the mix: only those that are there now
            let listen = self.set.listen.iter().filter(|x| x.1.0 && self.st.endpoints.iter().any(|e| e.dir == Dir::In && &e.id == x.0)).map(|x| (x.0.clone(), x.1.1)).collect();
            let mut mix: Vec<String> = self.st.apps.iter().filter(|a| a.dir == Dir::Out && !a.node.is_empty() && self.set.rec_apps.contains(&a.name)).map(|a| a.node.clone()).collect();
            mix.sort();
            let want = crate::routes::Want { listen, mix };
            if self.routed.as_ref() != Some(&want) { self.routes.set(want.clone()); self.routed = Some(want); }
        }
        if self.set.follow && self.edit.on == false { self.follow_default(); }
        if self.saved.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) { self.save_now(); }
        else if self.saved.is_some() { self.ctx.request_repaint_after(Duration::from_millis(200)); }
    }

    /// What runs beside the effects (Linux): the network devices, and Virtual 7.1 for the headphones that are there.
    #[cfg(target_os = "linux")]
    fn sound_modules(&self) -> String {
        // moving a virtual speaker counts when it is let go: every change starts the filters anew
        if self.sent.is_some() && self.ctx.input(|i| i.pointer.any_down()) { return self.sent.as_ref().unwrap().2.clone(); }
        // those AudioDeck feeds live with the window, see `outputs`
        let sent: Vec<crate::net::Target> = self.set.streams.iter().filter(|t| !(t.used == crate::net::Use::Output && t.kind().fed())).cloned().collect();
        let mut s = crate::net::pipewire_modules(&sent, self.set.visible);
        for e in self.st.endpoints.iter().filter(|e| e.dir == Dir::Out) {
            if let Some(x) = self.set.surround.get(&crate::effects::key(e)).filter(|x| x.on) { s.push_str(&crate::components::surround::module(&e.id, &e.name, x)); }
        }
        s
    }
    #[cfg(windows)]
    fn sound_modules(&self) -> String {
        if self.set.surround.values().all(|x| !x.on) { return String::new(); }
        if self.sent.is_some() && self.ctx.input(|i| i.pointer.any_down()) { return self.sent.as_ref().unwrap().2.clone(); }
        self.st.endpoints.iter().filter(|e| e.dir == Dir::Out).filter_map(|e| { let x = self.set.surround.get(&crate::effects::key(e)).filter(|x| x.on)?; Some(crate::components::surround::commands(&e.id, &e.name, x)) }).collect()
    }

    // ---------------------------------------------------------------- drawing
    pub fn status_text(&self) -> (String, Color32) {
        match &self.status {
            Status::Preview => ("Preview — not connected".into(), self.pal.text3),
            _ if self.needs_access() => ("Needs your permission".into(), self.pal.a),
            Status::Problem(e) => (e.clone(), self.pal.bad),
            Status::Connecting => ("Connecting…".into(), self.pal.text3),
            // a network device is there once its connection runs
            Status::Ready if self.dev.as_ref().is_some_and(|d| d.kind == detect::Kind::Network && self.card_of(d).is_none()) => ("Starting the connection…".into(), self.pal.text3),
            Status::Ready => ("Connected".into(), self.pal.good),
        }
    }

    /// Hands the parts a profile page needs to `f`, then does what the page asked for.
    pub fn with_ctx<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let pal = self.pal.clone();
        let profile = self.profile();
        let variant = profile.as_ref().and_then(|p| self.variant(p)).cloned();
        let (title, icon) = self.dev.as_ref().map_or(("No device".into(), "Speaker"), |d| (d.title.clone(), d.kind.icon()));
        let status = self.status_text();
        let (phones, wear, testing) = (self.phones(), self.wear(), self.testing_side());
        let mine = self.device_picture();
        // the device's own equalizer shows what it plays, like AudioDeck's does
        let live = match self.dev.clone() {
            Some(d) if cfg!(target_os = "linux") && self.set.meters && self.catalog.equalizer.as_deref() == Some(self.page.as_str()) => {
                match self.endpoints_of(&d).into_iter().filter(|e| e.dir == Dir::Out).max_by_key(|e| (e.speakers.len(), e.default)) {
                    Some(e) => { let ctx = self.ctx.clone(); self.spectrum.get(&format!("{}.monitor", e.id), move || ctx.request_repaint_after(Duration::from_millis(50))) }
                    None => vec![],
                }
            }
            _ => vec![],
        };
        let mut go = vec![];
        let r = f(&mut Ctx { device_picture: mine, layout: &self.layout, catalog: &self.catalog, edit: self.edit.on, titled: self.titled, spots: vec![], extra: vec![], extra_out: vec![], extra_drawn: false, p: &pal, hub: &mut self.hub, images: &mut self.images, profile: profile.as_deref(), variant: variant.as_ref(), panels: &self.panels, presets: &self.presets, device_title: &title, device_icon: icon, worn: self.dev.as_ref().is_some_and(|d| d.kind.worn()),
            status: (&status.0, status.1), phones, wear: &wear, testing, speaker: &mut self.speaker, go: &mut go, live });
        for g in go {
            match g {
                Go::Page(p) => self.page = p,
                Go::Variant(v) => if let Some(p) = &profile { self.set.variants.insert(p.id.clone(), v); self.save(); },
                Go::Action(a) => match a.as_str() { "refresh" => self.refresh(), "open-profiles" => self.page = "@devices".into(), "reload-ui" => self.rescan(), _ => {} },
                Go::Confirm { message, key } => self.confirm = Some((message, key)),
                Go::Pref(k, v) => self.set_pref(&k, v),
                Go::Speakers(set) => self.choose_speakers(set),
                Go::TestSide(side) => self.test_side(side),
            }
        }
        r
    }
    pub fn refresh(&mut self) { if let Some(s) = &self.hub.session { s.refresh(); } self.system.refresh(); }
    pub fn variant_picker(&mut self, ui: &mut Ui) { self.with_ctx(|c| c.variants(ui, false)); }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let full = ui.max_rect().expand2(vec2(18.0, 16.0));
        if let Some((t, tint)) = self.art(&ui.ctx().clone(), "sidebar") {
            let s = t.resolution_vec2();
            let k = (full.width() / s.x).max(full.height() / s.y);
            let uv = Rect::from_min_size(pos2(0.0, 0.0), vec2(full.width() / k / s.x, full.height() / k / s.y));
            ui.painter().image(t.id(), full, uv, tint);
        }
        // brand
        let top = ui.cursor().min.y;
        if let Some(t) = self.skin.image("logo").and_then(|f| self.images.get(ui.ctx(), &f)) { ui.add(egui::Image::new(&t).max_height(28.0)); } else {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            let b = Rect::from_min_size(r.min, Vec2::splat(28.0));
            w::gradient(ui.painter(), b, 8.0, p.a, p.b, w::DIAG);
            w::icon_at(ui.painter(), b.center(), "Equalizer", 17.0, p.on_accent);
            ui.painter().text(pos2(b.right() + 10.0, b.center().y), Align2::LEFT_CENTER, "AudioDeck", semi(15.0), p.text);
        }
        if self.dev.is_some() {
            let r = Rect::from_min_size(pos2(ui.max_rect().right() - 76.0, top), vec2(76.0, 30.0));
            let b = w::button_w(&mut ui.new_child(UiBuilder::new().max_rect(r).id_salt("edit")), &p, if self.edit.on { "Done" } else { "Edit" }, Some(if self.edit.on { "Check" } else { "PencilOutline" }), self.edit.on, Some(76.0));
            if b.on_hover_text(if self.edit.on { "Keep it like this" } else { "Arrange the side panel and pages of this device" }).clicked() { if self.edit.on { self.stop_edit() } else { self.start_edit() } }
        }
        ui.add_space(10.0);
        self.device_card(ui);
        ui.add_space(8.0);

        // the bottom left corner has its own room below the menu, which scrolls above it
        let corner = if self.edit.on { 0.0 } else { qr_size(ui, 2.0).1 };
        let menu = if self.edit.on { ui.available_height() } else { (full.bottom() - EDGE - corner - 10.0 - ui.cursor().top()).max(0.0) };
        ScrollArea::vertical().auto_shrink(false).max_height(menu).show(ui, |ui| self.side_list(ui));
        if !self.edit.on { self.web_corner(ui, Rect::from_min_max(pos2(full.left() + 18.0, full.bottom() - EDGE - corner), pos2(full.right() - 18.0, full.bottom() - EDGE))); }
    }

    /// AudioDeck's own page: a small, soft QR code for a phone, and beside it two quiet lines. Pointed at, the code shows large.
    fn web_corner(&self, ui: &mut Ui, room: Rect) {
        let p = &self.pal;
        let link = |ui: &mut Ui, to: String, text: &str, icon: &str, line: f32| {
            let g = ui.painter().layout_no_wrap(text.into(), body(12.0), Color32::PLACEHOLDER);
            let rect = Rect::from_min_size(pos2(room.left() + room.height() + 14.0, room.center().y - 24.0 + line * 24.0), vec2(g.size().x + 20.0, 24.0));
            let r = ui.interact(rect, ui.scope_id().with(text), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
            let c = if r.hovered() || r.has_focus() { p.text } else { p.text3 };
            w::icon_at(ui.painter(), pos2(rect.left() + 7.0, rect.center().y), icon, 14.0, c);
            ui.painter().galley(pos2(rect.left() + 20.0, rect.center().y - g.size().y / 2.0), g, c);
            if r.has_focus() { ui.painter().rect_stroke(rect.expand2(vec2(4.0, 0.0)), 4.0, Stroke::new(1.0, p.a), StrokeKind::Outside); }
            if r.clicked() { ui.ctx().open_url(OpenUrl::new_tab(to)); }
            r
        };
        let made = crate::credit::credit();
        let code = Rect::from_min_size(room.min, Vec2::splat(room.height()));
        qr(ui, code.min, 2.0, Color32::from_gray(if p.dark { 205 } else { 255 }));
        let r = ui.interact(code, ui.scope_id().with("qr"), Sense::hover());
        r.on_hover_ui(|ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(180.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(qr_size(ui, 4.0).1), Sense::hover());
                qr(ui, r.min, 4.0, Color32::WHITE);
                w::caption(ui, p, "Scan it with your phone");
            });
        });
        link(ui, made.coffee.clone(), "Buy me a coffee", "CoffeeOutline", 0.0).on_hover_text("Through PayPal, if you enjoy AudioDeck");
        link(ui, format!("{}#get", made.page), "Download", "Download", 1.0).on_hover_text("The newest version, on AudioDeck's web page");
    }

    fn device_card(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let devices = self.devices.clone();
        let mut pick = None;
        Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.stroke)).corner_radius(p.radius).inner_margin(14.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(d) = self.dev.clone() else {
                let text = if self.st.ready { "No sound device found" } else { "Looking for sound devices…" };
                w::label(ui, text, semi(14.0), p.text);
                return;
            };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
            self.with_ctx(|c| c.device_art(ui, r));
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Change the picture"));
            let hot = resp.hovered() || resp.has_focus();
            if self.edit.on || hot {
                ui.painter().rect_stroke(r, p.radius, Stroke::new(1.5, if hot { p.a } else { p.a.gamma_multiply(0.5) }), StrokeKind::Inside);
                let c = r.right_top() + vec2(-15.0, 15.0);
                ui.painter().circle_filled(c, 12.0, p.a);
                w::icon_at(ui.painter(), c, "ImagePlusOutline", 14.0, p.on_accent);
                if resp.on_hover_text("Use your own photo of this device. It stays on this computer unless you share the device's profile.").on_hover_cursor(CursorIcon::PointingHand).clicked() { self.pick_device_picture(); }
                if self.edit.on && self.device_picture().is_some() && w::button_w(ui, &p, "Original picture", Some("Undo"), false, Some(ui.available_width())).clicked() { self.set_pref(PICTURE, String::new()); }
            }
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let g = ui.painter().layout_job({ let mut j = text::LayoutJob::simple(d.title.clone(), semi(14.0), p.text, ui.available_width()); j.halign = Align::Center; j });
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
                ui.painter().galley(r.center_top(), g, p.text);
                let (t, c) = self.status_text();
                let g = ui.painter().layout(t.clone(), body(12.0), p.text2, ui.available_width() - 16.0);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, g.size().y), Sense::hover());
                ui.painter().circle_filled(pos2(r.left() + 4.0, r.top() + 8.0), 4.0, c);
                ui.painter().galley(pos2(r.left() + 14.0, r.top()), g, p.text2);
                resp.on_hover_text(t);
            });
            if self.edit.on && !d.preview {
                let b = w::button_w(ui, &p, "What is this device?", Some("HelpCircleOutline"), false, Some(ui.available_width()));
                if b.on_hover_text("Its name, type, sockets and screens").clicked() { self.page = "@setup".into(); }
            }
            // the profile's main switch, e.g. speakers / headphones
            let switch = self.nav.output_switch.clone().and_then(|k| Some((self.hub.defs.get(&k)?.options.clone()?, k)));
            if let Some((opts, k)) = switch {
                let now = self.hub.get(&k).map(Val::text);
                let segs: Vec<_> = opts.keys().map(|o| Seg { label: o, icon: None, on: now.as_deref() == Some(o) }).collect();
                if let Some(i) = w::segmented(ui, &p, ui.available_width(), &segs) { self.hub.write(&k, Val::Text(opts.get_index(i).unwrap().0.clone())); }
            }
            // first: whichever device sound plays on now
            let mut names: Vec<_> = std::iter::once(("Default device (what plays now)".to_string(), true)).chain(devices.iter().map(|d| (d.title.clone(), true))).collect();
            if d.preview { names.push((format!("{} (preview)", d.title), true)); }
            if names.len() > 2 {
                let cur = if d.preview { names.last().unwrap().0.clone() } else if self.set.follow { format!("Default · {}", d.title) } else { d.title.clone() };
                pick = w::dropdown(ui, "device", ui.available_width(), &cur, &names);
            }
        });
        match pick {
            Some(0) => { self.set.follow = true; self.save(); self.follow_default(); }
            Some(i) => if let Some(d) = devices.get(i - 1) { self.set.follow = false; self.save(); self.switch_to(d.clone()); },
            None => {}
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let own_page = !self.page.starts_with('@');
        if own_page && self.needs_access() {
            w::hero(ui, &p, |ui| {
                let hit = w::row(ui, &p, Some("ShieldKeyOutline"), "One permission is missing", Some("Linux keeps apps away from USB devices until you allow it. Do it once and these settings work."), 170.0, |ui| w::button(ui, &p, "Give permission", None, true).clicked());
                if hit { self.page = "@access".into(); }
            });
            ui.add_space(14.0);
        }
        if self.page == self.home() && let Some(x) = self.offered() {
            w::hero(ui, &p, |ui| {
                let about = format!("Adds what is special about your {}. From AudioDeck's shared library, {:.1} MB.", x.title, (x.size as f64 / 1e6).max(0.1));
                let busy = self.pages.busy;
                let hit = w::row(ui, &p, Some("Download"), "There is a profile for this device", Some(&about), 150.0, |ui| ui.add_enabled_ui(!busy, |ui| w::button(ui, &p, if busy { "Downloading…" } else { "Download" }, None, true).clicked()).inner);
                if hit { self.install_pack(x); }
            });
            ui.add_space(14.0);
        }
        let page = self.page.clone();
        match page.as_str() {
            "@sound" => self.page = self.home(), "@speakers" => self.speakers_page(ui), "@record" => self.page = crate::mixer::PAGE.into(), "@effects" => self.effects_page(ui), "@apps" => if self.dev.as_ref().is_some_and(|d| !d.preview) { self.page = crate::mixer::PAGE.into() } else { self.apps_page(ui) },
            "@mixer" => self.mixer_page(ui), "@devices" => self.devices_page(ui),
            "@access" => self.access_page(ui), "@teach" => self.teach_page(ui), "@setup" => self.setup_page(ui), "@settings" => self.settings_page(ui), "@tools" => self.tools_page(ui),
            id => if let Some(d) = self.panels.get(id).cloned() {
                if id != "@mixer" && self.needs_access() { ui.multiply_opacity(0.55); } // nothing here is known yet
                if let Some(i) = d.image.clone() { self.with_ctx(|c| c.banner(ui, &i)); }
                w::label(ui, &self.called(id, &d.title), semi(26.0), p.text);
                if let Some(s) = &d.subtitle { w::label(ui, s, body(13.5), p.text2); }
                self.blocks(ui, id);
            } else {
                w::label(ui, &format!("The page \"{id}\" can't be shown"), semi(22.0), p.text);
                w::label(ui, self.panel_errors.get(id).map_or("It doesn't exist in this device's profile.", |s| s), body(13.5), p.bad);
            }
        }
        if let Some(e) = self.panel_errors.get("app").cloned() { ui.add_space(12.0); w::label(ui, &e, body(12.5), p.bad); }
    }

    fn overlays(&mut self, ctx: &Context) {
        let p = self.pal.clone();
        if let Some((message, key)) = self.confirm.clone() {
            let r = Modal::new(Id::unique("confirm")).show(ctx, |ui| {
                ui.set_width(380.0);
                w::label(ui, "Are you sure?", semi(18.0), p.text);
                w::para(ui, &p, &message);
                ui.add_space(10.0);
                ui.horizontal(|ui| (w::button(ui, &p, "Yes, switch it on", None, true).clicked(), w::button(ui, &p, "Cancel", None, false).clicked())).inner
            });
            if r.inner.0 { self.hub.write(&key, Val::Bool(true)); }
            if r.inner.0 || r.inner.1 || r.should_close() { self.confirm = None; }
        }
        self.toasts.retain(|t| t.2.elapsed() < Duration::from_secs(7));
        if self.toasts.is_empty() { return; }
        ctx.request_repaint_after(Duration::from_millis(500));
        let mut close = None;
        Area::new(Id::unique("toasts")).anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -24.0)).order(Order::Foreground).show(ctx, |ui| {
            for (i, (t, bad, _)) in self.toasts.iter().enumerate() {
                let r = Frame::new().fill(p.card).stroke(Stroke::new(1.0, if *bad { p.bad } else { p.good })).corner_radius(p.radius).inner_margin(14.0).show(ui, |ui| {
                    ui.set_max_width(380.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        w::icon_at(ui.painter(), r.center(), if *bad { "AlertCircleOutline" } else { "CheckCircle" }, 18.0, if *bad { p.bad } else { p.good });
                        w::label(ui, t, body(13.0), p.text);
                    });
                }).response;
                if r.interact(Sense::click()).clicked() { close = Some(i); }
            }
        });
        if let Some(i) = close { self.toasts.remove(i); }
    }

    /// --screenshot: save what the window shows, then quit.
    fn screenshot(&mut self, ctx: &Context) {
        if self.args.screenshot.is_none() { return; }
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.started.elapsed() < Duration::from_millis(3500) { return; }
        self.started = Instant::now();
        let (file, c) = (self.args.screenshot.clone().unwrap(), ctx.clone());
        ctx.request_screenshot(move |img| {
            let data: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Err(e) = image::save_buffer(&file, &data, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ExtendedColorType::Rgba8) { eprintln!("{e}"); }
            c.send_viewport_cmd(ViewportCommand::Close);
            c.request_repaint();
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.pump();
        let p = self.pal.clone();
        Panel::left("side").exact_size(276.0).resizable(false).show_separator_line(false).frame(Frame::new().fill(p.rail).inner_margin(Margin::symmetric(18, 16))).show(ui, |ui| self.sidebar(ui));
        if self.edit.on && self.dev.is_some() {
            Panel::right("elements").exact_size(300.0).resizable(false).show_separator_line(false).frame(Frame::new().fill(p.rail).inner_margin(Margin::symmetric(14, 16))).show(ui, |ui| self.elements(ui));
        }
        CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| {
            if let Some((t, tint)) = self.art(&ui.ctx().clone(), "background") {
                let (r, s) = (ui.max_rect(), t.resolution_vec2());
                let k = (r.width() / s.x).max(r.height() / s.y);
                let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(r.width() / k / s.x, r.height() / k / s.y));
                ui.painter().image(t.id(), r, uv, tint.gamma_multiply(self.skin.background_opacity.unwrap_or(0.25)));
            }
            if self.edit.on { self.edit_bar(ui); }
            let view = ui.available_rect_before_wrap();
            ScrollArea::vertical().id_salt(&self.page).auto_shrink(false).show(ui, |ui| {
                self.edge_scroll(ui, view);
                Frame::new().inner_margin(Margin { left: 44, right: 44, top: 28, bottom: 44 }).show(ui, |ui| {
                    let width = ui.available_width().min(1120.0);
                    ui.set_width(width);
                    self.content(ui);
                });
            });
        });
        let ctx = ui.ctx().clone();
        if self.edit.on { self.finish_edit(&ctx); }
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true) || i.viewport().occluded == Some(true));
        self.system.rest(hidden);
        self.follow_network();
        if !hidden && self.meter.frame() { ctx.request_repaint_after(system::meter::redraw_after(std::mem::take(&mut self.moving), frame.info().cpu_usage)); }
        self.overlays(&ctx);
        self.screenshot(&ctx);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { if self.saved.is_some() { self.save_now(); } self.pages.teach.stop(); self.casts.close(); }
}

fn hardware_print() -> String {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let mut s = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
        let mut v: Vec<_> = std::fs::read_dir("/dev").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("hidraw"))
            .map(|e| format!("{:?}{:?}", e.file_name(), e.metadata().map(|m| (m.ctime(), m.mode())).ok())).collect();
        v.sort();
        s += &v.join(" ");
        s
    }
    #[cfg(windows)]
    { crate::hid::interfaces().join(" ") }
}

fn files_print(roots: &[PathBuf]) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(d: &std::path::Path, depth: u32, h: &mut std::collections::hash_map::DefaultHasher) {
        let mut v: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().collect();
        v.sort_by_key(|e| e.file_name());
        for e in v {
            if e.path().extension().is_some_and(|x| x == "tmp" || x == "installing") { continue; }
            e.file_name().hash(h);
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { if depth < 8 { walk(&e.path(), depth + 1, h) } } else { m.len().hash(h); m.modified().ok().hash(h); }
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in roots { walk(r, 0, &mut h); }
    h.finish()
}

impl App {
    /// While "Detect" searches, a device in use that turns up at a new address is followed there. Nothing searches otherwise.
    fn follow_network(&mut self) {
        self.finder.visible(self.set.visible && self.args.screenshot.is_none());
        if self.args.first {
            #[cfg(target_os = "linux")]
            if self.fx == Support::Yes {
                let fed: Vec<crate::net::Target> = self.set.streams.iter().filter(|t| t.used == crate::net::Use::Output && t.kind().fed()).cloned().collect();
                self.outputs.set(crate::net::pipewire_modules(&fed, false));
            }
            self.casts.follow(&self.set.streams);
        }
        // one that can't be reached may have moved: Google groups do that whenever another speaker leads them
        if self.casts.lost() && !self.finder.searching() && self.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(120)) {
            self.looked = Some(Instant::now());
            self.finder.detect(8);
        }
        let Some(left) = self.finder.tick() else { return };
        let mut changed = false;
        for f in self.finder.found() {
            let new = crate::net::Target::from_found(&f);
            if let Some(t) = self.set.streams.iter_mut().find(|t| t.key() == new.key()) && (t.ip != new.ip || t.port != new.port || t.info != new.info) {
                (t.ip, t.port, t.info) = (new.ip.clone(), new.port, new.info.clone());
                changed = true;
            }
            if f.kind != crate::net::Kind::Chromecast { continue; }
            let now = crate::net::Member::of(&f, &self.finder.zone(&f));
            for m in self.set.streams.iter_mut().flat_map(|t| &mut t.members).filter(|m| m.same(&now)) {
                let mut now = crate::net::Member { place: m.place.clone(), later: m.later, ..now.clone() };
                // who is in a Google group comes a moment after the group itself
                if now.inside.is_empty() { (now.inside, now.what) = (m.inside.clone(), if f.zone() { m.what.clone() } else { now.what }); }
                if *m != now { *m = now; changed = true; }
            }
        }
        if changed { self.save(); }
        self.ctx.request_repaint_after(left.min(Duration::from_millis(500)));
    }
}

/// How far the line with the coffee link stays from the window's bottom edge.
const EDGE: f32 = 12.0;
/// Of the QR code: one module, in whole screen pixels so that phones read it well, and all of it with its margin.
fn qr_size(ui: &Ui, dot: f32) -> (f32, f32) {
    let ppp = ui.ctx().pixels_per_point();
    let dot = (dot * ppp).round().max(2.0) / ppp;
    (dot, dot * (crate::credit::credit().qr.split(' ').count() as f32 + 8.0))
}
fn qr(ui: &Ui, at: Pos2, dot: f32, paper: Color32) {
    let ppp = ui.ctx().pixels_per_point();
    let (dot, size) = qr_size(ui, dot);
    let at = pos2((at.x * ppp).round() / ppp, (at.y * ppp).round() / ppp);
    ui.painter().rect_filled(Rect::from_min_size(at, Vec2::splat(size)), 6.0, paper);
    // one shape for all modules: hundreds of single ones would cost an older computer time in every frame
    let mut all = egui::Mesh::default();
    let code: Vec<u32> = crate::credit::credit().qr.split(' ').filter_map(|x| u32::from_str_radix(x, 16).ok()).collect();
    for (y, row) in code.iter().enumerate() {
        for x in (0..code.len()).filter(|x| row >> (code.len() - 1 - x) & 1 == 1) {
            all.add_colored_rect(Rect::from_min_size(at + (vec2(x as f32, y as f32) + Vec2::splat(4.0)) * dot, Vec2::splat(dot)), Color32::BLACK);
        }
    }
    ui.painter().add(all);
}
