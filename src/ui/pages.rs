//! Pages that work for every device: volume and setup, equalizer, apps, devices, access, settings and developer tools.

use super::theme::{Look, Palette, body, bold, semi};
use super::{panels, phones as art};
use super::widgets::{self as w, PERCENT, Range, Seg, Spk};
use crate::app::App;
use crate::detect::{Device, Kind};
use crate::effects::{self, BAND_LABELS, Chain, PRESETS, Support};
use crate::packs::{self, PackIndex};
use crate::profile::Profile;
#[cfg(target_os = "linux")] use crate::session::Status;
use crate::speakers::{self, Socket};
use crate::system::meter::Source;
/// The Mixer's headings inside a row: the device's inputs, then the apps.
pub const HARDWARE: &str = "Hardware";
pub const APPS: &str = "Software / Apps";
use crate::system::{self, Action, Card, Dir, DriverControl, DriverKind, Endpoint};
use eframe::egui::*;
use std::collections::HashMap;

#[derive(Default)]
pub struct PageState {
    fx: HashMap<String, String>,
    /// Per device and direction: the app whose own equalizer is shown, instead of the one for all sound.
    fx_app: HashMap<String, String>,
    /// The Mixer shows Recording, not Playback.
    pub mix_rec: bool,
    preset_name: String,
    /// The output whose main volume sits with the speaker levels on this page, so Output leaves it out.
    pub master_with_speakers: Option<String>,
    /// The equalizer shows the right side (when left and right are apart).
    eq_right: bool,
    testing: Option<(String, usize)>,
    search: String,
    pub packs: Option<Result<PackIndex, String>>,
    pub asked: bool,
    pub busy: bool,
    access_error: Option<String>,
    remove: Option<String>,
    pub teach: super::teach::Teach,
    pub setup: Option<super::setup::Draft>,
    tools: Tools,
}

#[derive(Default)]
struct Tools { hid: usize, packet: String, log: Vec<String>, open: Option<crate::hid::Hid>, template: String, args: String }

pub fn title(ui: &mut Ui, p: &Palette, t: &str, sub: &str) {
    w::label(ui, t, semi(26.0), p.text);
    w::label(ui, sub, body(13.5), p.text2);
}
fn open_path(path: &str) {
    let (cmd, args): (&str, Vec<&str>) = if cfg!(windows) { ("explorer", vec![path]) } else { ("xdg-open", vec![path]) };
    let _ = std::process::Command::new(cmd).args(args).spawn();
}
pub fn volume_icon(v: f32, muted: bool) -> &'static str { if muted || v < 0.005 { "VolumeOff" } else if v < 0.35 { "VolumeLow" } else if v < 0.7 { "VolumeMedium" } else { "VolumeHigh" } }

/// A small round button with an icon; `on` fills it (muted, for example).
fn icon_button(ui: &mut Ui, p: &Palette, icon: &str, on: bool, name: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    ui.painter().rect(r, p.radius * 0.66, if resp.hovered() { p.control_hover } else { p.control }, Stroke::new(if resp.has_focus() { 2.0 } else { 1.0 }, if resp.has_focus() { p.a } else { p.stroke }), StrokeKind::Inside);
    w::icon_at(ui.painter(), r.center(), icon, 18.0, if on { p.bad } else { p.a });
    resp.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked()
}
fn percent(ui: &mut Ui, p: &Palette, v: f64) { super::panels::value_text(ui, p, &format!("{v:.0}%")); }

impl App {
    fn top(&self) -> f64 { if self.set.loud && cfg!(target_os = "linux") { 150.0 } else { 100.0 } }

