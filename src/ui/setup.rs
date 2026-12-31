//! "What is this device?": its name, type, sockets and screens. They are saved in its profile, so it can be shared.

use super::pages::title;
use super::theme::{Look, body};
use super::widgets::{self as w, Seg};
use crate::app::App;
use crate::detect::{Device, Kind};
use crate::jacks;
use crate::packs;
use crate::profile::{Profile, SocketDef};
use eframe::egui::*;

#[derive(Clone, PartialEq)]
struct Answers { what: usize, mic_off: bool, sockets: Vec<SocketDef>, brand: String, model: String }

pub struct Draft { key: String, now: Answers, saved: Answers, pick: Option<usize> }

const WHAT: [(Kind, &str, &str); 5] = [
    (Kind::Usb, "ExpansionCardVariant", "Sound card or amplifier"), (Kind::Headset, "Headset", "Headset"), (Kind::Headphones, "Headphones", "Headphones"),
    (Kind::Earphones, "EarbudsOutline", "Earphones"), (Kind::Microphone, "Webcam", "Microphone or camera"),
];
/// name, colour, output, kind (`jacks::KINDS`), channel. Ready to add in Edit mode; each can be changed after.
pub const COMMON: [(&str, &str, bool, &str, &str); 34] = [
    // jacks
    ("Headphones", "", true, "", ""), ("Headphones 6.35 mm", "", true, "6.35", ""), ("Balanced headphones 4.4 mm", "", true, "4.4", ""), ("Balanced headphones 2.5 mm", "", true, "2.5", ""),
    ("Microphone", "pink", false, "", ""), ("Headset", "", true, "", ""), ("Instrument in", "", false, "6.35", "mono"),
    ("Speakers", "green", true, "", ""), ("Rear speakers", "black", true, "", ""), ("Centre and subwoofer", "orange", true, "", ""), ("Side speakers", "grey", true, "", ""), ("Line in", "blue", false, "", ""),
    // RCA
    ("Line out left", "white", true, "rca", "left"), ("Line out right", "red", true, "rca", "right"), ("Line in left", "white", false, "rca", "left"), ("Line in right", "red", false, "rca", "right"), ("Subwoofer out", "purple", true, "rca", "mono"),
    // speaker wire
    ("Speaker post", "red", true, "post", ""), ("Speaker clip", "red", true, "clip", ""), ("Speakon out", "", true, "speakon", ""), ("Screw terminals", "green", true, "euro", ""),
    // studio
    ("XLR in", "", false, "xlr", "mono"), ("XLR out", "", true, "xlr", "mono"), ("Combo in", "", false, "combo", "mono"), ("Headphones XLR 4 pins", "", true, "xlr4", ""), ("Mini XLR in", "", false, "mini-xlr", "mono"),
    // digital
    ("Optical out", "", true, "optical", ""), ("Optical in", "", false, "optical", ""), ("Optical and 3.5 mm out", "", true, "mini-optical", ""), ("Coaxial out", "orange", true, "coax", ""), ("Word clock (BNC)", "", false, "bnc", ""),
    ("HDMI", "", true, "hdmi", ""), ("USB-C", "", true, "usb", ""), ("MIDI in", "", false, "din", ""),
];
pub const PLACES: [(&str, &str); 4] = [("", "Not set"), ("front", "Front"), ("back", "Back"), ("side", "Side")];

/// The owner's own profile of this device, which can be changed. A general template for a chip doesn't count.
fn own(d: &Device) -> Option<&Profile> { d.profile.as_deref().filter(|p| !p.is_template()) }

impl App {
    /// Answers go into a profile that can be shared when the device can be recognised anywhere and the profile is the user's own. Otherwise AudioDeck only remembers them here.
    fn can_write(&self) -> bool { self.dev.as_ref().is_some_and(|d| !d.preview && (d.hid.is_some() || d.chip.is_some()) && own(d).is_none_or(|p| p.source == "user")) }

    fn answers(&self, d: &Device) -> Answers {
        let told = d.about.as_ref();
        let (brand, model) = if !self.can_write() { (String::new(), d.title.clone()) } else { own(d).map(|x| (x.vendor.clone(), x.model.clone())).unwrap_or_else(|| match d.chip.as_ref().and_then(|c| c.vendor.clone().zip(c.codec.clone())) {
            Some(x) => x,
            // the maker from the USB vendor id; the name is never cut at a space ("Sound Blaster X7" is one model)
            None => d.guess_brand(),
        }) };
        Answers {
            what: WHAT.iter().position(|w| w.0.type_name() == d.kind.type_name()).unwrap_or(0),
            mic_off: d.kind != Kind::Headset || d.wear().contains(&"over-ear"),
            sockets: told.and_then(|a| a.sockets.clone()).or_else(|| own(d).and_then(|p| p.sockets.clone())).unwrap_or_else(|| self.jacks_of(d).iter().map(jacks::Jack::define).collect()), brand, model,
        }
    }

