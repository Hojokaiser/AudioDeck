//! "Teach a device": records what the maker's app sends and turns it into a profile anyone can use.

use super::pages::title;
use super::theme::{body, semi};
use super::widgets as w;
use super::widgets::Seg;
use crate::app::App;
use crate::detect::Device;
use crate::learn::Learned;
use crate::packs;
use crate::profile::Profile;
use eframe::egui::*;

#[derive(Default)]
pub struct Teach {
    step: usize, device: Option<String>, brand: String, model: String, what: usize, profile: Option<String>,
    name: String, kind: usize, found: Vec<Learned>, pick: usize, names: Vec<String>, busy: bool,
    recorder: Option<crate::learn::Recorder>,
    since: Option<f64>,
}
impl Teach {
    pub fn stop(&mut self) {
        if let Some(r) = self.recorder.take() { r.stop(); }
    }
}
/// What people call it, its "type" in the profile, and what can be worn with it.
const WHAT: [(&str, &str, &[&str]); 6] = [
    ("Sound card or amplifier", "sound-card", &["over-ear", "headset", "in-ear"]), ("Headset", "headset", &["headset"]), ("Headset, microphone comes off", "headset", &["headset", "over-ear"]),
    ("Headphones", "headphones", &["over-ear"]), ("Earphones", "earphones", &["in-ear"]), ("Microphone or camera", "microphone", &[]),
];
const KINDS: [&str; 3] = ["bool", "number", "enum"];
const STEPS: [&str; 6] = ["Device", "Name", "Settings", "Try it", "Arrange", "Share"];

