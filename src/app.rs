//! The window: state, navigation and the glue between devices, the sound server and the pages.

use crate::detect::{self, Device, Kind};
use crate::effects::{Chains, Effects, Support};
use crate::jacks::Jack;
use crate::profile::{self, Library, Profile, Variant};
use crate::session::{Event, Session, Status, Val};
use crate::system::{self, Card, Dir, Endpoint, System};
use crate::ui::panels::*;
use crate::ui::phones::Phones;
use crate::ui::theme::{self, Images, Palette, Skin, body, semi};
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
    pub last_device: Option<String>,
    pub index_url: String,
    /// "profile id:key" → value, e.g. headphone type.
    pub prefs: BTreeMap<String, String>,
    pub variants: BTreeMap<String, String>,
    pub advanced: bool,
    pub check_community: bool,
    /// Volume sliders go up to 150 %.
    pub loud: bool,
    pub effects: Chains,
    pub my_presets: Vec<(String, [f32; 10])>,
}
impl Default for Settings {
    fn default() -> Self { Settings { skin: "studio-light".into(), last_device: None, index_url: String::new(), prefs: BTreeMap::new(), variants: BTreeMap::new(), advanced: false, check_community: true, loud: false, effects: Chains::new(), my_presets: vec![] } }
}
fn settings_file() -> PathBuf { profile::data_dir().join("settings.json") }