    pub fn setup_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, "What is this device?", &d.title);
        ui.add_space(14.0);
        self.screens(ui, &d);
        self.device_answers(ui, d);
    }

    /// Faders, knobs or sliders.
    pub fn look_tiles(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for l in Look::ALL { if w::picture_tile(ui, &p, l.name(), p.look == l, |ui, r| w::look_sample(ui, &p, r, l)).clicked() { self.pick_look(l); } }
        });
        w::separator(ui, &p);
        // on and off: one look everywhere, like the levels
        let segs = [Seg { label: "Switch", icon: Some("ToggleSwitch"), on: !p.tick }, Seg { label: "Tick box", icon: Some("CheckboxMarked"), on: p.tick }];
        let width = w::segmented_width(ui, &segs).min(ui.available_width());
        if let Some(i) = w::row(ui, &p, Some("ToggleSwitch"), "On and off", Some("How every on/off setting looks. Edit can change one item."), width, |ui| w::segmented(ui, &p, width, &segs)) { self.pick_tick(i == 1); }
        w::separator(ui, &p);
        let sizes = [("Normal", 1.0), ("Large", 1.15), ("Larger", 1.3), ("Largest", 1.5)];
        let segs = sizes.map(|s| Seg { label: s.0, icon: None, on: (self.set.size - s.1).abs() < 0.01 });
        let width = w::segmented_width(ui, &segs).min(ui.available_width());
        if let Some(i) = w::row(ui, &p, Some("FormatSize"), "Size", Some("Of everything: text, controls and pictures"), width, |ui| w::segmented(ui, &p, width, &segs)) { self.pick_size(sizes[i].1); }
    }

    /// The screens on a graphics card: their names, and which ones to offer.
    fn screens(&mut self, ui: &mut Ui, d: &Device) {
        let p = self.pal.clone();
        let names = self.screens_of(d);
        if names.is_empty() { return; }
        let jacks: Vec<_> = self.jacks_of(d).into_iter().filter(|j| j.digital).collect();
        w::section(ui, &p, "Your screens", Some("Give each monitor or TV a name you know, and switch off the ones without speakers."));
        w::card(ui, &p, |ui| {
            for (i, name) in names.iter().enumerate() {
                if i > 0 { w::separator(ui, &p); }
                let key = App::screen_key(d, i);
                let id = Id::unique(("screen name", &key));
                let mut text: String = ui.data(|x| x.get_temp(id)).unwrap_or_else(|| name.clone());
                let mut on = !self.screen_hidden(d, i);
                let there = jacks.get(i).is_none_or(|j| j.plugged != Some(false));
                let title = if name.is_empty() { format!("Screen {}", i + 1) } else { name.clone() };
                let done = w::row(ui, &p, Some("Television"), &title, Some(if there { "Connected" } else { "Nothing connected" }), 330.0, |ui| {
                    w::switch(ui, &p, &mut on, &format!("Offer {title}"));
                    ui.add_space(10.0);
                    let r = ui.add(TextEdit::singleline(&mut text).hint_text("Its name, e.g. Left screen").char_limit(40).desired_width(240.0).margin(Margin::symmetric(10, 8)));
                    if r.changed() { ui.data_mut(|x| x.insert_temp(id, text.clone())); }
                    r.lost_focus()
                });
                if on == self.screen_hidden(d, i) { self.set.prefs.insert(format!("{key}:off"), if on { "" } else { "1" }.into()); self.save(); }
                if done {
                    ui.data_mut(|x| x.remove_temp::<String>(id));
                    if text.trim() != name { self.set.prefs.insert(key, text.trim().into()); self.save(); self.name_screens(); self.open(d.clone(), false); }
                }
            }
        });
    }

    fn device_answers(&mut self, ui: &mut Ui, d: Device) {
        let p = self.pal.clone();
        // until something is changed it follows what the computer finds, which can come in a little later
        if self.pages.setup.as_ref().is_none_or(|x| x.key != d.key || (x.now == x.saved && x.pick.is_none())) { let a = self.answers(&d); self.pages.setup = Some(Draft { key: d.key.clone(), now: a.clone(), saved: a, pick: None }); }
        let mut t = self.pages.setup.take().unwrap();
        let told = own(&d).filter(|x| !x.kind.is_empty() || !x.wear.is_empty() || x.sockets.is_some());
        let (write, screen) = (self.can_write(), d.kind == Kind::Hdmi);
        let source = if d.about.is_some() { "This is what you said. Change anything you like." } else if told.is_some() { "This comes from the device's profile. Change anything you like." } else { "This is AudioDeck's guess. Change whatever isn't right." };

        if !screen {
        w::section(ui, &p, "What is it?", Some(source));
        w::card(ui, &p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (i, (_, icon, name)) in WHAT.iter().enumerate() { if w::tile(ui, &p, icon, name, t.now.what == i).clicked() { t.now.what = i; } }
            });
            if WHAT[t.now.what].0 == Kind::Headset {
                ui.add_space(6.0);
                w::row(ui, &p, Some("MicrophoneOff"), "The microphone comes off", Some("Without it, it's a pair of over-ear headphones"), 70.0, |ui| w::switch(ui, &p, &mut t.now.mic_off, "The microphone comes off"));
            }
        });

        w::section(ui, &p, "Sockets", None);
        w::card(ui, &p, |ui| {
            let n = t.now.sockets.len();
            w::para(ui, &p, &if n == 0 { "No sockets yet. Add them in Edit mode, on Speakers or Recording.".to_string() } else { format!("{n} socket{}. Add, change and arrange them in Edit mode, on Speakers and Recording.", if n == 1 { "" } else { "s" }) });
        });
        }

        if !write {
            w::section(ui, &p, "Its name", Some("What you want to call it."));
            w::card(ui, &p, |ui| w::row(ui, &p, None, "Name", None, 340.0, |ui| ui.add(TextEdit::singleline(&mut t.now.model).char_limit(60).desired_width(320.0).margin(Margin::symmetric(10, 8)))));
        } else if own(&d).is_none() {
            w::section(ui, &p, "Its name", Some("As on the box, so others with the same device can find it if you share it."));
            w::card(ui, &p, |ui| for (l, v) in [("Brand", &mut t.now.brand), ("Model", &mut t.now.model)] {
                w::row(ui, &p, None, l, None, 340.0, |ui| ui.add(TextEdit::singleline(v).desired_width(320.0).margin(Margin::symmetric(10, 8))));
            });
        }
        ui.add_space(10.0);
        let changed = t.now != t.saved;
        let named = t.now.sockets.iter().all(|s| !s.name.trim().is_empty()) && !t.now.model.trim().is_empty();
        let (save, undo, guess) = ui.horizontal(|ui| (
            ui.add_enabled_ui(changed && named, |ui| w::button(ui, &p, "Save", Some("Check"), true).clicked()).inner,
            changed && w::button(ui, &p, "Undo changes", Some("Undo"), false).clicked(),
            (d.about.is_some() || (write && told.is_some())) && w::button(ui, &p, if write || told.is_none() { "Use AudioDeck's guess" } else { "As the profile says" }, Some("AutoFix"), false).clicked(),
        )).inner;
        if !named { w::label(ui, "Every socket and the device need a name.", body(12.5), p.bad); }
        if undo { t.now = t.saved.clone(); t.pick = None; }
        if guess && !write { self.set_pref("about", String::new()); self.pages.setup = None; self.rescan(); return; }
        if guess && let Some(x) = told { match packs::guess_again(x) { Ok(()) => { self.pages.setup = None; self.rescan(); } Err(e) => self.toast(e, true) } return; }
        let save = save.then(|| t.now.clone());
        self.pages.setup = Some(t);
        if let Some(a) = save {
            match self.save_answers(&d, &a) { Ok(()) => { self.pages.setup = None; self.rescan(); self.toast("Saved", false); } Err(e) => self.toast(e, true) }
        }
    }

    /// The device's sockets as its hardware file has them (or AudioDeck's guess).
    pub fn socket_defs(&self, d: &Device) -> Vec<SocketDef> { self.answers(d).sockets }
    /// Changes the device's sockets in its hardware file, from Edit mode. Everything else stays as it is.
    pub fn set_sockets(&mut self, sockets: Vec<SocketDef>) {
        let Some(d) = self.dev.clone() else { return };
        let mut a = self.answers(&d);
        if a.sockets == sockets { return; }
        a.sockets = sockets;
        match self.save_answers(&d, &a) { Ok(()) => { self.pages.setup = None; self.rescan(); } Err(e) => self.toast(e, true) }
    }

    fn save_answers(&mut self, d: &Device, a: &Answers) -> Result<(), String> {
        let kind = WHAT[a.what].0;
        let wear: Vec<&str> = if kind == Kind::Headset { if a.mic_off { vec!["headset", "over-ear"] } else { vec!["headset"] } } else if kind.type_name() == d.kind.type_name() { d.wear() } else { kind.wear().to_vec() };
        if !self.can_write() {
            let about = crate::detect::About { kind: if d.kind == Kind::Hdmi { String::new() } else { kind.type_name().into() }, wear: if d.kind == Kind::Hdmi { vec![] } else { wear.iter().map(|x| x.to_string()).collect() },
                sockets: (d.kind != Kind::Hdmi && (d.sockets().is_some() || a.sockets != self.answers(d).sockets)).then(|| a.sockets.clone()), name: a.model.trim().into() };
            self.set_pref("about", serde_json::to_string(&about).map_err(|e| e.to_string())?);
            return Ok(());
        }
        if let Some(x) = own(d) { return packs::describe(x, kind.type_name(), &wear, Some(&a.sockets)); }
        let id = packs::create(d, &a.brand, &a.model, kind.type_name(), &wear, Some(a.sockets.clone()))?;
        self.keep_prefs(&d.key, &id);
        Ok(())
    }
}