    // ================================================================ Volume & setup
    /// "Default device": where sound plays, or what apps record from, unless an app picks something else.
    pub fn default_choice(&mut self, ui: &mut Ui, dir: Dir) {
        let p = self.pal.clone();
        let (id, icon, name, about) = if dir == Dir::Out { ("@sound/default", "Speaker", "Listen on", "Sound plays here unless an app picks something else.") } else { ("@record/talk", "Microphone", "Talk into", "Apps record from here unless they pick something else.") };
        self.head(ui, id, name, None);
        let _ = (icon, about);
        w::card(ui, &p, |ui| self.choice_row(ui, dir));
    }
    /// "Listen on" or "Talk into": which output or input the whole computer uses, from every device.
    fn choice_row(&mut self, ui: &mut Ui, dir: Dir) {
        let p = self.pal.clone();
        let (icon, name, about) = if dir == Dir::Out { ("Speaker", "Listen on", "Sound plays here unless an app picks something else.") } else { ("Microphone", "Talk into", "Apps record from here unless they pick something else.") };
        let list: Vec<_> = self.st.endpoints.iter().filter(|e| e.dir == dir).cloned().collect();
        let names: Vec<_> = list.iter().map(|e| (self.device_of(e).filter(|d| !e.name.starts_with(&d.title)).map_or(e.name.clone(), |d| format!("{}  ·  {}", d.title, e.name)), true)).collect();
        let cur = list.iter().position(|e| e.default).map_or(if list.is_empty() { "Nothing found".to_string() } else { "Choose…".to_string() }, |i| names[i].0.clone());
        let pick = w::row(ui, &p, Some(icon), name, Some(about), 380.0, |ui| w::dropdown(ui, name, 380.0, &cur, &names));
        if let Some(i) = pick { self.system.run(Action::Default { endpoint: list[i].id.clone(), dir }); }
    }
    pub fn ends(&mut self, ui: &mut Ui, dir: Dir) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        self.head(ui, if dir == Dir::Out { "@sound/out" } else { "@sound/in" }, if dir == Dir::Out { "Output" } else { "Input" }, None);
        // "Default device": the output and input in use, even when the input is on another device
        let list: Vec<_> = if self.set.follow { self.default_end(dir).into_iter().collect() } else { self.endpoints_of(&d).into_iter().filter(|e| e.dir == dir).collect() };
        if self.set.follow && let Some(o) = list.first().and_then(|e| self.device_of(e)).filter(|o| o.key != d.key) { w::caption(ui, &p, &format!("On {}", o.title)); }
        // "Default device": the choice of output or input is the top of its card, not a second card saying the same
        if self.set.follow && list.is_empty() { w::card(ui, &p, |ui| self.choice_row(ui, dir)); return; }
        if dir == Dir::In && list.is_empty() { w::card(ui, &p, |ui| self.from_row(ui, &d, None)); return; }
        for e in list { ui.push_id(&e.id, |ui| w::card(ui, &p, |ui| self.endpoint(ui, &e))); ui.add_space(6.0); }
    }
    pub fn mode(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        let Some(card) = self.card_of(&d).cloned() else { return };
        if !self.screens_of(&d).is_empty() { self.screen_choice(ui, &d, &card); }
        else if card.modes.len() > 1 {
            self.head(ui, "@sound/mode", "Linux profile", Some("Everything the sound server offers for this card, as one long list. The choices under Output, Input and Speakers set it for you."));
            w::card(ui, &p, |ui| {
                let names: Vec<_> = card.modes.iter().map(|m| (if m.available { m.name.clone() } else { format!("{} (nothing connected)", m.name) }, true)).collect();
                let cur = card.modes.iter().position(|m| m.id == card.mode).map_or(card.mode.clone(), |i| names[i].0.clone());
                let pick = w::row(ui, &p, Some("SurroundSound"), "Profile", None, 380.0, |ui| w::dropdown(ui, "mode", 380.0, &cur, &names));
                if let Some(i) = pick { self.system.run(Action::Mode { card: card.id.clone(), mode: card.modes[i].id.clone() }); }
            });
        }
    }
    /// Socket, microphone or nothing: for the input in use, or to switch recording on.
    fn from_row(&mut self, ui: &mut Ui, d: &Device, e: Option<&Endpoint>) {
        let p = self.pal.clone();
        let (names, cur, does) = self.record_from(d, e);
        let now = names.get(cur).map_or(String::new(), |x| x.0.clone());
        if let Some(i) = w::row(ui, &p, Some("AudioInputStereoMinijack"), "Record from", Some("Which socket or microphone"), 290.0, |ui| w::dropdown(ui, "record from", 290.0, &now, &names)).filter(|i| *i != cur) { self.pick_end(d, e, Dir::In, &does[i]); }
    }
    pub fn windows_sound(&mut self, ui: &mut Ui) {
            let p = self.pal.clone();
            self.head(ui, "@sound/windows", "Windows", None);
            w::card(ui, &p, |ui| {
                let hit = w::row(ui, &p, Some("SurroundSound"), "More Windows options", Some("Spatial sound, enhancements and everything else Windows has for this device"), 190.0, |ui| w::button(ui, &p, "Open Windows sound", Some("OpenInNew"), false).clicked());
                if hit { let _ = std::process::Command::new("control").arg("mmsys.cpl").spawn(); }
            });
    }
    pub fn clock(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        if let Some(c) = &self.st.clock {
            let c = c.clone();
            self.head(ui, "@sound/clock", "Quality and delay", Some("For the whole computer, not only this device."));
            w::card(ui, &p, |ui| {
                let rates = [0, 44100, 48000, 88200, 96000, 192000];
                let names: Vec<_> = rates.iter().map(|r| (if *r == 0 { format!("Automatic ({} kHz)", c.rate as f32 / 1000.0) } else { format!("{} kHz", *r as f32 / 1000.0) }, true)).collect();
                let cur = rates.iter().position(|r| *r == c.forced_rate).map_or(format!("{} Hz", c.forced_rate), |i| names[i].0.clone());
                if let Some(i) = w::row(ui, &p, Some("Waveform"), "Sample rate", Some("Automatic suits almost everyone"), 230.0, |ui| w::dropdown(ui, "rate", 230.0, &cur, &names)) { self.system.run(Action::Rate(rates[i])); }
                w::separator(ui, &p);
                let q = [(0, "Automatic"), (128, "Very short"), (256, "Short"), (512, "Medium"), (1024, "Normal"), (2048, "Long, safest")];
                let hz = if c.forced_rate > 0 { c.forced_rate } else { c.rate.max(1) };
                let names: Vec<_> = q.iter().map(|(n, t)| (if *n == 0 { t.to_string() } else { format!("{t} ({:.0} ms)", *n as f32 * 1000.0 / hz as f32) }, true)).collect();
                let cur = q.iter().position(|x| x.0 == c.forced_quantum).map_or(format!("{} samples", c.forced_quantum), |i| names[i].0.clone());
                if let Some(i) = w::row(ui, &p, Some("TimerOutline"), "Delay", Some("Short for games and making music; longer if the sound crackles"), 230.0, |ui| w::dropdown(ui, "quantum", 230.0, &cur, &names)) { self.system.run(Action::Quantum(q[i].0)); }
            });
        }
    }

    /// Which screen plays, and with how many speakers. A graphics card plays on one at a time.
    fn screen_choice(&mut self, ui: &mut Ui, d: &Device, card: &Card) {
        let p = self.pal.clone();
        let modes: Vec<_> = card.modes.iter().filter_map(|m| speakers::parse(&m.id, m.available)).collect();
        let now = modes.iter().find(|m| m.id == card.mode).cloned();
        let jacks: Vec<_> = self.jacks_of(d).into_iter().filter(|j| j.digital).collect();
        let mut want: Option<String> = None;
        self.head(ui, "@sound/mode", "Play on", Some("One screen at a time."));
        w::card(ui, &p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (n, name) in self.screens_of(d).iter().enumerate() {
                    let on = now.as_ref().is_some_and(|m| m.socket == Socket::Hdmi(n));
                    let there = jacks.get(n).is_none_or(|j| j.plugged != Some(false));
                    if !on && (self.screen_hidden(d, n) || !modes.iter().any(|m| m.socket == Socket::Hdmi(n))) { continue; }
                    let text = if there && !name.is_empty() { name.clone() } else { format!("{}\nNothing connected", if name.is_empty() { format!("Screen {}", n + 1) } else { name.clone() }) };
                    if w::tile(ui, &p, "Television", &text, on).clicked() && !on {
                        let set = now.as_ref().map_or(0, |m| m.set);
                        want = speakers::find(&modes, now.as_ref(), Socket::Hdmi(n), set).or(speakers::find(&modes, now.as_ref(), Socket::Hdmi(n), 0)).map(|m| m.id.clone());
                    }
                }
                if card.modes.iter().any(|m| m.id == "off") && w::tile(ui, &p, "VolumeOff", "No sound", card.mode == "off").clicked() { want = Some("off".into()); }
            });
        });
        ui.add_space(4.0);
        if w::button(ui, &p, "Name your screens", Some("PencilOutline"), false).clicked() { self.page = "@setup".into(); }
        if let Some(mode) = want.filter(|m| *m != card.mode) { self.system.run(Action::Mode { card: card.id.clone(), mode }); }
    }
    pub fn screen_hidden(&self, d: &Device, n: usize) -> bool { self.set.prefs.get(&format!("{}:off", App::screen_key(d, n))).is_some_and(|v| v == "1") }

    pub fn speakers_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, &self.called("@speakers", if d.kind.worn() { if self.jacks_of(&d).is_empty() { "Headphones" } else { "Headphones" } } else { "Speakers" }), &d.title);
        ui.add_space(14.0);
        if let Some(e) = self.st.error.clone() { w::card(ui, &p, |ui| { w::label(ui, "The computer's sound system isn't answering", semi(15.0), p.text); w::label(ui, &e, body(13.0), p.bad); }); }
        if !self.endpoints_of(&d).iter().any(|e| e.dir == Dir::Out) && self.st.error.is_none() {
            let off = self.card_of(&d).is_some_and(|c| c.mode == "off");
            w::card(ui, &p, |ui| w::para(ui, &p, if off { "This device is switched off. Pick a profile further down to use it." } else if !self.st.ready { "Looking…" } else if d.kind == Kind::Hdmi { "No monitor or TV with sound is connected to this card right now, or its mode is off." } else { "This device isn't playing sound right now. Its Linux profile is further down this page." }));
        }
        self.blocks(ui, "@speakers");
    }
    /// The speaker picture, for every card: pick a layout, then test and level each speaker.
    pub fn speaker_setup(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = &self.dev.clone() else { return };
        let Some(card) = &self.card_of(d).cloned() else { return };
        let Some(e) = self.setup_end(d) else { return };
        let modes: Vec<_> = card.modes.iter().filter_map(|m| speakers::parse(&m.id, m.available)).collect();
        let now = modes.iter().find(|m| m.id == card.mode).cloned();
        let set = now.as_ref().map_or_else(|| speakers::of_channels(&e.channels), |m| m.set);
        let socket = now.as_ref().map(|m| m.socket);
        let mut offered: Vec<u32> = if let Some(s) = socket { modes.iter().filter(|m| m.socket == s).map(|m| m.set).collect() } else { e.speakers.clone() };
        offered.push(set);
        offered.sort_by_key(|s| (s.count_ones(), *s));
        offered.dedup();
        let offer = offered.iter().fold(0, |a, b| a | b);
        let phones = (d.kind.worn() && offer == 0) || (socket.is_none_or(|s| s == Socket::Analog) && set == 0 && e.port.to_lowercase().contains("headphone"));
        // some devices switch between speakers and headphones themselves (Sound Blaster X7)
        let inside = self.panels.values().flat_map(|x| &x.sections).flat_map(|x| &x.controls).filter(|c| c.kind == "speakers").find_map(|c| self.hub.get(c.output.as_ref()?)).is_some_and(|v| v.text().eq_ignore_ascii_case("headphones"));
        let phones = phones || (inside && socket.is_none_or(|s| s == Socket::Analog));
        let kind = self.phones();
        let mut want: Option<(Option<Socket>, u32)> = None;
        // where the speakers stand: kept with the output's effects, which make the correction
        let fx = self.fx == Support::Yes && !phones;
        let fx_key = effects::key(&e);
        let room = self.set.effects.get(&fx_key).cloned().unwrap_or_default();
        let mut room_now: Option<Chain> = None;
        let own = self.catalog.speakers.is_some();
        // speakers or headphones: the device's own switch (Sound Blaster X7), or the card's headphone socket (Realtek and most built-in sound)
        let own_out = self.panels.values().flat_map(|x| &x.sections).flat_map(|x| &x.controls).find(|c| c.kind == "speakers" && c.output.is_some()).and_then(|c| c.output.clone()).filter(|k| self.hub.has(k));
        let hp_socket = card.jacks.iter().any(|j| j.out && !j.digital && j.name.to_lowercase().contains("headphone"));
        let switch = !d.kind.worn() && (own_out.is_some() || (hp_socket && modes.iter().any(|m| m.socket == Socket::Analog)));
        let mut go_phones: Option<bool> = None;
        // what the device itself can do per speaker (Sound Blaster X7: level and polarity), from its hardware file
        let own_def = self.own_speakers().cloned();
        let mut own_write: Option<(String, crate::session::Val)> = None;
        self.head(ui, "@speakers/setup", if phones { "Headphones" } else { "Speaker setup" }, Some(if phones { "Check the left and right side and set their levels." } else if own { "What the computer sends to this device." } else { "Tell the computer which speakers you have, and check that each one works." }));
        w::card(ui, &p, |ui| {
            if switch {
                let segs = [Seg { label: "Speakers", icon: Some("SpeakerMultiple"), on: !phones }, Seg { label: "Headphones", icon: Some("Headphones"), on: phones }];
                if let Some(i) = w::segmented(ui, &p, w::segmented_width(ui, &segs), &segs) { go_phones = Some(i == 1); }
                ui.add_space(8.0);
            }
            let side = 250.0;
            let narrow = ui.available_width() < side + 316.0;
            let map_w = if narrow { ui.available_width() } else { ui.available_width() - side - 16.0 };
            w::beside(ui, narrow, |ui| {
                if phones {
                    let playing = self.testing_side();
                    if let Some(side) = art::show(ui, &p, &mut self.images, map_w, kind, playing) { self.test_side(side); }
                }
                else {
                    let mut c = room.clone();
                    let (hit, moved) = w::speaker_map(ui, &p, map_w, set + 1, offer, &mut self.speaker, if fx { Some(&mut c.spots) } else { None });
                    if let Some(s) = hit { want = speakers::toggled(&offered, set, s.bit()).map(|x| (socket, x)); }
                    if moved { c.room = true; room_now = Some(c); }
                }
                ui.vertical(|ui| {
                    w::overline(ui, &p, if phones { "Headphones" } else { "Speaker layout" });
                    w::label(ui, &if phones { kind.name().into() } else { w::layout_name(set + 1) }, bold(if phones { 34.0 } else { 40.0 }), p.a);
                    if phones && let Some(k) = panels::phone_kinds(ui, &p, side - 10.0, &self.wear(), kind) { self.set_pref("headphoneType", k.id().into()); }
                    if !phones { w::label(ui, w::layout_text(set + 1), semi(15.0), p.text); }
                    if phones && let Some(c) = &own_def && self.hub.on(&c.surround) == Some(true) { w::label(ui, "Stereo · virtual surround on", semi(15.0), p.text); }
                    if phones && (inside || d.kind.worn()) { /* speaker layouts mean nothing here */ }
                    else if offered.len() > 1 {
                        let names: Vec<_> = offered.iter().map(|s| (format!("{}  ·  {}", w::layout_name(s + 1), w::layout_text(s + 1)), true)).collect();
                        let cur = offered.iter().position(|s| *s == set).unwrap_or(0);
                        if let Some(i) = w::dropdown(ui, "speaker layout", side - 10.0, &names[cur].0, &names) { want = Some((socket, offered[i])); }
                        w::caption(ui, &p, if phones { "Pick a surround layout here if you also have speakers on this card." } else { "Click a speaker to add or remove it. Click a front speaker, or right-click any speaker, to pick it: its level below lights up." });
                    } else if !phones { w::caption(ui, &p, "Click a speaker to pick it: its level below lights up."); if socket.is_some() { w::caption(ui, &p, "This output plays in stereo only."); } }
                    // the device's own trim for the picked speaker
                    if !phones && let Some(c) = &own_def && let Some(s) = self.speaker.filter(|s| w::present(set + 1, *s)) && let Some(spot) = w::SPOTS.iter().find(|x| x.0 == s) {
                        let (lk, pk) = (c.levels.get(spot.5).filter(|k| self.hub.has(k)).cloned(), c.polarity.get(spot.5).filter(|k| self.hub.has(k)).cloned());
                        if lk.is_some() || pk.is_some() {
                            ui.add_space(10.0);
                            w::overline(ui, &p, &format!("{} on the device", spot.4));
                            if let Some(k) = lk {
                                let mut v = self.hub.get(&k).map_or(0.0, crate::session::Val::num);
                                if w::slider(ui, &p, side - 10.0, &mut v, &w::Range { min: -20.0, max: 20.0, step: 1.0 }, true, "Level on the device").changed() { own_write = Some((k, crate::session::Val::Num(v))); }
                                w::caption(ui, &p, &format!("Level {v:+.0} dB, set inside the device"));
                            }
                            if let Some(k) = pk {
                                let mut on = self.hub.get(&k).is_some_and(crate::session::Val::on);
                                ui.horizontal(|ui| { if w::switch(ui, &p, &mut on, "Invert polarity").changed() { own_write = Some((k.clone(), crate::session::Val::Bool(on))); } w::caption(ui, &p, "Invert polarity"); });
                            }
                        }
                    }
                    if fx && e.channels.len() >= 2 {
                        ui.add_space(10.0);
                        let mut c = room_now.clone().unwrap_or_else(|| room.clone());
                        if self.room_table(ui, &mut c, &e) { room_now = Some(c); }
                    }
                });
            });
            // every speaker's level, under the picture: the one picked or playing a test sound shines
            let chosen = if phones { None } else { self.speaker.filter(|s| w::present(set + 1, *s)) };
            // headphones have two sides, whatever the card sends: only its front left and right reach them
            let list: Vec<(usize, Option<Spk>, &str)> = e.channels.iter().enumerate().filter_map(|(i, c)| {
                let spot = w::SPOTS.iter().find(|x| x.4 == c.0);
                if phones {
                    let left = spot.map_or(i == 0, |x| x.0 == Spk::FL);
                    let right = spot.map_or(i == 1, |x| x.0 == Spk::FR);
                    return (left || right).then_some((i, None, if left { "Left ear" } else { "Right ear" }));
                }
                Some((i, spot.map(|x| x.0), spot.map_or(c.0.as_str(), |x| x.4)))
            }).collect();
            if list.len() < 2 { return; }
            w::separator(ui, &p);
            // the main volume first: every speaker follows it
            w::strips(ui, &p, list.len() + 1, |ui, n| {
                if n == 0 { self.fader(ui, &e, 0); return; }
                let (i, s, name) = list[n - 1];
                let mut v = e.channels[i].1 as f64 * 100.0;
                let playing = self.pages.testing == Some((e.id.clone(), i));
                let t = w::Strip { icon: if phones { "Headphones" } else if s == Some(Spk::Sub) { "SpeakerWireless" } else { "Speaker" }, label: name, hint: None, on: !e.muted, enabled: true, range: PERCENT, unit: "%", note: None,
                    level: self.loudness(&e, Some(i)), decibels: cfg!(target_os = "linux"), shine: playing || (s.is_some() && s == chosen), button: Some((if playing { "Playing" } else { "Test" }, playing, false)) };
                let (changed, clicked) = w::strip(ui, &p, &t, &mut v);
                if changed {
                    let mut c: Vec<f32> = e.channels.iter().map(|c| c.1).collect();
                    c[i] = v as f32 / 100.0;
                    self.system.run(Action::Volume { endpoint: e.id.clone(), dir: Dir::Out, channels: c });
                }
                if clicked && self.pages.testing.is_none() { if !phones { self.speaker = s; } self.start_test(&e, i); }
            });
        });
        if let Some((k, v)) = own_write { self.hub.write(&k, v); }
        if let Some(to) = go_phones && to != phones {
            if let Some(k) = &own_out { self.hub.write(k, crate::session::Val::Text(if to { "Headphones" } else { "Speakers" }.into())); }
            else {
                // the headphone socket plays in stereo; the speaker layout is kept for coming back
                if to { self.set_pref("speakerLayout", set.to_string()); }
                let back: u32 = self.pref("speakerLayout").and_then(|s| s.parse().ok()).unwrap_or(0);
                let (layout, port) = if to { (0, "analog-output-headphones") } else { (back, "analog-output-lineout") };
                if let Some(m) = speakers::nearest(&modes.iter().filter(|m| m.socket == Socket::Analog).map(|m| m.set).collect::<Vec<_>>(), layout).and_then(|l| speakers::find(&modes, now.as_ref(), Socket::Analog, l)) {
                    let id = format!("{}.{}", effects::key(&e), speakers::output(&m.id).trim_start_matches("output:"));
                    if m.id != card.mode { self.system.run(Action::Mode { card: card.id.clone(), mode: m.id.clone() }); }
                    self.system.run(Action::Port { endpoint: id, dir: Dir::Out, port: port.into() });
                }
            }
            return;
        }
        if let Some(mut c) = room_now && c != room {
            if c.room && !room.room { c.on = true; }
            self.set.effects.insert(fx_key, c);
            self.save();
        }
        if let Some((s, x)) = want && (x != set || s != socket) {
            self.speaker = None;
            match s.and_then(|s| speakers::find(&modes, now.as_ref(), s, x)) {
                Some(m) => {
                    if !m.available { self.toast("Nothing is plugged in there yet. You'll hear it once the speakers are connected.", false); }
                    self.system.run(Action::Mode { card: card.id.clone(), mode: m.id.clone() });
                }
                None => self.system.run(Action::Speakers { endpoint: e.id.clone(), set: x }),
            }
        }
    }

    /// Every socket of the card, with what is plugged in right now.
    /// The driver's controls for the microphone played into this device's outputs (Windows: the sidetone in the device topology).
    pub fn hear_controls(&self, d: &Device) -> Vec<(String, DriverControl)> {
        self.endpoints_of(d).iter().filter(|e| e.dir == Dir::Out).flat_map(|e| e.controls.iter().filter(|c| is_mic(&c.name)).map(|c| (e.id.clone(), c.clone()))).collect()
    }
    /// Hearing your own voice. On Linux the chip's control comes from the hardware mixer and is drawn with the block's guests.
    pub fn hear(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        self.head(ui, "@speakers/hear", "Hear yourself", Some(crate::ui::edit::HEAR_ABOUT));
        let found = self.hear_controls(&d);
        if found.is_empty() { return; }
        w::card(ui, &p, |ui| {
            let mut first = true;
            for (end, c) in &found {
                let DriverKind::Switch(muted) = &c.kind else { continue };
                if !first { w::separator(ui, &p); }
                first = false;
                // the driver offers a mute: on is not muted
                let mut on = !muted;
                if w::row(ui, &p, Some("AccountVoice"), "Hear yourself", None, 50.0, |ui| w::switch(ui, &p, &mut on, "Hear yourself").changed()) { self.system.run(Action::Driver { endpoint: end.clone(), control: c.id.clone(), value: (!on) as u8 as f32 }); }
            }
            let levels: Vec<_> = found.iter().filter(|c| matches!(c.1.kind, DriverKind::Level { .. })).collect();
            if levels.is_empty() { return; }
            if !first { w::separator(ui, &p); }
            w::strips(ui, &p, levels.len(), |ui, i| {
                let (end, c) = levels[i];
                let DriverKind::Level { db, min, max, step } = c.kind else { return };
                let mut x = db as f64;
                let s = w::Strip { icon: "AccountVoice", label: "How loud", hint: None, on: true, enabled: true, range: Range { min: min as f64, max: max as f64, step: (step as f64).max(0.1) }, unit: "dB", note: None, level: None, decibels: false, shine: false, button: None };
                if w::strip(ui, &p, &s, &mut x).0 { self.system.run(Action::Driver { endpoint: end.clone(), control: c.id.clone(), value: x as f32 }); }
            });
        });
    }
    /// The output sockets (on Speakers) or the input sockets (on Recording).
    pub fn sockets(&mut self, ui: &mut Ui, out: bool) {
        let p = self.pal.clone();
        let Some(d) = &self.dev.clone() else { return };
        let all: Vec<_> = self.jacks_of(d).into_iter().filter(|j| j.out == out).collect();
        if all.is_empty() { if self.edit.on { w::card(ui, &p, |ui| w::caption(ui, &p, "No sockets yet. Drag one in from Elements, on the right.")); } return; }
        let senses = all.iter().any(|j| j.plugged.is_some());
        let list = if out { crate::ui::edit::SOCKETS } else { crate::ui::edit::SOCKETS_IN };
        self.head(ui, if out { "@speakers/sockets" } else { "@record/sockets" }, "Sockets", Some(if senses { "Changes as you plug things in or pull them out." } else { "This device doesn't tell the computer what is plugged in, so these are only listed." }));
        // The device's own order: front panel first, each place under its heading. In Edit mode the user drags sockets
        // into any order, and adds, renames or removes headings; a heading holds the sockets after it.
        let mut sorted = all.clone();
        sorted.sort_by_key(|j| match j.place.as_str() { "Front panel" => 0, "Back panel" => 1, _ => 2 });
        let mut own: Vec<String> = vec![];
        for (i, j) in sorted.iter().enumerate() {
            if !j.place.is_empty() && (i == 0 || sorted[i - 1].place != j.place) { own.push(format!("heading:{}", j.place)); }
            own.push(format!("socket:{}", j.name));
        }
        let order = self.view(list, &own);
        let mut groups: Vec<(Option<(String, String)>, Vec<(String, crate::jacks::Jack)>)> = vec![(None, vec![])];
        for id in &order {
            if let Some(h) = id.strip_prefix("heading:") { groups.push((Some((id.clone(), self.called(id, crate::ui::edit::heading_usual(h)))), vec![])); }
            // a name the user gave a socket in Edit mode, such as "Turntable"
            else if let Some(j) = all.iter().find(|j| format!("socket:{}", j.name) == *id) { let mut j = j.clone(); j.name = self.called(id, &j.name); groups.last_mut().unwrap().1.push((id.clone(), j)); }
        }
        let edit = self.edit.on;
        // outside Edit mode a heading with nothing under it isn't shown
        groups.retain(|g| !g.1.is_empty() || (edit && g.0.is_some()));
        let mut drawn = vec![];
        w::card(ui, &p, |ui| {
            for (i, (head, socks)) in groups.iter().enumerate() {
                if i > 0 { ui.add_space(8.0); }
                if let Some((id, name)) = head {
                    let r = ui.scope(|ui| { ui.set_width(ui.available_width()); w::overline(ui, &p, name); }).response.rect;
                    drawn.push((id.clone(), if edit { r.expand2(vec2(4.0, 6.0)) } else { r }));
                    ui.add_space(if edit { 8.0 } else { 2.0 });
                }
                if socks.is_empty() { ui.add_space(30.0); continue; }
                ui.horizontal_wrapped(|ui| { ui.spacing_mut().item_spacing = vec2(8.0, 8.0); for (id, j) in socks { drawn.push((id.clone(), w::socket(ui, &p, j))); } });
            }
        });
        if edit { self.drawn.extend(drawn); }
        // sockets are changed in Edit mode, like everything else
        if !edit && w::button(ui, &p, "Not right? Change them", Some("PencilOutline"), false).on_hover_text("Opens Edit mode: the pencil on a socket changes it, Elements adds new ones").clicked() { self.start_edit(); }
    }

    fn main_output(&self) -> Option<Endpoint> { let d = self.dev.as_ref()?; self.endpoints_of(d).into_iter().filter(|e| e.dir == Dir::Out).max_by_key(|e| (e.speakers.len(), e.default)) }
    /// 0 left, 1 right: the side of this device's output that plays a test sound now.
    pub fn testing_side(&self) -> Option<usize> { let (id, i) = self.pages.testing.as_ref()?; (self.main_output()?.id == *id && *i < 2).then_some(*i) }
    pub fn test_side(&mut self, side: usize) {
        let Some(e) = self.main_output().filter(|e| side < e.channels.len() && self.pages.testing.is_none()) else { return };
        self.pages.testing = Some((e.id.clone(), side));
        self.spawn(move || system::test_tone(&e, side), |a, r| { a.pages.testing = None; if let Err(x) = r { a.toast(x, true); } });
    }

    fn start_test(&mut self, e: &Endpoint, i: usize) {
        self.pages.testing = Some((e.id.clone(), i));
        let e = e.clone();
        self.spawn(move || system::test_tone(&e, i), |a, r| { a.pages.testing = None; if let Err(x) = r { a.toast(x, true); } });
    }

    /// The output the speaker setup is about: the one with the most speakers.
    pub fn setup_end(&self, d: &Device) -> Option<Endpoint> {
        self.endpoints_of(d).into_iter().filter(|e| e.dir == Dir::Out).max_by_key(|e| (e.speakers.len(), e.default))
    }
    fn endpoint(&mut self, ui: &mut Ui, e: &Endpoint) {
        let p = self.pal.clone();
        let (id, dir) = (e.id.clone(), e.dir);
        let kind = self.dev.as_ref().map(|d| d.kind);
        let icon = if dir == Dir::In { "Microphone" } else if kind == Some(Kind::Hdmi) { "Television" } else if kind.is_some_and(Kind::worn) { "Headphones" } else { "Speaker" };
        let what = if dir == Dir::Out { "Sound plays here unless an app picks something else" } else { "Apps record from here unless they pick something else" };
        if self.set.follow { self.choice_row(ui, dir); } else {
            let make = w::row(ui, &p, Some(icon), &e.name, e.default.then_some(what), if e.default { 120.0 } else { 150.0 }, |ui| if e.default { w::badge(ui, &p, "Default", p.good); false } else { w::button(ui, &p, "Make default", None, false).clicked() });
            if make { self.system.run(Action::Default { endpoint: id.clone(), dir }); }
        }
        ui.add_space(8.0);
        // each speaker's level is on the speaker page, next to its picture
        // the main volume of an output with speakers stands first in the speaker row, not twice
        if self.pages.master_with_speakers.as_deref() == Some(e.id.as_str()) { self.endpoint_settings(ui, e); return; }
        let count = if e.channels.len() > 1 && e.dir == Dir::In { 1 + e.channels.len() } else { 1 };
        w::strips_and(ui, &p, count, |ui, i| match i { Some(n) => self.fader(ui, e, n), None => self.endpoint_settings(ui, e) });
    }

    /// How loud an output or input is now: one channel, or the loudest. None when it can't or shouldn't be measured.
    fn loudness(&mut self, e: &Endpoint, channel: Option<usize>) -> Option<f32> {
        // listening to a Bluetooth headset's microphone would switch its sound to phone quality
        if !self.set.meters || (e.dir == Dir::In && self.st.cards.iter().any(|c| c.id == e.card && c.bluetooth)) { return None; }
        let v = self.meter.level(&e.id, || { let (id, channels) = (e.id.clone(), e.channels.iter().map(|c| c.0.clone()).collect()); if e.dir == Dir::Out { Source::Out { id, channels } } else { Source::In { id, channels } } });
        // Linux measures outputs before their volume; a volume is a place on the same scale, so it simply multiplies
        let heard = |i: usize| v.get(i).map_or(0.0, |x| if e.muted { 0.0 } else if e.dir == Dir::Out && cfg!(target_os = "linux") { x * e.channels.get(i).map_or(1.0, |c| c.1) } else { *x });
        let now = channel.map_or_else(|| (0..v.len()).map(heard).fold(0.0, f32::max), heard);
        self.moving |= now > 0.0;
        Some(now)
    }
    fn app_loudness(&mut self, a: &system::App) -> Option<f32> {
        if a.dir == Dir::In { let e = self.st.endpoints.iter().find(|e| e.id == a.endpoint)?.clone(); return self.loudness(&e, None); }
        if !self.set.meters || a.endpoint.is_empty() { return None; }
        let now = self.meter.level(&format!("app {}", a.id), || Source::App { id: a.id.clone(), endpoint: a.endpoint.clone() }).into_iter().fold(0.0, f32::max);
        self.moving |= now > 0.0;
        Some(if a.muted { 0.0 } else { now })
    }

    /// Strip 0 is the overall volume, the others are the channels.
    fn fader(&mut self, ui: &mut Ui, e: &Endpoint, n: usize) {
        let p = self.pal.clone();
        let (id, dir) = (e.id.clone(), e.dir);
        let now = if n == 0 { e.volume() } else { e.channels[n - 1].1 } as f64 * 100.0;
        let mut v = now;
        let range = Range { min: 0.0, max: if now > 100.5 { 150.0 } else { self.top() }, step: 1.0 };
        if n == 0 {
            let icon = if dir == Dir::Out { volume_icon(e.volume(), e.muted) } else if e.muted { "MicrophoneOff" } else { "Microphone" };
            let s = w::Strip { icon, label: if dir == Dir::Out { "Volume" } else { "Recording level" }, hint: None, on: !e.muted, enabled: true, range, unit: "%", note: None, level: self.loudness(e, None), decibels: cfg!(target_os = "linux"), shine: false, button: Some((if e.muted { "Muted" } else { "On" }, !e.muted, true)) };
            let (changed, clicked) = w::strip(ui, &p, &s, &mut v);
            if changed { self.system.run(Action::Volume { endpoint: id.clone(), dir, channels: e.scaled(v as f32 / 100.0) }); }
            if clicked { self.system.run(Action::Mute { endpoint: id.clone(), dir, on: !e.muted }); }
            return;
        }
        let i = n - 1;
        let name = e.channels[i].0.as_str();
        let label = match (e.channels.len(), i) { (2, 0) => "Left", (2, 1) => "Right", _ => name };
        let low = name.to_lowercase();
        let icon = if dir == Dir::In { "Microphone" } else if low.contains("rear") || low.contains("side") { "SurroundSound" } else if self.dev.as_ref().is_some_and(|d| d.kind.worn()) { "Headphones" } else { "Speaker" };
        let playing = self.pages.testing == Some((id.clone(), i));
        let s = w::Strip { icon, label, hint: None, on: !e.muted, enabled: true, range, unit: "%", note: None, level: self.loudness(e, Some(i)), decibels: cfg!(target_os = "linux"), shine: false, button: (dir == Dir::Out).then_some((if playing { "Playing" } else { "Test" }, playing, false)) };
        let (changed, clicked) = w::strip(ui, &p, &s, &mut v);
        if changed { let mut c: Vec<f32> = e.channels.iter().map(|c| c.1).collect(); c[i] = v as f32 / 100.0; self.system.run(Action::Volume { endpoint: id.clone(), dir, channels: c }); }
        if clicked && self.pages.testing.is_none() { self.start_test(e, i); }
    }

    /// Socket, quality and driver settings of one output or input.
    fn endpoint_settings(&mut self, ui: &mut Ui, e: &Endpoint) {
        let p = self.pal.clone();
        let (id, dir) = (e.id.clone(), e.dir);
        // a line between the settings, not above the first
        let top = ui.cursor().min.y;
        let line = |ui: &mut Ui| if ui.cursor().min.y > top + 1.0 { w::separator(ui, &p) };
        let even = e.channels.windows(2).all(|c| (c[0].1 - c[1].1).abs() < 0.005);
        if !even {
            let text = if e.channels.len() == 2 { "Centre the balance" } else { "Same level for all speakers" };
            if w::button(ui, &p, text, Some("Refresh"), false).clicked() { self.system.run(Action::Volume { endpoint: id.clone(), dir, channels: vec![e.volume(); e.channels.len()] }); }
        }
        let Some(d) = self.dev.clone() else { return };
        // the default-device card on "Apps" shows other devices too
        let mine = self.endpoints_of(&d).iter().any(|x| x.id == e.id);
        if dir == Dir::In {
            if mine && !self.record_from(&d, Some(e)).0.is_empty() { line(ui); self.from_row(ui, &d, Some(e)); }
        } else if mine {
            let (names, cur, does) = self.play_through(&d, e);
            if names.len() > 1 {
                line(ui);
                let now = names[cur].0.clone();
                if let Some(i) = w::row(ui, &p, Some("AudioInputStereoMinijack"), "Play through", Some("Which socket or speaker"), 290.0, |ui| w::dropdown(ui, ("port", &e.id), 290.0, &now, &names)).filter(|i| *i != cur) { self.pick_end(&d, Some(e), dir, &does[i]); }
            }
            // only where the speaker setup isn't on the same page (the user may have moved Output elsewhere)
            if Some(&self.page) != self.catalog.speakers.as_ref() && self.page != "@speakers" { self.speakers_row(ui, &d, e, line); }
        }
        if !e.formats.is_empty() {
            line(ui);
            let names: Vec<_> = e.formats.iter().map(|x| (x.name.clone(), x.available)).collect();
            let cur = e.formats.iter().find(|x| x.id == e.format).map_or(e.format.clone(), |x| x.name.clone());
            if let Some(i) = w::row(ui, &p, Some("Waveform"), "Quality", Some("Bit depth and sample rate"), 290.0, |ui| w::dropdown(ui, ("format", &e.id), 290.0, &cur, &names)) { self.system.run(Action::Format { endpoint: id.clone(), format: e.formats[i].id.clone() }); }
        }
        // the microphone in the headphones has its own block, "Hear yourself"
        let controls: Vec<_> = e.controls.iter().filter(|c| !(dir == Dir::Out && is_mic(&c.name))).collect();
        for c in &controls {
            let DriverKind::Switch(on) = &c.kind else { continue };
            line(ui);
            let mut x = *on;
            if w::row(ui, &p, Some("Tune"), &c.name, None, 50.0, |ui| w::switch(ui, &p, &mut x, &c.name).changed()) { self.system.run(Action::Driver { endpoint: id.clone(), control: c.id.clone(), value: x as u8 as f32 }); }
        }
        let levels: Vec<_> = controls.iter().filter(|c| matches!(c.kind, DriverKind::Level { .. })).collect();
        if levels.is_empty() { return; }
        line(ui);
        w::strips(ui, &p, levels.len(), |ui, i| {
            let DriverKind::Level { db, min, max, step } = &levels[i].kind else { return };
            let mut x = *db as f64;
            let s = w::Strip { icon: "Tune", label: &levels[i].name, hint: None, on: true, enabled: true, range: Range { min: *min as f64, max: *max as f64, step: (*step as f64).max(0.1) }, unit: "dB", note: None, level: None, decibels: false, shine: false, button: None };
            if w::strip(ui, &p, &s, &mut x).0 { self.system.run(Action::Driver { endpoint: id.clone(), control: levels[i].id.clone(), value: x as f32 }); }
        });
    }

    // ================================================================ Equalizer & effects
    pub fn effects_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, &self.called("@effects", "Equalizer & effects"), "Added by this computer, so they work with every device, even one without effects of its own.");
        ui.add_space(12.0);
        match self.fx.clone() {
            Support::Yes => {}
            Support::No(m) => { w::card(ui, &p, |ui| w::para(ui, &p, &m)); return; }
            Support::NeedsApo => {
                w::card(ui, &p, |ui| {
                    w::label(ui, "One free helper is needed", semi(16.0), p.text);
                    w::para(ui, &p, "Windows doesn't let apps change the sound of other apps. Equalizer APO, a free and widely used add-on, does. Install it, tick your device in its list and restart Windows. After that AudioDeck controls it and you never need to open it.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if w::button(ui, &p, "Get Equalizer APO", Some("OpenInNew"), true).clicked() { ui.ctx().open_url(OpenUrl::new_tab("https://equalizerapo.com")); }
                        if w::button(ui, &p, "I've installed it", Some("Refresh"), false).clicked() { self.fx = effects::support(); }
                    });
                });
                return;
            }
        }
        if self.endpoints_of(&d).is_empty() { w::card(ui, &p, |ui| w::para(ui, &p, "This device isn't in use right now.")); return; }
        self.blocks(ui, "@effects");
    }
    /// Listen or Recording, which output or input, and all sound or one app (Linux).
    fn fx_picker(&mut self, ui: &mut Ui, d: &Device, list: &[Endpoint], e: &Endpoint) {
        let p = self.pal.clone();
        let dir = e.dir;
        let mine: Vec<&Endpoint> = list.iter().filter(|x| x.dir == dir).collect();
        let pick = self.pages.fx.get(&d.key).cloned();
        let now = mine.iter().find(|x| Some(&x.id) == pick.as_ref()).or(mine.iter().find(|x| x.default)).or(mine.first()).map(|x| x.id.clone()).unwrap_or_default();
        let dirs: Vec<Dir> = [Dir::Out, Dir::In].into_iter().filter(|x| list.iter().any(|e| e.dir == *x)).collect();
        if dirs.len() > 1 {
            let segs = [Seg { label: "Listen", icon: Some("Speaker"), on: dir == Dir::Out }, Seg { label: "Recording", icon: Some("Microphone"), on: dir == Dir::In }];
            let width = w::segmented_width(ui, &segs);
            if let Some(i) = w::segmented(ui, &p, width, &segs) {
                let to = dirs[i.min(dirs.len() - 1)];
                if let Some(x) = list.iter().find(|x| x.dir == to && x.default).or(list.iter().find(|x| x.dir == to)) { self.pages.fx.insert(d.key.clone(), x.id.clone()); }
            }
            ui.add_space(10.0);
        }
        // the apps that play (or record) now, and those that have an equalizer of their own
        let mut apps: Vec<String> = if cfg!(target_os = "linux") { self.st.apps.iter().filter(|a| a.dir == dir).map(|a| a.name.clone()).collect() } else { vec![] };
        let prefix = effects::app_key(dir, "");
        if cfg!(target_os = "linux") { apps.extend(self.set.effects.keys().filter_map(|k| k.strip_prefix(&prefix)).map(String::from)); }
        apps.sort_by_key(|x| x.to_lowercase());
        apps.dedup();
        if mine.len() < 2 && apps.is_empty() { return; }
        ui.horizontal_wrapped(|ui| {
            if mine.len() > 1 {
                w::label(ui, if dir == Dir::Out { "Output" } else { "Input" }, body(13.0), p.text2);
                let names: Vec<_> = mine.iter().map(|x| (x.name.clone(), true)).collect();
                let cur = mine.iter().find(|x| x.id == now).map_or(String::new(), |x| x.name.clone());
                if let Some(i) = w::dropdown(ui, ("fx-to", dir == Dir::Out), 320.0, &cur, &names) { self.pages.fx.insert(d.key.clone(), mine[i].id.clone()); }
                ui.add_space(16.0);
            }
            if !apps.is_empty() {
                let slot = format!("{}|{:?}", d.key, dir);
                w::label(ui, "Equalizer for", body(13.0), p.text2);
                let all = if dir == Dir::Out { "All sound" } else { "Everything recorded" };
                let mut names = vec![(all.to_string(), true)];
                names.extend(apps.iter().map(|a| (if self.set.effects.get(&effects::app_key(dir, a)).is_some_and(|c| c.on) { format!("{a} · own equalizer on") } else { a.clone() }, true)));
                let cur = self.pages.fx_app.get(&slot).cloned().unwrap_or_else(|| all.to_string());
                if let Some(i) = w::dropdown(ui, ("fx-app", dir == Dir::Out), 280.0, &cur, &names) {
                    if i == 0 { self.pages.fx_app.remove(&slot); } else { self.pages.fx_app.insert(slot, apps[i - 1].clone()); }
                }
            }
        });
        if !effects::is_app(e) { ui.add_space(10.0); return; }
        ui.add_space(6.0);
        w::caption(ui, &p, if dir == Dir::Out { "Only this app's sound, on its way to where sound plays by default. The equalizer for all sound still comes after it." } else { "Only what this app records, after the equalizer for everything recorded." });
        ui.add_space(10.0);
    }
    /// The output or input whose effects are shown, and its effects.
    pub fn fx_now(&self) -> Option<(Endpoint, String, Chain)> {
        let d = self.dev.as_ref()?;
        let list = self.endpoints_of(d);
        let pick = self.pages.fx.get(&d.key);
        let e = list.iter().find(|e| Some(&e.id) == pick).or(list.iter().find(|e| e.default)).or(list.first())?.clone();
        // one app's own equalizer, if one is picked
        if let Some(app) = self.pages.fx_app.get(&format!("{}|{:?}", d.key, e.dir)).filter(|_| cfg!(target_os = "linux")) {
            let key = effects::app_key(e.dir, app);
            let c = self.set.effects.get(&key).cloned().unwrap_or_default();
            return Some((effects::app_endpoint(&key)?, key, c));
        }
        let key = effects::key(&e);
        let c = self.set.effects.get(&key).cloned().unwrap_or_default();
        Some((e, key, c))
    }
    pub fn fx_block(&mut self, ui: &mut Ui, id: &str) {
        let p = self.pal.clone();
        let (Some(d), Some((e, key, old))) = (self.dev.clone(), self.fx_now()) else { return };
        let list = self.endpoints_of(&d);
        let mut c = old.clone();
        let out = e.dir == Dir::Out;
        match id {
            "@effects/switch" => {
                if !self.edit.on { ui.add_space(8.0); }
                self.fx_picker(ui, &d, &list, &e);
                w::hero(ui, &p, |ui| w::row(ui, &p, Some("Equalizer"), if c.on { "Effects are on" } else { "Effects are off" }, Some(if cfg!(windows) { "They stay on when AudioDeck is closed." } else { "They stay on when AudioDeck is closed, and after a restart." }), 50.0, |ui| w::switch(ui, &p, &mut c.on, "Effects")));
            }
            _ => {
                if !c.on { ui.multiply_opacity(0.6); }
                match id {
                    "@effects/mic" => self.noise_effects(ui, &mut c, &e),
                    "@effects/eq" => { self.head(ui, id, "Equalizer", None); w::card(ui, &p, |ui| self.equalizer(ui, &mut c, &key, &e)); }
                    _ => {
                        self.head(ui, id, if out { "Tone and level" } else { "Level" }, None);
                        w::card(ui, &p, |ui| {
                            let lower = c.headroom();
                            let mut list = vec![("VolumeHigh", "Level", "Evens out the volume when you compare with and without effects", &mut c.preamp)];
                            if out { list.splice(0..0, [("SineWave", "Bass", "Deeper, fuller low notes", &mut c.bass), ("ChartBellCurve", "Clarity", "Crisper voices and cymbals", &mut c.treble)]); }
                            w::strips(ui, &p, list.len(), |ui, i| {
                                let (icon, label, hint, v) = &mut list[i];
                                let mut x = **v as f64;
                                let s = w::Strip { icon, label, hint: Some(hint), on: true, enabled: true, range: Range { min: -12.0, max: 12.0, step: 0.5 }, unit: "dB", note: None, level: None, decibels: false, shine: false, button: None };
                                if w::strip(ui, &p, &s, &mut x).0 { **v = x as f32; }
                            });
                            if lower < -0.1 { w::caption(ui, &p, &format!("AudioDeck lowers the signal by {:.1} dB on its own, so boosted parts can't distort.", -lower)); }
                        });
                    }
                }
            }
        }
        if c != old {
            // touching a setting switches the effects on: that's what people expect
            if !c.on && c.on == old.on { c.on = true; }
            self.set.effects.insert(key, c);
            self.save();
        }
    }

    fn noise_effects(&mut self, ui: &mut Ui, c: &mut Chain, e: &Endpoint) {
        let p = self.pal.clone();
        let mic = e.dir == Dir::In;
        self.head(ui, "@effects/mic", "Noise", None);
        w::card(ui, &p, |ui| {
            // off values, what they start with, and what they do
            let mut list = vec![];
            if effects::can_cancel_noise() {
                let about = if mic { "Takes fans, keyboards and street noise out while you talk, so others hear only your voice." }
                    else if effects::is_app(e) { "Takes the noise around voices out of this app, for calls and videos. Not for music: it loses detail." }
                    else { "Takes the noise around voices out of what you hear, for calls and videos. Music loses detail: pick only your call app under \"Equalizer for\"." };
                list.push(("AccountVoice", "Noise cancellation", about, "%", Range { min: 10.0, max: 100.0, step: 5.0 }, 0.0, 90.0, &mut c.noise));
            }
            if mic { list.push(("SineWave", "Cut rumble", "Removes desk bumps, wind and hum below your voice", "Hz", Range { min: 40.0, max: 250.0, step: 5.0 }, 0.0, 90.0, &mut c.low_cut)); }
            if mic && cfg!(target_os = "linux") { list.insert(list.len() - 1, ("MicrophoneOff", "Noise gate", "Silence when you aren't talking: no fan, keyboard or room noise. The level is how loud you must be to be heard.", "dB", Range { min: -70.0, max: -20.0, step: 1.0 }, -90.0, -45.0, &mut c.gate)); }
            let texts: Vec<_> = list.iter().map(|x| (x.0, x.1, x.2)).collect();
            // sliders have room for the explanation themselves
            let both = p.look != Look::Slider;
            let count = list.len();
            let mut draw = |ui: &mut Ui, i: Option<usize>| match i {
                Some(i) => {
                    let (icon, label, hint, unit, range, off, start, v) = &mut list[i];
                    let on = **v > *off;
                    let mut x = if on { **v } else { *start } as f64;
                    let s = w::Strip { icon, label, hint: Some(hint), on, enabled: true, range: *range, unit, note: None, level: None, decibels: false, shine: false, button: Some((if on { "On" } else { "Off" }, on, true)) };
                    let (changed, clicked) = w::strip(ui, &p, &s, &mut x);
                    if clicked { **v = if on { *off } else { *start }; } else if changed { **v = x as f32; }
                }
                None => for (i, (icon, name, text)) in texts.iter().enumerate() { if i > 0 { w::separator(ui, &p); } w::row(ui, &p, Some(icon), name, Some(text), 0.0, |_| {}); },
            };
            if both { w::strips_and(ui, &p, count, draw); } else { w::strips(ui, &p, count, |ui, i| draw(ui, Some(i))); }
        });
    }

    fn equalizer(&mut self, ui: &mut Ui, c: &mut Chain, key: &str, e: &Endpoint) {
        let p = self.pal.clone();
        // Basic: ten fixed bands and presets. Expert: any bands, over the live spectrum
        let segs = [Seg { label: "Basic", icon: Some("Tune"), on: !c.expert }, Seg { label: "Expert", icon: Some("ChartBellCurveCumulative"), on: c.expert }];
        if let Some(i) = w::segmented(ui, &p, w::segmented_width(ui, &segs), &segs) {
            c.expert = i == 1;
            // the first time, expert starts from what basic was set to
            if c.expert && c.custom.is_empty() { c.custom = effects::BANDS.iter().zip(c.bands).map(|(f, g)| effects::Band { freq: *f, gain: g, q: 1.41, ..Default::default() }).collect(); }
            if c.expert && c.right_custom.is_empty() { c.right_custom = effects::BANDS.iter().zip(c.right_bands).map(|(f, g)| effects::Band { freq: *f, gain: g, q: 1.41, ..Default::default() }).collect(); }
        }
        // left and right apart, like eqMac Pro: the right side is shown by swapping it in, and swapped back after
        if e.channels.len() > 1 {
            ui.add_space(6.0);
            let sides = [Seg { label: "Left and right together", icon: None, on: !c.split }, Seg { label: "Left", icon: None, on: c.split && !self.pages.eq_right }, Seg { label: "Right", icon: None, on: c.split && self.pages.eq_right }];
            if let Some(i) = w::segmented(ui, &p, w::segmented_width(ui, &sides), &sides) {
                // the first time apart, the right side starts as a copy of what both had
                if i > 0 && !c.split && c.right_bands == [0.0; 10] && c.right_custom.is_empty() { (c.right_bands, c.right_custom) = (c.bands, c.custom.clone()); }
                c.split = i > 0;
                self.pages.eq_right = i == 2;
            }
        }
        ui.add_space(8.0);
        let right = c.split && self.pages.eq_right;
        if right { c.swap_sides(); }
        self.equalizer_side(ui, c, key, e);
        if right { c.swap_sides(); }
    }
    fn equalizer_side(&mut self, ui: &mut Ui, c: &mut Chain, key: &str, e: &Endpoint) {
        let p = self.pal.clone();
        if c.expert { ui.push_id(key, |ui| self.expert_eq(ui, c, e)); return; }
        let all: Vec<(String, [f32; 10])> = PRESETS.iter().map(|x| (x.0.to_string(), x.1)).chain(self.set.my_presets.iter().cloned()).collect();
        let cur = all.iter().find(|x| x.1 == c.bands).map_or("Custom".to_string(), |x| x.0.clone());
        ui.horizontal(|ui| {
            w::label(ui, "Preset", body(13.0), p.text2);
            let names: Vec<_> = all.iter().map(|x| (x.0.clone(), true)).collect();
            if let Some(i) = w::dropdown(ui, "fx-preset", if ui.available_width() < 480.0 { 120.0 } else { 190.0 }, &cur, &names) { c.bands = all[i].1; }
            if cur == "Custom" {
                let r = ui.add(TextEdit::singleline(&mut self.pages.preset_name).hint_text("Name it to keep it").desired_width(150.0).margin(Margin::symmetric(10, 8)));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let name = self.pages.preset_name.trim().to_string();
                if (w::button(ui, &p, "Save", Some("ContentSave"), false).clicked() || enter) && !name.is_empty() {
                    if PRESETS.iter().any(|x| x.0.eq_ignore_ascii_case(&name)) { self.toast("That name belongs to a built-in preset", true); } else {
                        self.set.my_presets.retain(|x| x.0 != name);
                        self.set.my_presets.push((name, c.bands));
                        self.pages.preset_name.clear();
                        self.save();
                    }
                }
            } else if self.set.my_presets.iter().any(|x| x.0 == cur) && w::button(ui, &p, "Delete", Some("TrashCanOutline"), false).clicked() { self.set.my_presets.retain(|x| x.0 != cur); self.save(); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if w::button(ui, &p, "Reset", Some("Restore"), false).clicked() { c.bands = [0.0; 10]; });
        });
        let mut g: Vec<f64> = c.bands.iter().map(|x| *x as f64).collect();
        let labels: Vec<String> = BAND_LABELS.iter().map(|s| s.to_string()).collect();
        let live = self.live_spectrum(ui, e);
        if let Some(i) = ui.push_id(key, |ui| w::eq_graph_over(ui, &p, 280.0, &mut g, &labels, 12.0, c.on, &live)).inner { c.bands[i] = g[i] as f32; }
    }

    // ================================================================ Apps
    /// Only when no device is open; otherwise the apps are on the device's Mixer page.
    pub fn apps_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Apps", "How loud each app is, and where it plays.");
        self.app_list(ui, true);
    }
    /// The card's inputs, heard and recorded, then every app that plays or records.
    pub fn mixer_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, &self.called(crate::mixer::PAGE, "Mixer"), &self.panels.get(crate::mixer::PAGE).and_then(|x| x.subtitle.clone()).unwrap_or_else(|| format!("{}: what is heard and recorded, and every app that plays.", d.title)));
        ui.add_space(14.0);
        // Playback or Recording, like the Equalizer's Listen and Recording
        if !self.edit.on {
            let segs = [Seg { label: "Playback", icon: Some("Speaker"), on: !self.pages.mix_rec }, Seg { label: "Recording", icon: Some("Microphone"), on: self.pages.mix_rec }];
            let width = w::segmented_width(ui, &segs);
            if let Some(i) = w::segmented(ui, &p, width, &segs) { self.pages.mix_rec = i == 1; }
            ui.add_space(6.0);
        }
        self.blocks(ui, crate::mixer::PAGE);
    }
    /// The Mixer, like the device's own: Playback and Recording, each a row of strips with its own level and On.
    /// Playback: the main volume first, then each input as the device plays it through, then every app.
    /// Recording: the recording level first, then each input as the device records it, then every app (into the
    /// "AudioDeck mix" input) and the apps that record. Heard and recorded are set apart, for inputs and apps alike.
    pub fn mix_strips(&mut self, ui: &mut Ui, id: &str) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        let play = id == "@mixer/heard";
        let title = if play { crate::mixer::HEARD } else { crate::mixer::RECORDED };
        self.head(ui, id, title, None);
        enum It { Master(Endpoint), Listen(Endpoint), App(system::App), Recorder(system::App) }
        let linux = cfg!(target_os = "linux");
        let ends = self.endpoints_of(&d);
        let ins: Vec<Endpoint> = ends.iter().filter(|e| e.dir == Dir::In).cloned().collect();
        let apps = self.st.apps.clone();
        let named: Vec<String> = self.catalog.blocks.iter().filter(|(k, b)| k.starts_with("@mixer/") && k.as_str() != id && b.name == title).map(|x| x.0.clone()).collect();
        let named: Vec<String> = named.into_iter().filter(|k| self.block_shows(k)).collect();
        let mut items: Vec<It> = vec![];
        if play {
            items.extend(ends.iter().filter(|e| e.dir == Dir::Out).cloned().map(It::Master));
            // a device without its own mixer: the computer plays its input through
            if linux && named.is_empty() { items.extend(ins.iter().cloned().map(It::Listen)); }
            // the device's own inputs that Linux's driver doesn't offer yet: there, greyed out, until an update brings them
            items.extend(apps.iter().filter(|a| a.dir == Dir::Out).cloned().map(It::App));
        } else {
            items.extend(ins.iter().cloned().map(It::Master));
            if linux { items.extend(apps.iter().filter(|a| a.dir == Dir::Out && !a.node.is_empty()).cloned().map(It::App)); }
            items.extend(apps.iter().filter(|a| a.dir == Dir::In).cloned().map(It::Recorder));
        }
        // each strip has a name that lasts, for the user's order and the ones they took off
        let sid = |it: &It| match it {
            It::Master(e) => format!("strip:level:{}", e.id), It::Listen(e) => format!("strip:listen:{}", e.id),
            It::App(a) if play => format!("strip:app:{}", a.name), It::App(a) => format!("strip:rec:{}", a.name), It::Recorder(a) => format!("strip:recorder:{}", a.name),
        };
        let key = format!("block/{id}");
        let ids: Vec<String> = items.iter().map(sid).collect();
        let order = self.layout.view(&key, &ids);
        let items: Vec<(String, It)> = items.into_iter().zip(ids).map(|(it, s)| (s, it)).collect();
        let to: Vec<Endpoint> = self.st.endpoints.iter().filter(|e| e.dir == Dir::Out).cloned().collect();
        let worn = d.kind.worn();
        let mut strips: Vec<w::Extra> = vec![];
        let mut names: Vec<(String, String)> = vec![];
        for (s, it) in &items {
            let mut x = match it {
                It::Master(e) => {
                    let v = e.volume() as f64 * 100.0;
                    let out = e.dir == Dir::Out;
                    let label = match (out, ends.iter().filter(|x| x.dir == e.dir).count() > 1) { (_, true) => e.name.clone(), (true, _) => if worn { "Headphones".into() } else { "Speakers".into() }, (false, _) => "Recording level".into() };
                    let choice = (!out && e.ports.len() > 1).then(|| (e.ports.iter().find(|x| x.id == e.port).map_or(String::new(), |x| x.name.clone()), e.ports.iter().map(|x| (x.name.clone(), x.available)).collect()));
                    w::Extra { id: e.id.clone(), icon: if out { volume_icon(e.volume(), e.muted) } else if e.muted { "MicrophoneOff" } else { "Microphone" }, label, hint: None, on: !e.muted, enabled: true,
                        max: if v > 100.5 { 150.0 } else { self.top() }, value: v, level: self.loudness(e, None), decibels: linux, button: (if e.muted { "Muted" } else { "On" }.into(), !e.muted), choice, first: true, group: HARDWARE }
                }
                It::Listen(e) => {
                    let (on, level) = self.set.listen.get(&e.id).copied().unwrap_or((false, 1.0));
                    w::Extra { id: format!("listen {}", e.id), icon: "Microphone", label: if ins.len() > 1 { e.name.clone() } else { "Microphone".into() }, hint: Some("Played through the speakers".into()), on, enabled: true,
                        max: 150.0, value: level as f64 * 100.0, level: self.loudness(e, None), decibels: false, button: (if on { "On" } else { "Off" }.into(), on), choice: None, first: false, group: HARDWARE }
                }
                It::App(a) if play => {
                    let v = a.volume as f64 * 100.0;
                    let choice = (a.movable && to.len() > 1).then(|| (to.iter().find(|e| e.id == a.endpoint).map_or("Default device".to_string(), |e| e.name.clone()), to.iter().map(|e| (e.name.clone(), true)).collect()));
                    w::Extra { id: format!("app {}", a.id), icon: volume_icon(a.volume, a.muted), label: a.name.clone(), hint: None, on: !a.muted, enabled: true, max: if v > 100.5 { 150.0 } else { 100.0 }, value: v,
                        level: self.app_loudness(a), decibels: linux, button: (if a.muted { "Muted" } else { "On" }.into(), !a.muted), choice, first: false, group: APPS }
                }
                It::App(a) => {
                    let on = self.set.rec_apps.contains(&a.name);
                    w::Extra { id: format!("rec {}", a.id), icon: "Apps", label: a.name.clone(), hint: Some("Recorded into the AudioDeck mix input, at the app's own volume".into()), on, enabled: false, max: 150.0f64.max(a.volume as f64 * 100.0), value: a.volume as f64 * 100.0,
                        level: self.app_loudness(a), decibels: linux, button: (if on { "On" } else { "Off" }.into(), on), choice: None, first: false, group: APPS }
                }
                It::Recorder(a) => {
                    let v = a.volume as f64 * 100.0;
                    w::Extra { id: format!("recorder {}", a.id), icon: if a.muted { "MicrophoneOff" } else { "Microphone" }, label: format!("{} records", a.name), hint: Some("How loud this app hears its microphone".into()), on: !a.muted, enabled: true,
                        max: if v > 100.5 { 150.0 } else { 100.0 }, value: v, level: self.app_loudness(a), decibels: linux, button: (if a.muted { "Muted" } else { "On" }.into(), !a.muted), choice: None, first: false, group: APPS }
                }
            };
            names.push((s.clone(), x.label.clone()));
            x.label = self.called(s, &x.label);
            x.id = s.clone();
            strips.push(x);
        }
        // all of them, also those taken off, so Edit's Elements can offer them back
        if self.edit.on { self.edit.strips.insert(key.clone(), names); }
        // then only those shown, in the user's order
        let mut both: Vec<((String, It), w::Extra)> = items.into_iter().zip(strips).filter(|((s, _), _)| order.contains(s)).collect();
        both.sort_by_key(|((s, _), _)| order.iter().position(|x| x == s));
        let (items, all): (Vec<(String, It)>, Vec<w::Extra>) = both.into_iter().unzip();
        // two blocks: the device's own (Hardware), then the computer's (Software / Apps)
        let (mut hw, mut sw): (Vec<(usize, w::Extra)>, Vec<(usize, w::Extra)>) = all.into_iter().enumerate().partition(|(_, s)| s.group != APPS);
        let (hw_at, mut strips): (Vec<usize>, Vec<w::Extra>) = std::mem::take(&mut hw).into_iter().unzip();
        let (sw_at, apps_strips): (Vec<usize>, Vec<w::Extra>) = std::mem::take(&mut sw).into_iter().unzip();
        let mut hits = vec![w::ExtraHit::default(); items.len()];
        let mut eq: Option<usize> = None;
        let mut hw_hits: Vec<w::ExtraHit> = vec![];
        let mut done = false;
        for k in &named {
            let give = if done { vec![] } else { std::mem::take(&mut strips) };
            let (spots, out, drawn) = self.with_ctx(|c| { c.extra = give; c.block(ui, k); (std::mem::take(&mut c.spots), std::mem::take(&mut c.extra_out), c.extra_drawn) });
            self.drawn.extend(spots);
            if drawn && !done { hw_hits = out; done = true; } else if !done { strips = self.with_ctx(|c| std::mem::take(&mut c.extra)); }
            ui.add_space(10.0);
        }
        if !done && !strips.is_empty() {
            hw_hits = vec![w::ExtraHit::default(); strips.len()];
            let mut rects = vec![Rect::NOTHING; strips.len()];
            let tags: Vec<&str> = strips.iter().map(|s| s.group).collect();
            w::card(ui, &p, |ui| w::mixed_tagged(ui, &p, &vec![(p.clone(), 1); strips.len()], &tags, |ui, i| rects[i] = ui.scope(|ui| hw_hits[i] = w::extra(ui, &p, &strips[i])).response.rect));
            if self.edit.on { self.drawn.extend(strips.iter().map(|s| s.id.clone()).zip(rects)); }
            ui.add_space(10.0);
        }
        for (i, h) in hw_at.iter().zip(hw_hits) { hits[*i] = h; }
        // the computer's block: every app, each with its own equalizer (Linux)
        if !apps_strips.is_empty() || linux {
            let n = apps_strips.len();
            let mut sw_hits = vec![w::ExtraHit::default(); n];
            let mut rects = vec![Rect::NOTHING; n];
            let tags = vec![APPS; n];
            let can_eq: Vec<bool> = sw_at.iter().map(|&i| linux && matches!(items[i].1, It::App(_))).collect();
            w::card(ui, &p, |ui| {
                if n == 0 { w::overline(ui, &p, APPS); ui.add_space(4.0); w::caption(ui, &p, if play { "No app is playing sound right now." } else { "No app is recording right now." }); return; }
                w::mixed_tagged(ui, &p, &vec![(p.clone(), 1); n], &tags, |ui, i| rects[i] = ui.scope(|ui| {
                    sw_hits[i] = w::extra(ui, &p, &apps_strips[i]);
                    if can_eq[i] {
                        let outer = w::strip_width(&p).unwrap_or(180.0);
                        ui.allocate_ui_with_layout(vec2(outer, 0.0), Layout::top_down(Align::Center), |ui| {
                            ui.set_width(outer);
                            ui.add_space(6.0);
                            if w::button_w(ui, &p, "Equalizer", Some("Equalizer"), false, Some(outer - 16.0)).clicked() { eq = Some(i); }
                        });
                    }
                }).response.rect);
            });
            if self.edit.on { self.drawn.extend(apps_strips.iter().map(|s| s.id.clone()).zip(rects)); }
            for (i, h) in sw_at.iter().zip(sw_hits) { hits[*i] = h; }
        }
        if let Some(i) = eq && let It::App(a) = &items[sw_at[i]].1 {
            // an app's own equalizer is on what it plays, also when it is recorded
            self.pages.fx_app.insert(format!("{}|{:?}", d.key, Dir::Out), a.name.clone());
            self.page = "@effects".into();
        }
        for ((_, it), h) in items.iter().zip(hits) {
            match it {
                It::Master(e) => {
                    if let Some(v) = h.value { self.system.run(Action::Volume { endpoint: e.id.clone(), dir: e.dir, channels: e.scaled(v as f32 / 100.0) }); }
                    if h.clicked { self.system.run(Action::Mute { endpoint: e.id.clone(), dir: e.dir, on: !e.muted }); }
                    if let Some(n) = h.pick { self.system.run(Action::Port { endpoint: e.id.clone(), dir: e.dir, port: e.ports[n].id.clone() }); }
                }
                It::Listen(e) => if h.value.is_some() || h.clicked {
                    let (on, level) = self.set.listen.get(&e.id).copied().unwrap_or((false, 1.0));
                    self.set.listen.insert(e.id.clone(), (on != h.clicked, h.value.map_or(level, |v| v as f32 / 100.0)));
                    self.save();
                },
                It::App(a) if play => {
                    if let Some(v) = h.value { self.system.run(Action::AppVolume { app: a.id.clone(), dir: Dir::Out, volume: v as f32 / 100.0 }); }
                    if h.clicked { self.system.run(Action::AppMute { app: a.id.clone(), dir: Dir::Out, on: !a.muted }); }
                    if let Some(n) = h.pick { self.system.run(Action::AppMove { app: a.id.clone(), dir: Dir::Out, endpoint: to[n].id.clone() }); }
                }
                It::App(a) => if h.clicked {
                    if !self.set.rec_apps.remove(&a.name) { self.set.rec_apps.insert(a.name.clone()); }
                    self.save();
                },
                It::Recorder(a) => {
                    if let Some(v) = h.value { self.system.run(Action::AppVolume { app: a.id.clone(), dir: Dir::In, volume: v as f32 / 100.0 }); }
                    if h.clicked { self.system.run(Action::AppMute { app: a.id.clone(), dir: Dir::In, on: !a.muted }); }
                }
            }
        }
        if !play && linux && !self.set.rec_apps.is_empty() {
            ui.add_space(6.0);
            w::caption(ui, &p, "Apps switched on here go into the \"AudioDeck mix\" input, while still playing where they play. Pick AudioDeck mix as the microphone in the app that records.");
        }
    }
    /// Every app as a strip, those that play and those that record. `titled`: each direction under its own heading.
    fn app_list(&mut self, ui: &mut Ui, titled: bool) {
        let p = self.pal.clone();
        if let Some(e) = self.st.error.clone() { ui.add_space(12.0); w::card(ui, &p, |ui| w::label(ui, &e, body(13.0), p.bad)); return; }
        let ends = self.st.endpoints.clone();
        let apps = self.st.apps.clone();
        for (dir, t, none) in [(Dir::Out, "What you hear", "No app is playing sound right now. Start some music or a video and it appears here."), (Dir::In, "What you record", "No app is recording right now.")] {
            let list: Vec<_> = apps.iter().filter(|a| a.dir == dir).collect();
            if titled { w::section(ui, &p, t, None); } else { if dir == Dir::In { ui.add_space(12.0); } w::caption(ui, &p, t); ui.add_space(4.0); }
            if list.is_empty() { w::card(ui, &p, |ui| w::caption(ui, &p, none)); continue; }
            let to: Vec<_> = ends.iter().filter(|e| e.dir == dir).collect();
            let names: Vec<_> = to.iter().map(|e| (e.name.clone(), true)).collect();
            // every app as one narrow strip in one card, like the channels of a mixing desk
            w::card(ui, &p, |ui| w::strips(ui, &p, list.len(), |ui, i| {
                let a = list[i];
                let mut v = a.volume as f64 * 100.0;
                let s = w::Strip { icon: volume_icon(a.volume, a.muted), label: &a.name, hint: None, on: !a.muted, enabled: true, range: Range { min: 0.0, max: if v > 100.5 { 150.0 } else { 100.0 }, step: 1.0 }, unit: "%", note: None, level: self.app_loudness(a), decibels: cfg!(target_os = "linux"), shine: false, button: Some((if a.muted { "Muted" } else { "On" }, !a.muted, true)) };
                ui.vertical(|ui| {
                    let (changed, clicked) = w::strip(ui, &p, &s, &mut v);
                    if changed { self.system.run(Action::AppVolume { app: a.id.clone(), dir, volume: v as f32 / 100.0 }); }
                    if clicked { self.system.run(Action::AppMute { app: a.id.clone(), dir, on: !a.muted }); }
                    if !a.movable { return; }
                    // where it plays, under its level
                    let cur = to.iter().find(|e| e.id == a.endpoint).map_or("Default device", |e| &e.name);
                    let width = w::strip_width(&p).map_or(ui.available_width().min(360.0), |x| x - 8.0);
                    ui.horizontal(|ui| {
                        if w::strip_width(&p).is_some() { ui.add_space(4.0); } else { ui.add_space(32.0); }
                        // held to the strip's width: a long device name is cut, not widening the strip
                        let room = ((width - 34.0) / 7.2).max(6.0) as usize;
                        let short = if cur.chars().count() > room { format!("{}…", cur.chars().take(room - 1).collect::<String>().trim_end()) } else { cur.to_string() };
                        let pick = ui.allocate_ui_with_layout(vec2(width, 30.0), Layout::left_to_right(Align::Center), |ui| { ui.set_max_width(width); w::dropdown(ui, ("to", &a.id), width, &short, &names) }).inner;
                        if let Some(i) = pick { self.system.run(Action::AppMove { app: a.id.clone(), dir, endpoint: to[i].id.clone() }); }
                    });
                    ui.add_space(4.0);
                });
            }));
        }
    }
    fn linked_head(&self, ui: &mut Ui, icon: &str, name: &str) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        w::icon_at(ui.painter(), pos2(r.left() + 11.0, r.center().y), icon, 20.0, self.pal.a);
        let mut job = text::LayoutJob::simple_singleline(name.into(), semi(15.0), self.pal.text);
        job.wrap = text::TextWrapping::truncate_at_width(r.width() - 30.0);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, self.pal.text);
    }

    // ================================================================ My devices
    pub fn devices_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "My devices", "Every sound device on this computer. They all work here, whatever the brand.");
        ui.add_space(12.0);
        let mut list = self.devices.clone();
        if let Some(d) = self.dev.clone().filter(|d| d.preview) { list.push(d); }
        if list.is_empty() { w::card(ui, &p, |ui| w::para(ui, &p, "No sound device found. Plug one in and it appears by itself.")); }
        for d in list { ui.push_id(&d.key, |ui| w::card(ui, &p, |ui| self.device_row(ui, &d))); ui.add_space(8.0); }

        self.network_devices(ui);
        w::section(ui, &p, "Device profiles", Some("Every device works without one. A profile adds what is special about a device, such as the effects inside a Sound Blaster. People make them and share them here."));
        w::card(ui, &p, |ui| {
            self.community(ui);
            if w::button(ui, &p, "Install a hardware file…", Some("FolderZipOutline"), false).clicked() {
                self.spawn(|| rfd::FileDialog::new().set_title("Install an AudioDeck profile").add_filter("AudioDeck profile", &["zip"]).pick_file().map(|f| std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| packs::install_zip(&b, None))), |a, r| match r {
                    None => {}
                    Some(Ok(id)) => { a.rescan(); a.toast(format!("Installed {id}"), false); }
                    Some(Err(e)) => a.toast(format!("That file isn't an AudioDeck profile: {e}"), true),
                });
            }
            w::caption(ui, &p, "Profiles are only settings and pictures, never programs, so they are safe to install.");
        });
        let mine: Vec<Profile> = self.lib.profiles.iter().filter(|x| x.source == "user").cloned().collect();
        if mine.is_empty() { return; }
        w::section(ui, &p, "Profiles you made or added", None);
        w::card(ui, &p, |ui| for (i, x) in mine.iter().enumerate() {
            if i > 0 { w::separator(ui, &p); }
            ui.push_id(&x.id, |ui| {
                let sure = self.pages.remove.as_ref() == Some(&x.id);
                let (remove, save, share) = w::row(ui, &p, None, &x.title(), Some(&if x.has_panels() { "Complete profile".into() } else { format!("{} settings learned", x.values.len()) }), 400.0, |ui| (w::button(ui, &p, if sure { "Really remove?" } else { "Remove" }, Some("TrashCanOutline"), sure).clicked(), w::button(ui, &p, "Hardware file…", Some("FolderZipOutline"), false).clicked(), w::button(ui, &p, "Share…", Some("ShareVariantOutline"), false).clicked()));
                if save { self.share(x, false); }
                if share { self.share(x, true); }
                if remove && !sure { self.pages.remove = Some(x.id.clone()); } else if remove { self.pages.remove = None; if let Err(e) = packs::uninstall(&x.id) { self.toast(e, true); } self.rescan(); }
            });
        });
        ui.add_space(4.0);
        w::caption(ui, &p, "A hardware file has what the device can do: its settings, commands and pictures. How you arranged its pages is a file of its own: click Edit, then Save layout.");
        w::caption(ui, &p, "Share has both in one. It saves the profile and opens AudioDeck's page on GitHub, where you add the file. You need a free GitHub account, and what you post there is public. Every profile is checked before it joins the library.");
    }

    fn device_row(&mut self, ui: &mut Ui, d: &Device) {
        let p = self.pal.clone();
        let ends = self.endpoints_of(d);
        let own = d.profile.as_ref().filter(|x| !x.is_template() && !x.transport().is_none_or(|t| t.kind == "none"));
        let current = self.dev.as_ref().is_some_and(|x| x.key == d.key);
        let mut what = d.kind.describe().to_string();
        if own.is_some() { what += " · with its own effects and settings"; }
        for e in ends.iter().filter(|e| e.default) { what += if e.dir == Dir::Out { " · you listen on this" } else { " · your microphone" }; }
        if d.preview { what = "Preview, not connected".into(); } else if ends.is_empty() && self.st.ready { what += " · not in use"; }
        if self.set.advanced { what += &format!("\n{}{}{}", d.key, d.hid.as_ref().map_or(String::new(), |h| format!(" · {h}")), d.profile.as_ref().map_or(String::new(), |x| format!(" · {} v{} ({})", x.id, x.version, x.source))); }
        let hit = w::row(ui, &p, Some(d.kind.icon()), &d.title, Some(&what), 110.0, |ui| w::button(ui, &p, "Open", Some("ArrowRight"), current).clicked());
        if hit { self.open(d.clone(), true); }
    }

    /// Saves the profile as a .zip. `everyone`: also opens the page where it is handed in to the library.
    pub fn share(&mut self, x: &Profile, everyone: bool) {
        let page = everyone.then(|| packs::hand_in_url(x));
        let x = x.clone();
        // the owner's picture, for a profile that has none
        if x.image.is_none() && x.variants.is_empty() && let Some(f) = self.set.prefs.get(&format!("{}:{}", x.id, crate::app::PICTURE)).filter(|f| !f.is_empty()).cloned() {
            match packs::set_image(&x, std::path::Path::new(&f)) { Ok(()) => self.rescan(), Err(e) => self.toast(e, true) }
        }
        if everyone && let Some(l) = self.set.prefs.get(&format!("{}:layout", x.id)).and_then(|t| serde_json::from_str(t).ok()) && let Err(e) = packs::set_layout(&x, &l) { self.toast(e, true); }
        self.spawn(move || {
            let name = format!("{}{}.zip", packs::clean(&x.title().replace(' ', "-"), "profile"), if everyone { ".audiodeck" } else { ".hardware" });
            rfd::FileDialog::new().set_title(if everyone { "Save the profile" } else { "Save the hardware file" }).set_file_name(name).save_file().map(|f| if everyone { packs::export_zip(&x) } else { packs::hardware_zip(&x) }.and_then(|b| std::fs::write(&f, b).map_err(|e| e.to_string())).map(|_| f))
        }, move |a, r| match r {
            None => {}
            Some(Ok(f)) => {
                let f = f.file_name().unwrap_or_default().to_string_lossy().to_string();
                a.toast(if page.is_some() { format!("Saved {f}. Now drag it into the page that opens in your browser.") } else { format!("Saved {f}. Send it to anyone with the same device.") }, false);
                if let Some(u) = page { a.ctx.open_url(OpenUrl::new_tab(u)); }
            }
            Some(Err(e)) => a.toast(e, true),
        });
    }

    fn community(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        if !self.set.check_community { return; }
        self.ask_library();
        ui.add(TextEdit::singleline(&mut self.pages.search).hint_text("Search the library, e.g. Sound Blaster").desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        let index = match &self.pages.packs {
            None => { w::caption(ui, &p, "Looking for profiles…"); return; }
            Some(Err(e)) => {
                let e = format!("The library can't be reached right now ({e}).");
                w::caption(ui, &p, &e);
                if w::button(ui, &p, "Try again", Some("Refresh"), false).clicked() { self.pages.asked = false; self.pages.packs = None; }
                w::separator(ui, &p);
                return;
            }
            Some(Ok(i)) => i.clone(),
        };
        let q = self.pages.search.trim().to_lowercase();
        let suits = |x: &packs::PackInfo| self.devices.iter().any(|d| d.hid.iter().chain(d.chip.iter()).any(|h| x.suits(h)));
        let mut list: Vec<_> = index.packs.iter().filter(|x| format!("{} {}", x.title, x.description.as_deref().unwrap_or("")).to_lowercase().contains(&q)).map(|x| (suits(x), x.clone())).collect();
        list.sort_by_key(|x| !x.0);
        if list.is_empty() { w::caption(ui, &p, "No profile matches."); }
        for (mine, x) in list.into_iter().take(30) {
            let have = self.lib.get(&x.id).map(|i| i.version.clone());
            let label = match &have { None => "Download", Some(v) if *v == x.version => "Installed", _ => "Update" };
            let about = format!("{}{:.1} MB · version {} · by {}", if mine { "For a device you have · " } else { "" }, x.size as f64 / 1e6, x.version, x.authors.join(", "));
            let hit = ui.push_id(&x.id, |ui| w::row(ui, &p, None, &x.title, Some(&about), 130.0, |ui| ui.add_enabled_ui(label != "Installed" && !self.pages.busy, |ui| w::button(ui, &p, label, Some("Download"), mine && label != "Installed").clicked()).inner)).inner;
            if hit { self.install_pack(x); }
        }
        w::separator(ui, &p);
    }

    // ================================================================ Device access (Linux)
    pub fn access_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let d = self.dev.clone();
        let name = d.as_ref().map_or("device".into(), |d| d.title.clone());
        title(ui, &p, "Device access", &format!("Let AudioDeck change the settings inside your {name}."));
        ui.add_space(14.0);
        #[cfg(windows)]
        { w::card(ui, &p, |ui| w::para(ui, &p, "Nothing to do: Windows lets AudioDeck talk to your device.")); return; }
        #[cfg(target_os = "linux")]
        w::card(ui, &p, |ui| {
            let Some(h) = d.as_ref().and_then(|d| d.hid.clone()) else { w::para(ui, &p, "Nothing to set up for this device."); return };
            if crate::access::allowed(&h) {
                ui.horizontal(|ui| { let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover()); w::icon_at(ui.painter(), r.center(), "CheckCircle", 28.0, p.good); w::label(ui, &format!("All set: AudioDeck can talk to your {name}."), semi(17.0), p.text); });
                if !matches!(self.status, Status::Ready) && w::button(ui, &p, "Connect now", Some("Refresh"), true).clicked() { self.refresh(); }
                return;
            }
            w::label(ui, "One-time permission needed", semi(17.0), p.text);
            w::para(ui, &p, &format!("Linux keeps apps away from USB devices unless you say otherwise. Volume and the equalizer already work; this is for the settings inside your {name}. It applies to this one device, and only for the person sitting at the computer."));
            ui.add_space(6.0);
            let busy = self.pages.busy;
            if ui.add_enabled_ui(!busy, |ui| w::button(ui, &p, if busy { "Waiting for your password…" } else { "Give permission" }, Some("ShieldCheckOutline"), true).clicked()).inner {
                self.pages.busy = true;
                let h2 = h.clone();
                self.spawn(move || { let r = crate::access::grant(&h2); std::thread::sleep(std::time::Duration::from_millis(900)); r }, |a, r| {
                    a.pages.busy = false;
                    a.pages.access_error = r.err();
                    if a.pages.access_error.is_none() { a.toast("Done. Your device is ready.", false); a.refresh(); if a.page == "@access" { a.page = a.home(); } }
                });
            }
            if let Some(e) = self.pages.access_error.clone() {
                w::separator(ui, &p);
                w::label(ui, &format!("{e} You can also do it by hand:"), semi(14.0), p.text);
                let cmd = crate::access::script(&h, true).unwrap_or_default();
                if w::button(ui, &p, "1. Copy the command", Some("ContentCopy"), false).clicked() { ui.ctx().copy_text(cmd.clone()); self.toast("Copied", false); }
                w::para(ui, &p, "2. Open the Terminal app, paste with Ctrl+Shift+V and press Enter.");
                w::para(ui, &p, "3. Type your password when asked (nothing shows while you type) and press Enter.");
                if self.set.advanced { ui.add(Label::new(RichText::new(cmd).monospace()).wrap()); }
            }
            w::caption(ui, &p, "Still not connecting afterwards? Unplug the device and plug it back in.");
        });
    }

    // ================================================================ Settings
    /// One colour for the whole app: the style's own, a ready one, or any other.
    fn colours(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let own = Palette::new(&self.skin).a;
        let now = self.accent();
        let ready = [("Red", 0xE4002B), ("Orange", 0xF26A1B), ("Gold", 0xE0A526), ("Green", 0x22B15A), ("Teal", 0x14B8A6), ("Blue", 0x2B7BFF), ("Purple", 0x8B5CF6), ("Pink", 0xEC4899)].map(|(n, c): (&str, u32)| { let [_, r, g, b] = c.to_be_bytes(); (n, Some(Color32::from_rgb(r, g, b))) });
        let mut pick = None;
        w::row(ui, &p, Some("Brush"), "Colour", Some("Pick one, or click the last field for any colour you like"), 382.0, |ui| ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (name, c) in std::iter::once(("The style's own colour", None)).chain(ready) {
                let (r, b) = ui.allocate_exact_size(Vec2::splat(33.0), Sense::click());
                let on = now == c;
                b.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
                ui.painter().circle(r.center(), 11.0, c.unwrap_or(own), Stroke::new(1.0, p.stroke));
                if c.is_none() { w::icon_at(ui.painter(), r.center(), "Restore", 14.0, Color32::WHITE); }
                if on || b.has_focus() { ui.painter().circle_stroke(r.center(), 14.5, Stroke::new(2.0, p.text)); }
                if b.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked() { pick = Some(c); }
            }
            let mut any = now.unwrap_or(own);
            ui.spacing_mut().interact_size = vec2(40.0, 26.0);
            if color_picker::color_edit_button_srgba(ui, &mut any, color_picker::Alpha::Opaque).on_hover_text("Any colour").changed() { pick = Some(Some(any)); }
        }));
        if let Some(c) = pick { self.pick_accent(c); }
    }

    pub fn settings_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Settings", "How the whole app looks and works. What belongs to one device is under Edit, at the top of the side panel.");
        // for the whole computer, not one device
        if self.st.clock.is_some() { self.clock(ui); }
        w::section(ui, &p, "Look", None);
        w::card(ui, &p, |ui| {
            let skins = self.skins.clone();
            let segs: Vec<_> = skins.iter().map(|s| Seg { label: &s.name, icon: None, on: s.id == self.skin.id }).collect();
            let width = w::segmented_width(ui, &segs).min(ui.available_width() * 0.6);
            if let Some(i) = w::row(ui, &p, Some("PaletteOutline"), "Style", Some("Light or dark, shapes and background of the whole app"), width, |ui| w::segmented(ui, &p, width, &segs)) { self.pick_skin(&skins[i].id); }
            w::separator(ui, &p);
            self.colours(ui);
            w::separator(ui, &p);
            w::row(ui, &p, Some("TuneVertical"), "Controls", Some("How every volume and effect looks, on every page and for every device"), 0.0, |_| {});
            ui.add_space(6.0);
            self.look_tiles(ui);
            w::separator(ui, &p);
            if w::row(ui, &p, Some("Equalizer"), "Show live sound levels", Some("The track of every volume lights up with the sound. AudioDeck listens only while they are on screen, and keeps nothing."), 50.0, |ui| w::switch(ui, &p, &mut self.set.meters, "Show live sound levels")).changed() { self.save(); }
            if let Some(x) = self.profile().filter(|x| x.variants.len() > 1 && self.dev.as_ref().is_some_and(|d| d.preview || !x.is_template())) {
                w::separator(ui, &p);
                let n = x.variants.len() as f32;
                w::row(ui, &p, Some("Brush"), &format!("Colour of your {}", x.model), Some("So the pictures match the one on your desk"), 42.0 * n, |ui| ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.variant_picker(ui)));
            }
        });
        let old = serde_json::to_string(&self.set).unwrap_or_default();
        if cfg!(target_os = "linux") {
            w::section(ui, &p, "Volume", None);
            w::card(ui, &p, |ui| w::row(ui, &p, Some("VolumeHigh"), "Allow volume above 100%", Some("For quiet recordings. Very loud settings can distort or hurt your ears."), 50.0, |ui| w::switch(ui, &p, &mut self.set.loud, "Allow volume above 100%")));
        }
        w::section(ui, &p, "More", None);
        w::card(ui, &p, |ui| {
            let mut tray = crate::tray::on();
            if w::row(ui, &p, Some("Tray"), "Show in the system tray", Some("Starts with your computer as a tray icon, without opening the window. Click the icon to open AudioDeck."), 50.0, |ui| w::switch(ui, &p, &mut tray, "Show in the system tray")).changed() { crate::tray::set(tray); }
            w::separator(ui, &p);
            w::row(ui, &p, Some("Download"), "Look for device profiles", Some("Gets the list of shared profiles from GitHub when AudioDeck starts. Nothing about your computer is sent."), 50.0, |ui| w::switch(ui, &p, &mut self.set.check_community, "Look for device profiles"));
            w::separator(ui, &p);
            w::row(ui, &p, Some("Radar"), "Show technical details", Some("Device ids, and developer tools for writing profiles"), 50.0, |ui| w::switch(ui, &p, &mut self.set.advanced, "Show technical details"));
        });
        if serde_json::to_string(&self.set).unwrap_or_default() != old { self.save(); }
        w::section(ui, &p, "About", None);
        w::card(ui, &p, |ui| {
            w::label(ui, &format!("AudioDeck {}", env!("AUDIODECK_VERSION")), semi(14.0), p.text);
            w::caption(ui, &p, "One control panel for every sound card, on Linux and Windows. Free software (MIT).");
            w::caption(ui, &p, "Made with egui (MIT), the Inter typeface (OFL) and Material Design Icons (Apache 2.0).");
        });
    }

    // ================================================================ Developer tools
    pub fn tools_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Developer tools", "Only for people who write device profiles. Everything here is also on the normal pages, with clear names. You can hide this page in Settings, under Show technical details.");
        w::section(ui, &p, "Installed profiles", None);
        let all = self.lib.profiles.clone();
        w::card(ui, &p, |ui| {
            for (i, x) in all.iter().enumerate() {
                if i > 0 { w::separator(ui, &p); }
                ui.push_id(&x.id, |ui| {
                    let problems = crate::profile::validate(x, |i| crate::icons::glyph(i).is_some());
                    let sub = format!("{} · v{} · {}{}", x.id, x.version, x.source, if problems.is_empty() { String::new() } else { format!("\n{}", problems.join("\n")) });
                    let (folder, view) = w::row(ui, &p, None, &x.title(), Some(&sub), 220.0, |ui| (w::button(ui, &p, "Folder", Some("FolderOpenOutline"), false).clicked(), w::button(ui, &p, "Preview", Some("EyeOutline"), false).clicked()));
                    if folder { open_path(&x.folder.to_string_lossy()); }
                    if view { self.open(Device::preview(x), true); }
                });
            }
            for e in self.lib.errors.clone() { w::label(ui, &e, body(12.5), p.bad); }
        });
        #[cfg(target_os = "linux")]
        if let Some(c) = self.dev.as_ref().and_then(|d| d.alsa_card) {
            w::section(ui, &p, "What the driver calls things", Some("The same switches and volumes as on the Mixer page and under Speakers, with the names Linux uses: kind, name, and what it is set to now. A profile needs these exact names."));
            w::card(ui, &p, |ui| {
                let mut names: Vec<_> = self.hub.defs.iter().filter(|(k, _)| k.starts_with(crate::mixer::PREFIX)).map(|(k, v)| format!("{:8} {:42} {}", match v.kind.as_str() { "bool" => "switch", "enum" => "choice", _ => "level" }, k.trim_start_matches(crate::mixer::PREFIX), self.hub.get(k).map(|x| x.text()).unwrap_or_default())).collect();
                names.insert(0, format!("Sound card number {c}"));
                ui.add(Label::new(RichText::new(names.join("\n")).monospace()).wrap());
            });
        }
        w::section(ui, &p, "USB console", Some("Sends raw packets to a device. They change real settings."));
        w::card(ui, &p, |ui| {
            let hids = crate::detect::hids();
            if hids.is_empty() { w::caption(ui, &p, "No USB control interface found."); return; }
            let t = &mut self.pages.tools;
            let names: Vec<_> = hids.iter().map(|h| (format!("{h}  {}", h.name), true)).collect();
            t.hid = t.hid.min(names.len() - 1);
            if let Some(i) = w::dropdown(ui, "hid", 420.0, &names[t.hid].0, &names) { t.hid = i; t.open = None; }
            ui.add(TextEdit::singleline(&mut t.packet).hint_text("Hex bytes, e.g. 26 01 96 09").font(TextStyle::Monospace).desired_width(420.0).margin(Margin::symmetric(10, 8)));
            ui.horizontal(|ui| {
                if w::button(ui, &p, "Listen", Some("Ear"), t.open.is_some()).clicked() { match crate::hid::Hid::open(&hids[t.hid].address) { Ok(h) => { t.open = Some(h); t.log.insert(0, "Listening".into()); } Err(e) => t.log.insert(0, e) } }
                if ui.add_enabled_ui(t.open.is_some(), |ui| w::button(ui, &p, "Send", Some("Send"), false).clicked()).inner {
                    let digits: String = t.packet.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
                    let bytes: Option<Vec<u8>> = (digits.is_ascii() && digits.len() % 2 == 0 && !digits.is_empty() && digits.len() <= 128).then(|| (0..digits.len() / 2).map(|i| u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).ok()).collect()).flatten();
                    match bytes { None => t.log.insert(0, "Not valid hex (at most 64 bytes)".into()), Some(b) => {
                        let mut r = vec![0u8; 65];
                        r[1..=b.len()].copy_from_slice(&b);
                        let res = t.open.as_ref().unwrap().send(&r);
                        t.log.insert(0, res.map_or_else(|e| e, |_| format!("OUT {}", crate::template::hex(&b))));
                    } }
                }
            });
            if let Some(h) = &t.open {
                while let Ok(Some(r)) = h.recv(std::time::Duration::ZERO) { t.log.insert(0, format!("IN  {}", crate::template::hex(&r))); }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            t.log.truncate(200);
            if !t.log.is_empty() { ScrollArea::vertical().max_height(220.0).show(ui, |ui| ui.add(Label::new(RichText::new(t.log.join("\n")).monospace()).wrap())); }
        });
        w::section(ui, &p, "Template tester", Some("What a command template in device.json turns into."));
        w::card(ui, &p, |ui| {
            let t = &mut self.pages.tools;
            if t.template.is_empty() { t.template = "20 00 16 0A D5 02 08 {id*2:u8} 20 {family:u8} {value:f32be}".into(); t.args = "id=9 family=150 value=1".into(); }
            for s in [&mut t.template, &mut t.args] { ui.add(TextEdit::singleline(s).font(TextStyle::Monospace).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8))); }
            let args = t.args.split_whitespace().filter_map(|a| a.split_once('=')).filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?))).collect();
            let (text, c) = match crate::template::encode(&t.template, &args) { Ok(b) => (crate::template::hex(&b), p.text), Err(e) => (e, p.bad) };
            ui.add(Label::new(RichText::new(text).monospace().color(c)).wrap());
        });
        w::section(ui, &p, "Files", Some("Edit any profile file and AudioDeck shows the change within two seconds."));
        w::card(ui, &p, |ui| {
            w::caption(ui, &p, "Library address (empty: AudioDeck's own)");
            if ui.add(TextEdit::singleline(&mut self.set.index_url).hint_text(packs::LIBRARY).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8))).changed() { self.pages.asked = false; self.pages.packs = None; self.save(); }
            ui.horizontal(|ui| for (s, r) in self.lib.roots.clone() { if w::button(ui, &p, &format!("Open {s} folder"), Some("FolderOpenOutline"), false).clicked() { let _ = std::fs::create_dir_all(&r); open_path(&r.to_string_lossy()); } });
        });
    }
}

/// A driver control for the microphone, as Windows names the parts: "Microphone level", "Mic mute"…
fn is_mic(name: &str) -> bool { let n = name.to_lowercase(); n.starts_with("mic") || n.contains(" mic") }