#[derive(Default, Clone)]
pub struct Args { pub device: Option<String>, pub skin: Option<String>, pub page: Option<String>, pub preview: Vec<(String, Val)>, pub screenshot: Option<PathBuf>, pub size: Option<[f32; 2]> }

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
    nav: AppNav,
    presets: Vec<EqPreset>,
    pub page: String,
    pub skins: Vec<Skin>,
    pub skin: Skin,
    pub pal: Palette,
    pub images: Images,
    pub system: System,
    pub st: system::State,
    pub effects: Effects,
    pub fx: Support,
    sent: Option<(Vec<(String, String)>, Chains)>,
    jobs: (Sender<Job>, Receiver<Job>),
    toasts: Vec<(String, bool, Instant)>,
    confirm: Option<(String, String)>,
    pub speaker: Option<Spk>,
    /// What the driver reports about this device's sockets.
    jacks: Option<Vec<Jack>>,
    pub pages: crate::ui::pages::PageState,
    started: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, args: Args) -> App {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        let set: Settings = profile::load_json(&settings_file()).unwrap_or_default();
        let wake = |c: &Context| { let c = c.clone(); move || c.request_repaint() };
        let pal = Palette::new(&Skin::default());
        let mut app = App {
            system: System::start(wake(&ctx)), effects: Effects::start(wake(&ctx)), fx: crate::effects::support(), st: Default::default(), sent: None,
            set, saved: None, lib: Library::default(), devices: vec![], dev: None, status: Status::Connecting, hub: Hub::default(), panels: IndexMap::new(), panel_errors: IndexMap::new(), nav: AppNav::default(), presets: vec![],
            page: args.page.clone().unwrap_or_default(), skins: vec![], skin: Skin::default(), pal, images: Images::default(), jobs: channel(), toasts: vec![], confirm: None, speaker: None, jacks: None, pages: Default::default(), started: Instant::now(), args, ctx,
        };
        app.rescan();
        app.watch();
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
            let look = || (hardware_print(), files_print(&roots));
            let mut last = look();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let now = look();
                if now == last { continue; }
                if tx.send(Box::new(|a: &mut App| { a.images.forget_changed(); a.rescan() })).is_err() { return; }
                ctx.request_repaint();
                last = now;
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
        self.lib = Library::load(profile::bundled_root());
        self.skins = theme::discover(&self.lib.roots);
        self.use_skin();
        #[cfg(target_os = "linux")]
        { self.devices = detect::scan(&self.lib); self.devices.extend(detect::from_cards(&self.st.cards)); }
        #[cfg(windows)]
        { self.devices = detect::scan_from(&self.lib, &self.st.cards); }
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
            None => { self.dev = None; self.hub = Hub::default(); self.load_pages(); }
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
        if let Some((v, p)) = d.alsa_card.and_then(|c| crate::mixer::for_card(c, d.kind == Kind::Hdmi)) { defs.extend(v); mixer = Some(p); }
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
        self.dev = Some(d);
        self.load_pages();
        if let Some(m) = mixer { self.panels.insert("@mixer".into(), m); }
        if navigate || !self.page_exists() { self.page = self.home(); }
    }

    fn page_exists(&self) -> bool {
        match self.page.as_str() { "" => false, "@sound" | "@speakers" => self.dev.as_ref().is_some_and(|d| !d.preview), "@mixer" => self.panels.contains_key("@mixer"), x => x.starts_with('@') || self.panels.contains_key(x) || self.panel_errors.contains_key(x) }
    }
    pub fn home(&self) -> String {
        if let Some(p) = self.nav.navigation.iter().find_map(|n| n.panel.clone()) { return p; }
        if self.dev.is_some() { "@sound".into() } else { "@devices".into() }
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
        self.pal.apply(&self.ctx);
    }
    pub fn pick_skin(&mut self, id: &str) { self.args.skin = None; self.set.skin = id.into(); self.use_skin(); self.save(); }

    /// Choices about one device, stored under its profile or, without one, under the device itself.
    fn pref_key(&self, key: &str) -> Option<String> {
        let own = self.profile().filter(|p| !p.is_template()).map(|p| p.id.clone());
        Some(format!("{}:{key}", own.or_else(|| self.dev.as_ref().map(|d| d.key.clone()))?))
    }
    pub fn pref(&self, key: &str) -> Option<&String> { self.set.prefs.get(&self.pref_key(key)?) }
    pub fn set_pref(&mut self, key: &str, v: String) { if let Some(k) = self.pref_key(key) { self.set.prefs.insert(k, v); self.save(); } }

    /// What the listener wears, as chosen on the page; a headset is drawn as one until told otherwise.
    pub fn phones(&self) -> Phones {
        let chosen = self.pref("headphoneType").and_then(|v| Phones::ALL.into_iter().find(|k| k.id() == v));
        chosen.unwrap_or(if self.dev.as_ref().is_some_and(|d| d.kind == Kind::Headset) { Phones::Headset } else { Phones::OverEar })
    }
    pub fn phones_picture(&self) -> Option<PathBuf> { self.pref(self.phones().picture_key()).map(PathBuf::from).filter(|p| p.is_file()) }
    pub fn pick_phones_picture(&mut self, k: Phones) {
        self.spawn(|| rfd::FileDialog::new().set_title("A picture of your headphones").add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).pick_file(), move |a, f| {
            if let Some(f) = f { a.set_pref(k.picture_key(), f.to_string_lossy().into_owned()); }
        });
    }
    pub fn variant<'a>(&self, p: &'a Profile) -> Option<&'a Variant> { p.variants.iter().find(|v| self.set.variants.get(&p.id) == Some(&v.id)).or(p.variants.first()) }

    /// True when Linux keeps AudioDeck away from this device's settings.
    pub fn needs_access(&self) -> bool {
        self.dev.as_ref().is_some_and(|d| !d.preview && cfg!(target_os = "linux") && d.profile.as_ref().is_some_and(|p| p.uses("hid"))) && matches!(&self.status, Status::Problem(e) if e.to_lowercase().contains("permission"))
    }

    /// Sockets of a device: from the driver when it has sensors, else from the sound server.
    pub fn jacks_of(&self, d: &Device) -> Vec<Jack> {
        self.jacks.clone().filter(|j| !j.is_empty()).or_else(|| self.card_of(d).map(|c| c.jacks.clone())).unwrap_or_default()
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
        if st != self.st {
            let ids = |s: &system::State| s.cards.iter().map(|c| (c.id.clone(), c.alsa)).collect::<Vec<_>>();
            let rescan = st.ready != self.st.ready || ids(&st) != ids(&self.st);
            let mine = |s: &system::State| self.dev.as_ref().and_then(|d| s.cards.iter().find(|c| !d.card.is_empty() && c.id == d.card)).map(|c| c.jacks.clone());
            let (old, new) = (mine(&self.st), mine(&st));
            self.st = st;
            if cfg!(windows) && let (Some(a), Some(b)) = (old, new) { self.plug_news(&a, &b); }
            if rescan { self.rescan(); }
        }
        while let Some(e) = self.system.error() { self.toast(e, true); }
        while let Ok(e) = self.effects.errors.try_recv() { self.toast(e, true); }
        let events: Vec<_> = self.hub.session.as_ref().map(|s| s.events.try_iter().collect()).unwrap_or_default();
        for e in events {
            match e {
                Event::Status(s) => self.status = s,
                Event::Value(k, v) => if !self.args.preview.iter().any(|x| x.0 == k) { self.hub.load(k, v) },
                Event::Db(k, v) => { self.hub.db.insert(k, v); }
                Event::Missing(k) => { self.hub.missing.insert(k); }
                Event::Failed(e) => self.toast(e, true),
                Event::Jacks(j) => { if let Some(old) = self.jacks.take() { self.plug_news(&old, &j); } self.jacks = Some(j); }
            }
        }
        // keep the running effects in step with the settings and the devices that are there
        if self.fx == Support::Yes && self.st.ready && self.st.error.is_none() && self.args.screenshot.is_none() {
            let job = (self.st.endpoints.iter().map(|e| (e.id.clone(), e.layout.clone())).collect::<Vec<_>>(), self.set.effects.clone());
            if self.sent.as_ref() != Some(&job) { self.effects.set(self.st.endpoints.clone(), self.set.effects.clone()); self.sent = Some(job); }
        }
        if self.saved.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) { self.save_now(); }
        else if self.saved.is_some() { self.ctx.request_repaint_after(Duration::from_millis(200)); }
    }

    // ---------------------------------------------------------------- drawing
    pub fn status_text(&self) -> (String, Color32) {
        match &self.status {
            Status::Preview => ("Preview — not connected".into(), self.pal.text3),
            _ if self.needs_access() => ("Needs your permission".into(), self.pal.a),
            Status::Problem(e) => (e.clone(), self.pal.bad),
            Status::Connecting => ("Connecting…".into(), self.pal.text3),
            Status::Ready => ("Connected".into(), self.pal.good),
        }
    }

    /// Hands the parts a profile page needs to `f`, then does what the page asked for.
    fn with_ctx<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let pal = self.pal.clone();
        let profile = self.profile();
        let variant = profile.as_ref().and_then(|p| self.variant(p)).cloned();
        let (title, icon) = self.dev.as_ref().map_or(("No device".into(), "Speaker"), |d| (d.title.clone(), d.kind.icon()));
        let status = self.status_text();
        let (phones, headphone_picture, testing) = (self.phones(), self.phones_picture(), self.testing_side());
        let mut go = vec![];
        let r = f(&mut Ctx { p: &pal, hub: &mut self.hub, images: &mut self.images, profile: profile.as_deref(), variant: variant.as_ref(), panels: &self.panels, presets: &self.presets, device_title: &title, device_icon: icon,
            status: (&status.0, status.1), phones, testing, headphone_picture, speaker: &mut self.speaker, go: &mut go });
        for g in go {
            match g {
                Go::Page(p) => self.page = p,
                Go::Variant(v) => if let Some(p) = &profile { self.set.variants.insert(p.id.clone(), v); self.save(); },
                Go::Action(a) => match a.as_str() { "refresh" => self.refresh(), "open-profiles" => self.page = "@devices".into(), "reload-ui" => self.rescan(), _ => {} },
                Go::Confirm { message, key } => self.confirm = Some((message, key)),
                Go::Pref(k, v) => self.set_pref(&k, v),
                Go::HeadphoneDrawing(k) => self.set_pref(k.picture_key(), String::new()),
                Go::HeadphonePicture(k) => self.pick_phones_picture(k),
                Go::TestSide(side) => self.test_side(side),
            }
        }
        r
    }
    pub fn refresh(&mut self) { if let Some(s) = &self.hub.session { s.refresh(); } self.system.refresh(); }
    pub fn variant_picker(&mut self, ui: &mut Ui) { self.with_ctx(|c| c.variants(ui, false)); }
    pub fn has_speakers_page(&self) -> bool { self.panels.values().any(|p| p.sections.iter().any(|s| s.controls.iter().any(|c| c.kind == "speakers"))) }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let full = ui.max_rect().expand2(vec2(18.0, 16.0));
        if let Some(t) = self.skin.image("sidebar").and_then(|f| self.images.get(ui.ctx(), &f)) {
            let s = t.resolution_vec2();
            let k = (full.width() / s.x).max(full.height() / s.y);
            let uv = Rect::from_min_size(pos2(0.0, 0.0), vec2(full.width() / k / s.x, full.height() / k / s.y));
            ui.painter().image(t.id(), full, uv, Color32::WHITE);
        }
        // brand
        if let Some(t) = self.skin.image("logo").and_then(|f| self.images.get(ui.ctx(), &f)) { ui.add(egui::Image::new(&t).max_height(28.0)); } else {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            let b = Rect::from_min_size(r.min, Vec2::splat(28.0));
            w::gradient(ui.painter(), b, 8.0, p.a, p.b, w::DIAG);
            w::icon_at(ui.painter(), b.center(), "Equalizer", 17.0, p.on_accent);
            ui.painter().text(pos2(b.right() + 10.0, b.center().y), Align2::LEFT_CENTER, "AudioDeck", semi(15.0), p.text);
        }
        ui.add_space(10.0);
        self.device_card(ui);
        ui.add_space(8.0);

        let mut items: Vec<(Option<String>, String, String, Option<String>)> = vec![]; // header | id, title, icon
        let head = |v: &mut Vec<_>, h: &str| v.push((Some(h.to_string()), String::new(), String::new(), None));
        let item = |v: &mut Vec<_>, id: &str, t: &str, i: &str| v.push((None, id.to_string(), t.to_string(), Some(i.to_string())));
        for n in &self.nav.navigation {
            if let Some(h) = &n.header { head(&mut items, h); }
            if let Some(id) = &n.panel { let d = self.panels.get(id); item(&mut items, id, d.map_or(id, |d| &d.title), d.and_then(|d| d.icon.as_deref()).unwrap_or("ChevronRight")); }
        }
        if let Some(d) = self.dev.as_ref().filter(|d| !d.preview) {
            head(&mut items, "Sound device");
            item(&mut items, "@sound", "Volume & setup", "VolumeHigh");
            let out = self.endpoints_of(d).iter().any(|e| e.dir == Dir::Out);
            if out || !self.jacks_of(d).is_empty() { item(&mut items, "@speakers", match (out, d.kind) { (false, _) => "Sockets", (_, Kind::Headset) => "Headphones & sockets", _ => "Speakers & sockets" }, match (out, d.kind) { (false, _) => "AudioInputStereoMinijack", (_, Kind::Headset) => "Headphones", _ => "SurroundSound" }); }
            if !self.endpoints_of(d).is_empty() { item(&mut items, "@effects", if self.panels.contains_key("equalizer") { "Extra equalizer" } else { "Equalizer & effects" }, "Equalizer"); }
            if self.panels.contains_key("@mixer") { item(&mut items, "@mixer", "Hardware mixer", "TuneVertical"); }
            if d.hid.is_some() && d.profile.as_ref().is_some_and(|p| p.uses("hid")) && cfg!(target_os = "linux") && self.needs_access() { item(&mut items, "@access", "Device access", "ShieldKeyOutline"); }
        }
        head(&mut items, "This computer");
        item(&mut items, "@apps", "Apps & default device", "Apps");
        item(&mut items, "@devices", "My devices", "SpeakerMultiple");
        item(&mut items, "@teach", "Teach a device", "SchoolOutline");
        item(&mut items, "@settings", "Settings", "CogOutline");
        if self.set.advanced { item(&mut items, "@tools", "Developer tools", "Radar"); }

        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, (h, id, title, icon)) in items.into_iter().enumerate() {
                if let Some(h) = h { ui.add_space(if i == 0 { 0.0 } else { 12.0 }); ui.horizontal(|ui| { ui.add_space(6.0); w::overline(ui, &p, &h); }); ui.add_space(3.0); continue; }
                let on = self.page == id;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &title));
                let rad = p.radius * 0.66;
                if on { ui.painter().rect_filled(r, rad, p.selected); } else if resp.hovered() { ui.painter().rect_filled(r, rad, p.hover); }
                if resp.has_focus() { ui.painter().rect_stroke(r, rad, Stroke::new(1.5, p.a), StrokeKind::Inside); }
                w::icon_at(ui.painter(), pos2(r.left() + 22.0, r.center().y), icon.as_deref().unwrap_or(""), 19.0, if on { p.a } else { p.text2 });
                ui.painter().text(pos2(r.left() + 43.0, r.center().y), Align2::LEFT_CENTER, &title, if on { semi(13.5) } else { body(13.5) }, p.text);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { self.page = id; }
            }
        });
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
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
            self.with_ctx(|c| c.device_art(ui, r));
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
            // the profile's main switch, e.g. speakers / headphones
            let switch = self.nav.output_switch.clone().and_then(|k| Some((self.hub.defs.get(&k)?.options.clone()?, k)));
            if let Some((opts, k)) = switch {
                let now = self.hub.get(&k).map(Val::text);
                let segs: Vec<_> = opts.keys().map(|o| Seg { label: o, icon: None, on: now.as_deref() == Some(o) }).collect();
                if let Some(i) = w::segmented(ui, &p, ui.available_width(), &segs) { self.hub.write(&k, Val::Text(opts.get_index(i).unwrap().0.clone())); }
            }
            let mut names: Vec<_> = devices.iter().map(|d| (d.title.clone(), true)).collect();
            if d.preview { names.push((format!("{} (preview)", d.title), true)); }
            if names.len() > 1 {
                let cur = if d.preview { names.last().unwrap().0.clone() } else { d.title.clone() };
                pick = w::dropdown(ui, "device", ui.available_width(), &cur, &names);
            }
        });
        if let Some(d) = pick.and_then(|i| devices.get(i)) { self.open(d.clone(), true); }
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
        let page = self.page.clone();
        match page.as_str() {
            "@sound" => self.sound_page(ui), "@speakers" => self.speakers_page(ui), "@effects" => self.effects_page(ui), "@apps" => self.apps_page(ui), "@devices" => self.devices_page(ui),
            "@access" => self.access_page(ui), "@teach" => self.teach_page(ui), "@settings" => self.settings_page(ui), "@tools" => self.tools_page(ui),
            id => if let Some(d) = self.panels.get(id).cloned() {
                if id != "@mixer" && self.needs_access() { ui.multiply_opacity(0.55); } // nothing here is known yet
                self.with_ctx(|c| c.panel(ui, &d));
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
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.pump();
        let p = self.pal.clone();
        Panel::left("side").exact_size(276.0).resizable(false).show_separator_line(false).frame(Frame::new().fill(p.rail).inner_margin(Margin::symmetric(18, 16))).show(ui, |ui| self.sidebar(ui));
        CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| {
            if let Some(t) = self.skin.image("background").and_then(|f| self.images.get(ui.ctx(), &f)) {
                let (r, s) = (ui.max_rect(), t.resolution_vec2());
                let k = (r.width() / s.x).max(r.height() / s.y);
                let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(r.width() / k / s.x, r.height() / k / s.y));
                ui.painter().image(t.id(), r, uv, Color32::WHITE.gamma_multiply(self.skin.background_opacity.unwrap_or(0.25)));
            }
            ScrollArea::vertical().id_salt(&self.page).auto_shrink(false).show(ui, |ui| {
                Frame::new().inner_margin(Margin { left: 44, right: 44, top: 28, bottom: 44 }).show(ui, |ui| {
                    let width = ui.available_width().min(1120.0);
                    ui.set_width(width);
                    self.content(ui);
                });
            });
        });
        let ctx = ui.ctx().clone();
        self.overlays(&ctx);
        self.screenshot(&ctx);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { if self.saved.is_some() { self.save_now(); } self.pages.teach.stop(); }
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