impl App {
    pub fn teach_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Teach a device", "Volume, equalizer and the driver's controls work for every device already. Teaching is for the extra features inside a USB device that only its maker's app can change.");
        ui.add_space(12.0);
        let step = self.pages.teach.step;
        ui.horizontal(|ui| for (i, s) in STEPS.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 13.0, if i <= step { p.a } else { p.control });
            if i < step { w::icon_at(ui.painter(), r.center(), "Check", 15.0, p.on_accent); } else { ui.painter().text(r.center(), Align2::CENTER_CENTER, i + 1, semi(12.0), if i == step { p.on_accent } else { p.text }); }
            ui.label(RichText::new(*s).font(if i == step { semi(13.0) } else { body(13.0) }).color(if i <= step { p.text } else { p.text2 }));
            ui.add_space(10.0);
        });
        ui.add_space(8.0);
        w::card(ui, &p, |ui| match step { 0 => self.teach_device(ui), 1 => self.teach_name(ui), 2 => self.teach_settings(ui), 3 => self.teach_try(ui), 4 => self.teach_arrange(ui), _ => self.teach_share(ui) });
    }

    fn teach_profile(&self) -> Option<Profile> { self.lib.get(self.pages.teach.profile.as_ref()?).cloned() }
    fn teach_target(&self) -> Option<Device> { let k = self.pages.teach.device.as_ref()?; self.devices.iter().find(|d| d.key == *k).cloned() }

    fn teach_device(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        w::label(ui, "Which device?", semi(17.0), p.text);
        let list: Vec<_> = self.devices.iter().filter(|d| d.hid.is_some() && d.profile.as_ref().is_none_or(|x| x.source == "user")).cloned().collect();
        if list.is_empty() {
            w::para(ui, &p, "There is nothing to teach: your devices either have a full profile or no hidden settings. Plug in a USB sound device to teach it.");
            return;
        }
        if !list.iter().any(|d| Some(&d.key) == self.pages.teach.device.as_ref()) { self.pages.teach.device = Some(list[0].key.clone()); }
        for d in &list {
            let on = self.pages.teach.device.as_ref() == Some(&d.key);
            if w::row(ui, &p, Some(d.kind.icon()), &d.title, Some(d.kind.describe()), 120.0, |ui| w::button(ui, &p, if on { "Selected" } else { "Select" }, on.then_some("Check"), on).clicked()) { self.pages.teach.device = Some(d.key.clone()); }
        }
        if w::button(ui, &p, "Next", Some("ArrowRight"), true).clicked() {
            let d = self.teach_target();
            let t = &mut self.pages.teach;
            if let Some(d) = d {
                let mine = d.profile.as_ref().filter(|x| x.source == "user");
                t.profile = mine.map(|x| x.id.clone());
                (t.brand, t.model) = mine.map(|x| (x.vendor.clone(), x.model.clone())).unwrap_or_else(|| d.title.split_once(' ').map_or((String::new(), d.title.clone()), |x| (x.0.into(), x.1.into())));
                let wear = d.wear();
                t.what = WHAT.iter().position(|w| w.1 == d.kind.type_name() && w.2 == wear).or(WHAT.iter().position(|w| w.1 == d.kind.type_name())).unwrap_or(0);
                t.step = 1;
            }
        }
    }

    fn teach_name(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        w::label(ui, "What is it called?", semi(17.0), p.text);
        w::caption(ui, &p, "Use the name on the box, so others with the same device can find your profile.");
        let t = &mut self.pages.teach;
        let have = t.profile.is_some();
        for (l, v, hint) in [("Brand", &mut t.brand, "e.g. Creative"), ("Model", &mut t.model, "e.g. Sound Blaster G6")] {
            w::caption(ui, &p, l);
            ui.add_enabled(!have, TextEdit::singleline(v).hint_text(hint).desired_width(360.0).margin(Margin::symmetric(10, 8)));
        }
        w::caption(ui, &p, "What is it?");
        let names: Vec<_> = WHAT.iter().map(|w| (w.0.to_string(), true)).collect();
        if let Some(i) = w::dropdown(ui, "what is it", 360.0, WHAT[t.what].0, &names) { t.what = i; }
        ui.add_space(6.0);
        let (back, next) = ui.horizontal(|ui| (w::button(ui, &p, "Back", Some("ArrowLeft"), false).clicked(), ui.add_enabled_ui(!self.pages.teach.model.trim().is_empty(), |ui| w::button(ui, &p, "Next", Some("ArrowRight"), true).clicked()).inner)).inner;
        if back { self.pages.teach.step = 0; }
        if next {
            let (_, kind, wear) = WHAT[self.pages.teach.what];
            if have {
                if let Some(x) = self.teach_profile() && let Err(e) = packs::describe(&x, kind, wear, None) { self.toast(e, true); return; }
                self.rescan();
                self.pages.teach.step = 2;
                return;
            }
            let Some(d) = self.teach_target() else { self.toast("The device was unplugged", true); self.pages.teach.step = 0; return };
            match packs::create(&d, &self.pages.teach.brand, &self.pages.teach.model, kind, wear, None) {
                Ok(id) => { self.pages.teach.profile = Some(id); self.pages.teach.step = 2; self.rescan(); }
                Err(e) => self.toast(e, true),
            }
        }
    }

    fn teach_settings(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(x) = self.teach_profile() else { self.pages.teach.step = 0; return };
        w::label(ui, &format!("The settings of your {}", x.model), semi(17.0), p.text);
        self.record(ui, &x);
        if !x.values.is_empty() {
            w::section(ui, &p, &format!("Learned so far ({})", x.values.len()), None);
            for (k, v) in &x.values {
                let kind = match v.kind.as_str() { "bool" => "Switch".into(), "enum" => format!("Choice: {}", v.options.iter().flatten().map(|o| o.0.as_str()).collect::<Vec<_>>().join(", ")), _ => "Slider".to_string() };
                if ui.push_id(k, |ui| w::row(ui, &p, None, v.label.as_deref().unwrap_or(k), Some(&kind), 110.0, |ui| w::button(ui, &p, "Forget", Some("Close"), false).clicked())).inner { if let Err(e) = packs::forget(&x, k) { self.toast(e, true); } self.rescan(); }
            }
        }
        ui.add_space(8.0);
        let (back, next) = ui.horizontal(|ui| (w::button(ui, &p, "Back", Some("ArrowLeft"), false).clicked(), w::button(ui, &p, if x.values.is_empty() { "Skip" } else { "Next: try it" }, Some("ArrowRight"), !x.values.is_empty()).clicked())).inner;
        if back { self.pages.teach.step = 1; }
        if next { self.pages.teach.stop(); self.pages.teach.step = if x.values.is_empty() { 4 } else { 3 }; }
    }

    fn record(&mut self, ui: &mut Ui, x: &Profile) {
        use crate::learn;
        let p = self.pal.clone();
        if !learn::available() {
            w::para(ui, &p, "AudioDeck learns by watching the maker's app: you change a setting there, AudioDeck sees what was sent. For that it needs USBPcap, a free USB recorder. Restart Windows once after installing it.");
            if w::button(ui, &p, "Get USBPcap (free)", Some("OpenInNew"), true).clicked() { ui.ctx().open_url(OpenUrl::new_tab("https://desowin.org/usbpcap/")); }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
            return;
        }
        if self.pages.teach.recorder.as_ref().is_some_and(|r| !r.running()) { self.pages.teach.recorder = None; self.pages.teach.since = None; self.toast("Watching has ended. Start it again to go on.", true); }
        if let Some(l) = self.pages.teach.found.get(self.pages.teach.pick).cloned() { self.teach_found(ui, x, l); return; }
        let Some(rec) = self.pages.teach.recorder.clone() else {
            w::para(ui, &p, "AudioDeck learns by watching: you change a setting in the app of your device's maker, AudioDeck sees what is sent to the device. Only what goes to this device is kept, and nothing leaves your computer.");
            w::para(ui, &p, if cfg!(windows) { "Open the maker's app next to AudioDeck. Windows asks once whether USBPcap may record." } else { "Open the maker's app next to AudioDeck. If it only exists for Windows, run it with Bottles or Wine, or in a virtual machine that the device is handed to. Linux asks for your password, because watching USB needs it." });
            let Some(h) = self.teach_target().and_then(|d| d.hid) else { w::label(ui, "The device is unplugged.", body(13.0), p.bad); return };
            if ui.add_enabled_ui(!self.pages.teach.busy, |ui| w::button(ui, &p, "Start watching", Some("Eye"), true).clicked()).inner {
                self.pages.teach.busy = true;
                self.spawn(move || learn::Recorder::start(&h), |a, r| { a.pages.teach.busy = false; match r { Ok(r) => a.pages.teach.recorder = Some(r), Err(e) => a.toast(e, true) } });
            }
            w::separator(ui, &p);
            w::para(ui, &p, "No such app on this computer? Anyone with the device and Windows can record one setting being changed with USBPcap and send you the file.");
            let ready = self.what_to_teach(ui);
            if ui.add_enabled_ui(ready && !self.pages.teach.busy, |ui| w::button(ui, &p, "Open a recording…", Some("FolderOpenOutline"), false).clicked()).inner {
                let (vid, pid) = (x.matches.iter().find_map(|m| m.vid.clone()).unwrap_or_default(), x.matches.iter().find_map(|m| m.pid.clone()).unwrap_or_default());
                let kind = KINDS[self.pages.teach.kind];
                self.pages.teach.busy = true;
                self.spawn(move || rfd::FileDialog::new().set_title("Open a USB recording").add_filter("USBPcap recording", &["pcap"]).pick_file().map(|f| std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| learn::read_pcap(&b, &vid, &pid)).map(|v| learn::infer(&v, Some(kind)))), |a, r| {
                    let t = &mut a.pages.teach;
                    t.busy = false;
                    match r { None => {} Some(Ok(l)) => { t.found = l; t.pick = 0; t.names.clear(); } Some(Err(e)) => a.toast(e, true) }
                });
            }
            return;
        };
        if let Some(since) = self.pages.teach.since {
            let n = self.pages.teach.name.clone();
            w::label(ui, &format!("Watching \"{n}\""), semi(15.0), p.bad);
            w::para(ui, &p, &match self.pages.teach.kind { 0 => format!("In the maker's app, switch {n} off and on two or three times, then click Done."), 1 => format!("In the maker's app, move {n} all the way down, all the way up, then somewhere in the middle. Then click Done."), _ => format!("In the maker's app, pick each choice of {n} once, in order. Then click Done.") });
            let (done, cancel) = ui.horizontal(|ui| (ui.add_enabled_ui(!self.pages.teach.busy, |ui| w::button(ui, &p, "Done", Some("Check"), true).clicked()).inner, w::button(ui, &p, "Cancel", Some("Close"), false).clicked())).inner;
            if cancel { self.pages.teach.since = None; }
            if done {
                self.pages.teach.busy = true;
                let (to, kind) = (learn::now(), KINDS[self.pages.teach.kind]);
                self.spawn(move || learn::infer(&rec.packets(since, to), Some(kind)), |a, r| { let t = &mut a.pages.teach; t.busy = false; t.since = None; t.found = r; t.pick = 0; t.names.clear(); });
            }
            return;
        }
        let ready = self.what_to_teach(ui);
        if ui.add_enabled_ui(ready, |ui| w::button(ui, &p, "Start", Some("Record"), true).clicked()).inner { self.pages.teach.name = self.pages.teach.name.trim().into(); self.pages.teach.since = Some(learn::now()); }
    }

    /// Name and kind of the next setting. True when there is a name.
    fn what_to_teach(&mut self, ui: &mut Ui) -> bool {
        let p = self.pal.clone();
        w::para(ui, &p, "Which setting do you want to teach?");
        ui.add(TextEdit::singleline(&mut self.pages.teach.name).hint_text("Its name in the maker's app, e.g. Bass or Mic boost").desired_width(420.0).margin(Margin::symmetric(10, 8)));
        let k = self.pages.teach.kind;
        if let Some(i) = w::segmented(ui, &p, 330.0, &[Seg { label: "Switch", icon: None, on: k == 0 }, Seg { label: "Slider", icon: None, on: k == 1 }, Seg { label: "Choice", icon: None, on: k == 2 }]) { self.pages.teach.kind = i; }
        !self.pages.teach.name.trim().is_empty()
    }

    fn teach_found(&mut self, ui: &mut Ui, x: &Profile, l: Learned) {
        use crate::learn;
        let p = self.pal.clone();
        let (name, n) = (self.pages.teach.name.clone(), self.pages.teach.found.len());
        if let Some(why) = &l.problem {
            w::label(ui, &format!("Couldn't learn \"{name}\""), semi(15.0), p.text);
            w::para(ui, &p, why);
        } else {
            w::label(ui, &format!("Got it: \"{name}\" is a {}", l.describe()), semi(15.0), p.text);
            if l.kind == "enum" {
                w::caption(ui, &p, "Name the choices in the order you picked them:");
                self.pages.teach.names.resize(l.choices.len(), String::new());
                ui.horizontal_wrapped(|ui| for (i, n) in self.pages.teach.names.iter_mut().enumerate() { ui.add(TextEdit::singleline(n).hint_text(format!("Choice {}", i + 1)).desired_width(150.0).margin(Margin::symmetric(10, 8))); });
            }
            if self.set.advanced { ui.add(Label::new(RichText::new(l.send.join("\n")).monospace()).wrap()); }
        }
        let (keep, other, again, skip) = ui.horizontal(|ui| (l.problem.is_none() && w::button(ui, &p, "Keep it", Some("Check"), true).clicked(), n > 1 && w::button(ui, &p, &format!("Not right? Try another match ({}/{n})", self.pages.teach.pick + 1), None, false).clicked(),
            self.pages.teach.recorder.is_some() && w::button(ui, &p, "Record again", Some("Refresh"), false).clicked(), w::button(ui, &p, "Skip", Some("Close"), false).clicked())).inner;
        if other { self.pages.teach.pick = (self.pages.teach.pick + 1) % n; self.pages.teach.names.clear(); }
        if again { self.pages.teach.found.clear(); self.pages.teach.since = Some(learn::now()); }
        if skip { self.pages.teach.found.clear(); }
        if keep {
            match packs::add_learned(x, &name, &l, &self.pages.teach.names) { Ok(_) => { self.toast(format!("Learned \"{name}\""), false); let t = &mut self.pages.teach; t.found.clear(); t.name.clear(); self.rescan(); } Err(e) => self.toast(e, true) }
        }
    }

    fn teach_try(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(x) = self.teach_profile() else { self.pages.teach.step = 0; return };
        w::label(ui, "Try what AudioDeck learned", semi(17.0), p.text);
        w::para(ui, &p, &format!("Close the maker's app first, so it doesn't change things back. Then open the page of your {} and move each setting. If one does the wrong thing, go back and teach it again.", x.model));
        let (back, open, next) = ui.horizontal(|ui| (w::button(ui, &p, "Back", Some("ArrowLeft"), false).clicked(), w::button(ui, &p, "Open its page", Some("OpenInApp"), true).clicked(), w::button(ui, &p, "It works, next", Some("ArrowRight"), false).clicked())).inner;
        if back { self.pages.teach.step = 2; }
        if next { self.pages.teach.step = 4; }
        if open { let d = self.teach_target().unwrap_or_else(|| Device::preview(&x)); self.open(d, true); }
    }

    fn teach_arrange(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(x) = self.teach_profile() else { self.pages.teach.step = 0; return };
        w::label(ui, "Arrange its pages", semi(17.0), p.text);
        w::para(ui, &p, &format!("Decide what is on the side panel and on each page of your {}: move, resize and rename things, group them, and add its picture. This goes along when you share it with everyone, or save it as a layout file of its own. You can also do it later, with Edit at the top of the side panel.", x.model));
        let (back, open, next) = ui.horizontal(|ui| (w::button(ui, &p, "Back", Some("ArrowLeft"), false).clicked(), w::button(ui, &p, "Arrange", Some("PencilOutline"), true).clicked(), w::button(ui, &p, "Next", Some("ArrowRight"), false).clicked())).inner;
        if back { self.pages.teach.step = if x.values.is_empty() { 2 } else { 3 }; }
        if next { self.pages.teach.step = 5; }
        if open { let d = self.teach_target().unwrap_or_else(|| Device::preview(&x)); self.open(d, true); self.start_edit(); self.edit.back = Some("@teach".into()); }
    }

    fn teach_share(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(x) = self.teach_profile() else { self.pages.teach.step = 0; return };
        w::label(ui, "Share it", semi(17.0), p.text);
        w::para(ui, &p, "The hardware file has what the device can do: settings, commands and pictures, nothing personal. Give it to anyone with the same device, on Windows or Linux, or share it with everyone: AudioDeck saves one file with your layout included and opens its page on GitHub, where you add it. You need a free GitHub account, and what you post there is public.");
        let (all, save, done) = ui.horizontal(|ui| (w::button(ui, &p, "Share with everyone…", Some("ShareVariantOutline"), true).clicked(), w::button(ui, &p, "Hardware file…", Some("FolderZipOutline"), false).clicked(), w::button(ui, &p, "Finish", Some("Check"), false).clicked())).inner;
        if all || save { self.share(&x, all); }
        if done { self.pages.teach = Teach::default(); self.page = "@devices".into(); }
    }
}
