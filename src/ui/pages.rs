//! Pages that work for every device: volume and setup, equalizer, apps, devices, access, settings and developer tools.

use super::theme::{Palette, body, bold, semi};
use super::{panels, phones as art};
use super::widgets::{self as w, PERCENT, Range, Seg, Spk};
use crate::app::App;
use crate::detect::{Device, Kind};
use crate::effects::{self, BAND_LABELS, Chain, PRESETS, Support};
use crate::packs::{self, PackIndex};
use crate::profile::Profile;
#[cfg(target_os = "linux")] use crate::session::Status;
use crate::speakers::{self, Socket};
use crate::system::{self, Action, Card, Dir, DriverKind, Endpoint};
use eframe::egui::*;
use std::collections::HashMap;

#[derive(Default)]
pub struct PageState {
    fx: HashMap<String, String>,
    preset_name: String,
    testing: Option<(String, usize)>,
    search: String,
    packs: Option<Result<PackIndex, String>>,
    asked: bool,
    busy: bool,
    access_error: Option<String>,
    remove: Option<String>,
    pub teach: super::teach::Teach,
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
    pub fn sound_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, &d.title, d.kind.describe());
        ui.add_space(14.0);
        if let Some(e) = self.st.error.clone() { w::card(ui, &p, |ui| { w::label(ui, "The computer's sound system isn't answering", semi(15.0), p.text); w::label(ui, &e, body(13.0), p.bad); }); }
        let list = self.endpoints_of(&d);
        if list.is_empty() && self.st.error.is_none() {
            let off = self.card_of(&d).is_some_and(|c| c.mode == "off");
            w::card(ui, &p, |ui| w::para(ui, &p, if off { "This device is switched off. Pick a mode below to use it." } else if !self.st.ready { "Looking…" } else if d.kind == Kind::Hdmi { "No monitor or TV with sound is connected to this card right now, or its mode is off." } else { "This device has no outputs or inputs in use right now." }));
        }
        for dir in [Dir::Out, Dir::In] {
            let mine: Vec<_> = list.iter().filter(|e| e.dir == dir).cloned().collect();
            if mine.is_empty() { continue; }
            w::section(ui, &p, if dir == Dir::Out { "Output" } else { "Input" }, None);
            for e in mine { ui.push_id(&e.id, |ui| w::card(ui, &p, |ui| self.endpoint(ui, &e))); ui.add_space(6.0); }
        }
        let Some(card) = self.card_of(&d).cloned() else { return };
        if card.modes.len() > 1 {
            w::section(ui, &p, "Mode", None);
            w::card(ui, &p, |ui| {
                let names: Vec<_> = card.modes.iter().map(|m| (if m.available { m.name.clone() } else { format!("{} (nothing connected)", m.name) }, true)).collect();
                let cur = card.modes.iter().position(|m| m.id == card.mode).map_or(card.mode.clone(), |i| names[i].0.clone());
                let pick = w::row(ui, &p, Some("SurroundSound"), "Speakers and microphones", Some("Stereo, surround or digital, and whether the inputs are on"), 380.0, |ui| w::dropdown(ui, "mode", 380.0, &cur, &names));
                if let Some(i) = pick { self.system.run(Action::Mode { card: card.id.clone(), mode: card.modes[i].id.clone() }); }
            });
        }
        if cfg!(windows) {
            w::section(ui, &p, "Windows", None);
            w::card(ui, &p, |ui| {
                let hit = w::row(ui, &p, Some("SurroundSound"), "More Windows options", Some("Spatial sound, enhancements and everything else Windows has for this device"), 190.0, |ui| w::button(ui, &p, "Open Windows sound", Some("OpenInNew"), false).clicked());
                if hit { let _ = std::process::Command::new("control").arg("mmsys.cpl").spawn(); }
            });
        }
        if let Some(c) = &self.st.clock {
            let c = c.clone();
            w::section(ui, &p, "Quality and delay", Some("For the whole computer, not only this device."));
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

    pub fn speakers_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, if d.kind == Kind::Headset { "Headphones & sockets" } else { "Speakers & sockets" }, &d.title);
        ui.add_space(14.0);
        let (list, card) = (self.endpoints_of(&d), self.card_of(&d).cloned());
        if let Some(c) = &card { self.speaker_setup(ui, &d, c, &list); }
        if !list.iter().any(|e| e.dir == Dir::Out) { w::card(ui, &p, |ui| w::para(ui, &p, if self.st.ready { "This device isn't playing sound right now. Its mode is on the Volume & setup page." } else { "Looking…" })); }
        self.sockets(ui, &d);
    }

    /// The speaker picture, for every card: pick a layout, then test and level each speaker.
    fn speaker_setup(&mut self, ui: &mut Ui, d: &Device, card: &Card, list: &[Endpoint]) {
        let p = self.pal.clone();
        let outs: Vec<_> = list.iter().filter(|e| e.dir == Dir::Out).collect();
        let Some(e) = outs.iter().max_by_key(|e| (e.speakers.len(), e.default)).map(|e| (*e).clone()) else { return };
        let modes: Vec<_> = card.modes.iter().filter_map(|m| speakers::parse(&m.id, m.available)).collect();
        let now = modes.iter().find(|m| m.id == card.mode).cloned();
        let set = now.as_ref().map_or_else(|| speakers::of_channels(&e.channels), |m| m.set);
        let socket = now.as_ref().map(|m| m.socket);
        let mut offered: Vec<u32> = if let Some(s) = socket { modes.iter().filter(|m| m.socket == s).map(|m| m.set).collect() } else { e.speakers.clone() };
        offered.push(set);
        offered.sort_by_key(|s| (s.count_ones(), *s));
        offered.dedup();
        let offer = offered.iter().fold(0, |a, b| a | b);
        let phones = (d.kind == Kind::Headset && offer == 0) || (socket.is_none_or(|s| s == Socket::Analog) && set == 0 && e.port.to_lowercase().contains("headphone"));
        // some devices switch between speakers and headphones themselves (Sound Blaster X7)
        let inside = self.panels.values().flat_map(|x| &x.sections).flat_map(|x| &x.controls).filter(|c| c.kind == "speakers").find_map(|c| self.hub.get(c.output.as_ref()?)).is_some_and(|v| v.text().eq_ignore_ascii_case("headphones"));
        let phones = phones || (inside && socket.is_none_or(|s| s == Socket::Analog));
        let mut sockets: Vec<Socket> = vec![];
        for m in &modes { if !sockets.contains(&m.socket) { sockets.push(m.socket); } }
        sockets.sort_by_key(|s| match s { Socket::Analog => 0, Socket::Digital => 1, Socket::Hdmi(n) => 2 + n });
        let jacks = self.jacks_of(d);
        let socket_name = |s: &Socket| match s {
            Socket::Analog if phones || d.kind == Kind::Headset => "Headphones".to_string(), Socket::Analog => "Speakers".into(), Socket::Digital => "Optical / coaxial".into(),
            Socket::Hdmi(n) => jacks.iter().filter(|j| j.digital).nth(*n).map_or_else(|| format!("HDMI {}", n + 1), |j| j.name.clone()),
        };
        let kind = self.phones();
        let trim = d.profile.as_ref().and_then(|x| self.variant(x)).and_then(|v| v.colors.get(1)).and_then(|x| super::theme::parse_color(x)).unwrap_or(art::GOLD);
        let mut want: Option<(Option<Socket>, u32)> = None;
        let own = self.panels.contains_key("speakers");
        w::section(ui, &p, if phones { "Headphones" } else { "Speaker setup" }, Some(if phones { "Check the left and right side and set their levels." } else if own { "What the computer sends to this device. What the device does with it is on its own Speakers page." } else { "Tell the computer which speakers you have, and check that each one works." }));
        w::card(ui, &p, |ui| {
            if sockets.len() > 1 && socket.is_some() {
                let names: Vec<_> = sockets.iter().map(socket_name).collect();
                let items: Vec<_> = sockets.iter().zip(&names).map(|(s, n)| Seg { label: n, icon: Some(match s { Socket::Analog if n == "Headphones" => "Headphones", Socket::Analog => "SpeakerMultiple", Socket::Digital => "Toslink", _ => "Television" }), on: socket == Some(*s) }).collect();
                let width = w::segmented_width(ui, &items).min(ui.available_width());
                if let Some(i) = w::segmented(ui, &p, width, &items) {
                    // keep the layout if the other socket can do it
                    let there = |x: u32| modes.iter().any(|m| m.socket == sockets[i] && m.set == x);
                    want = Some((Some(sockets[i]), if there(set) { set } else { 0 }));
                }
                ui.add_space(8.0);
            }
            let side = 250.0;
            let map_w = (ui.available_width() - side - 16.0).max(300.0);
            ui.horizontal_top(|ui| {
                if phones {
                    let (own, playing) = (self.phones_picture(), self.testing_side());
                    if let Some(side) = art::show(ui, &p, &mut self.images, map_w, kind, own.as_ref(), false, trim, playing) { self.test_side(side); }
                }
                else if let Some(s) = w::speaker_map(ui, &p, map_w, set + 1, offer, &mut self.speaker) { want = speakers::toggled(&offered, set, s.bit()).map(|x| (socket, x)); }
                ui.vertical(|ui| {
                    w::overline(ui, &p, if phones { "Headphones" } else { "Speaker layout" });
                    w::label(ui, &if phones { kind.name().into() } else { w::layout_name(set + 1) }, bold(if phones { 34.0 } else { 40.0 }), p.a);
                    if phones && let Some(k) = panels::phone_kinds(ui, &p, side - 10.0, kind) { self.set_pref("headphoneType", k.id().into()); }
                    if !phones { w::label(ui, w::layout_text(set + 1), semi(15.0), p.text); }
                    if offered.len() > 1 {
                        let names: Vec<_> = offered.iter().map(|s| (format!("{}  ·  {}", w::layout_name(s + 1), w::layout_text(s + 1)), true)).collect();
                        let cur = offered.iter().position(|s| *s == set).unwrap_or(0);
                        if let Some(i) = w::dropdown(ui, "speaker layout", side - 10.0, &names[cur].0, &names) { want = Some((socket, offered[i])); }
                        w::caption(ui, &p, if phones { "Pick a surround layout here if you also have speakers on this card." } else { "Click a speaker to add or remove it. Click a front speaker, or right-click any speaker, to test it and set its level." });
                    } else if !phones { w::caption(ui, &p, "Click a speaker to test it and set its level."); if !sockets.is_empty() { w::caption(ui, &p, "This output plays in stereo only."); } }
                    let chosen = if phones { None } else { self.speaker.filter(|s| w::present(set + 1, *s)) };
                    let test: Vec<Spk> = match chosen { Some(s) => vec![s], None if phones => vec![Spk::FL, Spk::FR], None => vec![] };
                    for s in test {
                        let name = w::SPOTS.iter().find(|x| x.0 == s).unwrap().4;
                        let Some(i) = e.channels.iter().position(|c| c.0 == name) else { continue };
                        ui.add_space(8.0);
                        w::label(ui, if phones { if s == Spk::FL { "Left ear" } else { "Right ear" } } else { name }, semi(14.5), p.text);
                        let mut v = e.channels[i].1 as f64 * 100.0;
                        ui.horizontal(|ui| {
                            if w::slider(ui, &p, side - 65.0, &mut v, &PERCENT, &format!("Level of {name}")).changed() {
                                let mut c: Vec<f32> = e.channels.iter().map(|c| c.1).collect();
                                c[i] = v as f32 / 100.0;
                                self.system.run(Action::Volume { endpoint: e.id.clone(), dir: Dir::Out, channels: c });
                            }
                            percent(ui, &p, v);
                        });
                        self.test_button(ui, &e, i, "Play test sound");
                    }
                    if phones {
                        ui.add_space(8.0);
                        if w::button(ui, &p, "Use my own picture…", Some("ImageOutline"), false).clicked() { self.pick_phones_picture(kind); }
                        if self.phones_picture().is_some() && w::button(ui, &p, "Use the drawing", Some("Draw"), false).clicked() { self.set_pref(kind.picture_key(), String::new()); }
                    }
                });
            });
        });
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
    fn sockets(&mut self, ui: &mut Ui, d: &Device) {
        let p = self.pal.clone();
        let all = self.jacks_of(d);
        if all.is_empty() { return; }
        let senses = all.iter().any(|j| j.plugged.is_some());
        w::section(ui, &p, "Sockets", Some(if senses { "Changes as you plug things in or pull them out." } else { "This device doesn't tell the computer what is plugged in, so these are only listed." }));
        w::card(ui, &p, |ui| {
            let mut places: Vec<&str> = vec![];
            for j in &all { if !places.contains(&j.place.as_str()) { places.push(&j.place); } }
            places.sort_by_key(|x| match *x { "Front panel" => 0, "Back panel" => 1, _ => 2 });
            for (i, at) in places.iter().enumerate() {
                if i > 0 { ui.add_space(8.0); }
                if !at.is_empty() { w::overline(ui, &p, at); ui.add_space(2.0); }
                ui.horizontal_wrapped(|ui| { ui.spacing_mut().item_spacing = vec2(8.0, 8.0); for j in all.iter().filter(|j| j.place == *at) { w::socket(ui, &p, j); } });
            }
        });
    }

    fn main_output(&self) -> Option<Endpoint> { let d = self.dev.as_ref()?; self.endpoints_of(d).into_iter().filter(|e| e.dir == Dir::Out).max_by_key(|e| (e.speakers.len(), e.default)) }
    /// 0 left, 1 right: the side of this device's output that plays a test sound now.
    pub fn testing_side(&self) -> Option<usize> { let (id, i) = self.pages.testing.as_ref()?; (self.main_output()?.id == *id && *i < 2).then_some(*i) }
    pub fn test_side(&mut self, side: usize) {
        let Some(e) = self.main_output().filter(|e| side < e.channels.len() && self.pages.testing.is_none()) else { return };
        self.pages.testing = Some((e.id.clone(), side));
        self.spawn(move || system::test_tone(&e, side), |a, r| { a.pages.testing = None; if let Err(x) = r { a.toast(x, true); } });
    }

    fn test_button(&mut self, ui: &mut Ui, e: &Endpoint, i: usize, text: &str) {
        let p = self.pal.clone();
        let now = self.pages.testing == Some((e.id.clone(), i));
        ui.add_enabled_ui(self.pages.testing.is_none() || now, |ui| if w::button(ui, &p, text, Some(if now { "VolumeHigh" } else { "Play" }), now).clicked() && !now { self.start_test(e, i); });
    }
    fn start_test(&mut self, e: &Endpoint, i: usize) {
        self.pages.testing = Some((e.id.clone(), i));
        let e = e.clone();
        self.spawn(move || system::test_tone(&e, i), |a, r| { a.pages.testing = None; if let Err(x) = r { a.toast(x, true); } });
    }

    fn endpoint(&mut self, ui: &mut Ui, e: &Endpoint) {
        let p = self.pal.clone();
        let (id, dir) = (e.id.clone(), e.dir);
        let icon = if dir == Dir::In { "Microphone" } else if e.name.to_lowercase().contains("hdmi") { "Television" } else { "Speaker" };
        let what = if dir == Dir::Out { "Sound plays here unless an app picks something else" } else { "Apps record from here unless they pick something else" };
        let make = w::row(ui, &p, Some(icon), &e.name, e.default.then_some(what), if e.default { 120.0 } else { 150.0 }, |ui| if e.default { w::badge(ui, &p, "Default", p.good); false } else { w::button(ui, &p, "Make default", None, false).clicked() });
        if make { self.system.run(Action::Default { endpoint: id.clone(), dir }); }
        ui.add_space(8.0);
        // like a mixing desk: the settings go next to the faders when there is room, else below
        let count = if e.channels.len() > 1 { 1 + e.channels.len() } else { 1 };
        let per_row = (ui.available_width() / w::STRIP).floor().max(1.0) as usize;
        let side = ui.available_width() - count as f32 * w::STRIP - 24.0;
        if side >= 470.0 {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| { ui.set_width(count as f32 * w::STRIP); self.faders(ui, e, 0..count); });
                ui.add_space(16.0);
                ui.vertical(|ui| { ui.set_width(side); self.endpoint_settings(ui, e); });
            });
        } else {
            let mut from = 0;
            while from < count { if from > 0 { w::separator(ui, &p); } let to = (from + per_row).min(count); ui.push_id(from, |ui| self.faders(ui, e, from..to)); from = to; }
            ui.add_space(6.0);
            self.endpoint_settings(ui, e);
        }
    }

    /// Strip 0 is the overall volume, the others are the channels.
    fn faders(&mut self, ui: &mut Ui, e: &Endpoint, which: std::ops::Range<usize>) {
        let p = self.pal.clone();
        let (id, dir) = (e.id.clone(), e.dir);
        w::strips(ui, &p, which.len(), |ui, n| {
            let n = which.start + n;
            let now = if n == 0 { e.volume() } else { e.channels[n - 1].1 } as f64 * 100.0;
            let mut v = now;
            let range = Range { min: 0.0, max: if now > 100.5 { 150.0 } else { self.top() }, step: 1.0 };
            if n == 0 {
                let icon = if dir == Dir::Out { volume_icon(e.volume(), e.muted) } else if e.muted { "MicrophoneOff" } else { "Microphone" };
                let s = w::Strip { icon, label: if dir == Dir::Out { "Volume" } else { "Recording level" }, hint: None, on: !e.muted, enabled: true, range, unit: "%", note: None, button: Some((if e.muted { "Muted" } else { "On" }, !e.muted, true)) };
                let (changed, clicked) = w::strip(ui, &p, &s, &mut v);
                if changed { self.system.run(Action::Volume { endpoint: id.clone(), dir, channels: e.scaled(v as f32 / 100.0) }); }
                if clicked { self.system.run(Action::Mute { endpoint: id.clone(), dir, on: !e.muted }); }
                return;
            }
            let i = n - 1;
            let name = e.channels[i].0.as_str();
            let label = match (e.channels.len(), i) { (2, 0) => "Left", (2, 1) => "Right", _ => name };
            let low = name.to_lowercase();
            let icon = if dir == Dir::In { "Microphone" } else if low.contains("rear") || low.contains("side") { "SurroundSound" } else { "Speaker" };
            let playing = self.pages.testing == Some((id.clone(), i));
            let s = w::Strip { icon, label, hint: None, on: !e.muted, enabled: true, range, unit: "%", note: None, button: (dir == Dir::Out).then_some((if playing { "Playing" } else { "Test" }, playing, false)) };
            let (changed, clicked) = w::strip(ui, &p, &s, &mut v);
            if changed { let mut c: Vec<f32> = e.channels.iter().map(|c| c.1).collect(); c[i] = v as f32 / 100.0; self.system.run(Action::Volume { endpoint: id.clone(), dir, channels: c }); }
            if clicked && self.pages.testing.is_none() { self.start_test(e, i); }
        });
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
        if !e.ports.is_empty() && (e.ports.len() > 1 || dir == Dir::In) {
            line(ui);
            let names: Vec<_> = e.ports.iter().map(|x| (if x.available { x.name.clone() } else { format!("{} (unplugged)", x.name) }, true)).collect();
            let cur = e.ports.iter().position(|x| x.id == e.port).map_or(String::new(), |i| names[i].0.clone());
            let t = if dir == Dir::Out { ("Play through", "Which socket or speaker") } else { ("Record from", "Which socket or microphone") };
            if let Some(i) = w::row(ui, &p, Some("AudioInputStereoMinijack"), t.0, Some(t.1), 290.0, |ui| w::dropdown(ui, ("port", &e.id), 290.0, &cur, &names)) { self.system.run(Action::Port { endpoint: id.clone(), dir, port: e.ports[i].id.clone() }); }
        }
        if !e.formats.is_empty() {
            line(ui);
            let names: Vec<_> = e.formats.iter().map(|x| (x.name.clone(), x.available)).collect();
            let cur = e.formats.iter().find(|x| x.id == e.format).map_or(e.format.clone(), |x| x.name.clone());
            if let Some(i) = w::row(ui, &p, Some("Waveform"), "Quality", Some("Bit depth and sample rate"), 290.0, |ui| w::dropdown(ui, ("format", &e.id), 290.0, &cur, &names)) { self.system.run(Action::Format { endpoint: id.clone(), format: e.formats[i].id.clone() }); }
        }
        for c in &e.controls {
            line(ui);
            match &c.kind {
                DriverKind::Switch(on) => { let mut x = *on; if w::row(ui, &p, Some("Tune"), &c.name, None, 50.0, |ui| w::switch(ui, &p, &mut x, &c.name).changed()) { self.system.run(Action::Driver { endpoint: id.clone(), control: c.id.clone(), value: x as u8 as f32 }); } }
                DriverKind::Level { db, min, max, step } => { let mut x = *db as f64; if ui.push_id(&c.id, |ui| small_slider(ui, &p, &c.name, &format!("{db:.1} dB"), &mut x, &Range { min: *min as f64, max: *max as f64, step: (*step as f64).max(0.1) })).inner { self.system.run(Action::Driver { endpoint: id.clone(), control: c.id.clone(), value: x as f32 }); } }
            }
        }
    }

    fn volume_row(&mut self, ui: &mut Ui, e: &Endpoint) {
        let p = self.pal.clone();
        ui.horizontal(|ui| {
            let icon = if e.dir == Dir::Out { volume_icon(e.volume(), e.muted) } else if e.muted { "MicrophoneOff" } else { "Microphone" };
            if icon_button(ui, &p, icon, e.muted, if e.muted { "Unmute" } else { "Mute" }) { self.system.run(Action::Mute { endpoint: e.id.clone(), dir: e.dir, on: !e.muted }); }
            ui.add_space(6.0);
            if e.muted { ui.multiply_opacity(0.5); }
            let mut v = e.volume() as f64 * 100.0;
            let width = ui.available_width() - 60.0;
            let top = if v > 100.5 { 150.0 } else { self.top() };
            if w::slider(ui, &p, width, &mut v, &Range { min: 0.0, max: top, step: 1.0 }, &format!("Volume of {}", e.name)).changed() { self.system.run(Action::Volume { endpoint: e.id.clone(), dir: e.dir, channels: e.scaled(v as f32 / 100.0) }); }
            percent(ui, &p, v);
        });
    }

    // ================================================================ Equalizer & effects
    pub fn effects_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { return };
        title(ui, &p, "Equalizer & effects", "Added by this computer, so they work with every device, even one without effects of its own.");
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
        let list = self.endpoints_of(&d);
        if list.is_empty() { w::card(ui, &p, |ui| w::para(ui, &p, "This device isn't in use right now.")); return; }
        let pick = self.pages.fx.get(&d.key).cloned();
        let e = list.iter().find(|e| Some(&e.id) == pick.as_ref()).or(list.iter().find(|e| e.default)).unwrap_or(&list[0]).clone();
        if list.len() > 1 {
            let names: Vec<_> = list.iter().map(|e| if e.dir == Dir::In { format!("Microphone: {}", e.name) } else { e.name.clone() }).collect();
            let segs: Vec<_> = list.iter().zip(&names).map(|(x, n)| Seg { label: n, icon: Some(if x.dir == Dir::In { "Microphone" } else { "Speaker" }), on: x.id == e.id }).collect();
            let width = w::segmented_width(ui, &segs);
            let hit = if width < ui.available_width() { w::segmented(ui, &p, width, &segs) } else { let n: Vec<_> = names.iter().map(|n| (n.clone(), true)).collect(); w::dropdown(ui, "fx", 420.0, &names[list.iter().position(|x| x.id == e.id).unwrap()], &n) };
            if let Some(i) = hit { self.pages.fx.insert(d.key.clone(), list[i].id.clone()); }
            ui.add_space(10.0);
        }
        let key = effects::key(&e);
        let old = self.set.effects.get(&key).cloned().unwrap_or_default();
        let mut c = old.clone();
        w::hero(ui, &p, |ui| w::row(ui, &p, Some("Equalizer"), if c.on { "Effects are on" } else { "Effects are off" }, Some(if cfg!(windows) { "They stay on when AudioDeck is closed." } else { "They stay on when AudioDeck is closed, and after a restart." }), 50.0, |ui| w::switch(ui, &p, &mut c.on, "Effects")));
        ui.add_space(10.0);
        ui.scope(|ui| {
            if !c.on { ui.multiply_opacity(0.6); }
            if e.dir == Dir::In { self.mic_effects(ui, &mut c); }
            w::section(ui, &p, "Equalizer", None);
            w::card(ui, &p, |ui| self.equalizer(ui, &mut c, &key));
            if e.dir == Dir::Out {
                w::section(ui, &p, "Tone", None);
                w::card(ui, &p, |ui| {
                    for (i, (icon, t, s, v)) in [("SineWave", "Bass", "Deeper, fuller low notes", &mut c.bass), ("ChartBellCurve", "Clarity", "Crisper voices and cymbals", &mut c.treble)].into_iter().enumerate() {
                        if i > 0 { w::separator(ui, &p); }
                        db_row(ui, &p, icon, t, s, v, -12.0, 12.0);
                    }
                });
            }
            w::section(ui, &p, "Level", None);
            w::card(ui, &p, |ui| {
                db_row(ui, &p, "VolumeHigh", "Level", "Evens out the volume when you compare with and without effects", &mut c.preamp, -12.0, 12.0);
                if c.headroom() < -0.1 { w::caption(ui, &p, &format!("AudioDeck lowers the signal by {:.1} dB on its own, so boosted parts can't distort.", -c.headroom())); }
            });
        });
        if c != old {
            // touching a setting switches the effects on: that's what people expect
            if !c.on && c.on == old.on { c.on = true; }
            self.set.effects.insert(key, c);
            self.save();
        }
    }

    fn mic_effects(&mut self, ui: &mut Ui, c: &mut Chain) {
        let p = self.pal.clone();
        w::section(ui, &p, "Microphone", None);
        w::card(ui, &p, |ui| {
            if cfg!(target_os = "linux") {
                let mut on = c.gate > -90.0;
                if w::row(ui, &p, Some("MicrophoneOff"), "Noise gate", Some("Silence when you aren't talking: no fan, keyboard or room noise"), 50.0, |ui| w::switch(ui, &p, &mut on, "Noise gate").changed()) { c.gate = if on { -45.0 } else { -90.0 }; }
                if on {
                    let mut v = c.gate as f64;
                    if small_slider(ui, &p, "Opens above", &format!("{v:.0} dB"), &mut v, &Range { min: -70.0, max: -20.0, step: 1.0 }) { c.gate = v as f32; }
                }
                w::separator(ui, &p);
            }
            let mut on = c.low_cut > 0.0;
            if w::row(ui, &p, Some("SineWave"), "Cut rumble", Some("Removes desk bumps, wind and hum below your voice"), 50.0, |ui| w::switch(ui, &p, &mut on, "Cut rumble").changed()) { c.low_cut = if on { 90.0 } else { 0.0 }; }
            if on {
                let mut v = c.low_cut as f64;
                if small_slider(ui, &p, "Below", &format!("{v:.0} Hz"), &mut v, &Range { min: 40.0, max: 250.0, step: 5.0 }) { c.low_cut = v as f32; }
            }
        });
    }

    fn equalizer(&mut self, ui: &mut Ui, c: &mut Chain, key: &str) {
        let p = self.pal.clone();
        let all: Vec<(String, [f32; 10])> = PRESETS.iter().map(|x| (x.0.to_string(), x.1)).chain(self.set.my_presets.iter().cloned()).collect();
        let cur = all.iter().find(|x| x.1 == c.bands).map_or("Custom".to_string(), |x| x.0.clone());
        ui.horizontal(|ui| {
            w::label(ui, "Preset", body(13.0), p.text2);
            let names: Vec<_> = all.iter().map(|x| (x.0.clone(), true)).collect();
            if let Some(i) = w::dropdown(ui, "fx-preset", 190.0, &cur, &names) { c.bands = all[i].1; }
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
        if let Some(i) = ui.push_id(key, |ui| w::eq_graph(ui, &p, 280.0, &mut g, &labels, 12.0, c.on)).inner { c.bands[i] = g[i] as f32; }
    }

    // ================================================================ Apps
    pub fn apps_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Apps & default device", "Where sound goes, and how loud each app is.");
        if let Some(e) = self.st.error.clone() { ui.add_space(12.0); w::card(ui, &p, |ui| w::label(ui, &e, body(13.0), p.bad)); return; }
        let ends = self.st.endpoints.clone();
        w::section(ui, &p, "Default device", None);
        w::card(ui, &p, |ui| for (i, dir) in [Dir::Out, Dir::In].into_iter().enumerate() {
            if i > 0 { w::separator(ui, &p); }
            let list: Vec<_> = ends.iter().filter(|e| e.dir == dir).collect();
            let names: Vec<_> = list.iter().map(|e| (e.name.clone(), true)).collect();
            let cur = list.iter().find(|e| e.default).map_or("None".into(), |e| e.name.clone());
            let t = if dir == Dir::Out { ("Speaker", "Listen on") } else { ("Microphone", "Talk into") };
            if let Some(i) = w::row(ui, &p, Some(t.0), t.1, None, 380.0, |ui| w::dropdown(ui, ("default", i), 380.0, &cur, &names)) { self.system.run(Action::Default { endpoint: list[i].id.clone(), dir }); }
            if let Some(e) = list.iter().find(|e| e.default) { ui.push_id(i, |ui| self.volume_row(ui, e)); }
        });
        let apps = self.st.apps.clone();
        for (dir, t, none) in [(Dir::Out, "Playing sound", "No app is playing sound right now. Start some music or a video and it appears here."), (Dir::In, "Using a microphone", "")] {
            let list: Vec<_> = apps.iter().filter(|a| a.dir == dir).collect();
            if list.is_empty() && none.is_empty() { continue; }
            w::section(ui, &p, t, None);
            w::card(ui, &p, |ui| {
                if list.is_empty() { w::caption(ui, &p, none); }
                for (i, a) in list.iter().enumerate() {
                    if i > 0 { w::separator(ui, &p); }
                    ui.push_id((&a.id, &a.name), |ui| {
                        let to: Vec<_> = ends.iter().filter(|e| e.dir == dir).collect();
                        let names: Vec<_> = to.iter().map(|e| (e.name.clone(), true)).collect();
                        let cur = to.iter().find(|e| e.id == a.endpoint).map_or("Default device".into(), |e| e.name.clone());
                        let pick = w::row(ui, &p, Some("Application"), &a.name, None, if a.movable { 320.0 } else { 0.0 }, |ui| if a.movable { w::dropdown(ui, "to", 320.0, &cur, &names) } else { None });
                        if let Some(i) = pick { self.system.run(Action::AppMove { app: a.id.clone(), dir, endpoint: to[i].id.clone() }); }
                        ui.horizontal(|ui| {
                            if icon_button(ui, &p, volume_icon(a.volume, a.muted), a.muted, if a.muted { "Unmute" } else { "Mute" }) { self.system.run(Action::AppMute { app: a.id.clone(), dir, on: !a.muted }); }
                            ui.add_space(6.0);
                            let mut v = a.volume as f64 * 100.0;
                            let width = ui.available_width() - 60.0;
                            let top = if v > 100.5 { 150.0 } else { 100.0 };
                            if w::slider(ui, &p, width, &mut v, &Range { min: 0.0, max: top, step: 1.0 }, &format!("Volume of {}", a.name)).changed() { self.system.run(Action::AppVolume { app: a.id.clone(), dir, volume: v as f32 / 100.0 }); }
                            percent(ui, &p, v);
                        });
                    });
                }
            });
        }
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

        w::section(ui, &p, "Device profiles", Some("A profile adds a device's own extra features, such as the effects inside a Sound Blaster. Everything else works without one."));
        w::card(ui, &p, |ui| {
            self.community(ui);
            if w::button(ui, &p, "Install a profile file…", Some("FolderZipOutline"), false).clicked() {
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
                let (remove, share) = w::row(ui, &p, None, &x.title(), Some(&if x.has_panels() { "Complete profile".into() } else { format!("{} settings learned", x.values.len()) }), 280.0, |ui| (w::button(ui, &p, if sure { "Really remove?" } else { "Remove" }, Some("TrashCanOutline"), sure).clicked(), w::button(ui, &p, "Share…", Some("ShareVariantOutline"), false).clicked()));
                if share { self.share(x); }
                if remove && !sure { self.pages.remove = Some(x.id.clone()); } else if remove { self.pages.remove = None; if let Err(e) = packs::uninstall(&x.id) { self.toast(e, true); } self.rescan(); }
            });
        });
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

    pub fn share(&mut self, x: &Profile) {
        let x = x.clone();
        self.spawn(move || {
            let name = format!("{}.audiodeck.zip", packs::clean(&x.title().replace(' ', "-"), "profile"));
            rfd::FileDialog::new().set_title("Save the profile").set_file_name(name).save_file().map(|f| packs::export_zip(&x).and_then(|b| std::fs::write(&f, b).map_err(|e| e.to_string())).map(|_| f))
        }, |a, r| match r {
            None => {}
            Some(Ok(f)) => a.toast(format!("Saved {}. Send it to anyone with the same device.", f.file_name().unwrap_or_default().to_string_lossy()), false),
            Some(Err(e)) => a.toast(e, true),
        });
    }

    fn community(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let url = self.set.index_url.trim().to_string();
        if url.is_empty() || !self.set.check_community { return; }
        if !self.pages.asked {
            self.pages.asked = true;
            let u = url.clone();
            self.spawn(move || packs::fetch_index(&u), |a, r| a.pages.packs = Some(r));
        }
        ui.add(TextEdit::singleline(&mut self.pages.search).hint_text("Search the community library, e.g. Sound Blaster G6").desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        let index = match &self.pages.packs { None => { w::caption(ui, &p, "Looking for profiles…"); return; } Some(Err(e)) => { let e = format!("The community library can't be reached right now ({e})."); w::caption(ui, &p, &e); return; } Some(Ok(i)) => i.clone() };
        let q = self.pages.search.trim().to_lowercase();
        let suits = |x: &packs::PackInfo| self.devices.iter().any(|d| d.hid.iter().chain(d.chip.iter()).any(|h| x.suits(h)));
        let mut list: Vec<_> = index.packs.iter().filter(|x| if q.is_empty() { suits(x) } else { format!("{} {}", x.title, x.description.as_deref().unwrap_or("")).to_lowercase().contains(&q) }).collect();
        list.sort_by_key(|x| !suits(x));
        if list.is_empty() { w::caption(ui, &p, if q.is_empty() { "Nothing new for your devices." } else { "No profile matches." }); }
        for x in list.into_iter().take(30) {
            let have = self.lib.get(&x.id).map(|i| i.version.clone());
            let label = match &have { None => "Install", Some(v) if *v == x.version => "Installed", _ => "Update" };
            let by = x.description.clone().unwrap_or_else(|| format!("by {}", x.authors.join(", ")));
            let hit = w::row(ui, &p, None, &x.title, Some(&by), 120.0, |ui| ui.add_enabled_ui(label != "Installed" && !self.pages.busy, |ui| w::button(ui, &p, label, Some("Download"), label != "Installed").clicked()).inner);
            if hit {
                self.pages.busy = true;
                let (x, url) = (x.clone(), url.clone());
                self.spawn(move || packs::install(&x, &url), |a, r| { a.pages.busy = false; match r { Ok(id) => { a.rescan(); a.toast(format!("Installed {id}"), false); } Err(e) => a.toast(format!("Not installed: {e}"), true) } });
            }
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
    pub fn settings_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Settings", "How AudioDeck looks and works.");
        w::section(ui, &p, "Look", None);
        w::card(ui, &p, |ui| {
            let skins = self.skins.clone();
            let segs: Vec<_> = skins.iter().map(|s| Seg { label: &s.name, icon: None, on: s.id == self.skin.id }).collect();
            let width = w::segmented_width(ui, &segs).min(ui.available_width() * 0.6);
            if let Some(i) = w::row(ui, &p, Some("PaletteOutline"), "Style", Some("Colours and shapes of the whole app"), width, |ui| w::segmented(ui, &p, width, &segs)) { self.pick_skin(&skins[i].id); }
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
            if !self.set.index_url.trim().is_empty() {
                w::row(ui, &p, Some("Download"), "Look for new device profiles", Some("Checks the community library when you open My devices"), 50.0, |ui| w::switch(ui, &p, &mut self.set.check_community, "Look for new profiles"));
                w::separator(ui, &p);
            }
            w::row(ui, &p, Some("Radar"), "Show technical details", Some("Device ids, and developer tools for writing profiles"), 50.0, |ui| w::switch(ui, &p, &mut self.set.advanced, "Show technical details"));
        });
        if serde_json::to_string(&self.set).unwrap_or_default() != old { self.save(); }
        w::section(ui, &p, "About", None);
        w::card(ui, &p, |ui| {
            w::label(ui, &format!("AudioDeck {}", env!("CARGO_PKG_VERSION")), semi(14.0), p.text);
            w::caption(ui, &p, "One control panel for every sound card, on Linux and Windows. Free software (MIT).");
            w::caption(ui, &p, "Made with egui (MIT), the Inter typeface (OFL) and Material Design Icons (Apache 2.0).");
        });
    }

    // ================================================================ Developer tools
    pub fn tools_page(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        title(ui, &p, "Developer tools", "For people who write device profiles.");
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
            w::section(ui, &p, "ALSA controls", Some("Use the name as \"control\" in a value."));
            w::card(ui, &p, |ui| {
                let mut names: Vec<_> = self.hub.defs.iter().filter(|(k, _)| k.starts_with(crate::mixer::PREFIX)).map(|(k, v)| format!("{:7} {:42} {}", v.kind, k.trim_start_matches(crate::mixer::PREFIX), self.hub.get(k).map(|x| x.text()).unwrap_or_default())).collect();
                names.insert(0, format!("card {c}"));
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
            w::caption(ui, &p, "Community library address");
            if ui.add(TextEdit::singleline(&mut self.set.index_url).hint_text("https://…/index.json").desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8))).changed() { self.pages.asked = false; self.pages.packs = None; self.save(); }
            ui.horizontal(|ui| for (s, r) in self.lib.roots.clone() { if w::button(ui, &p, &format!("Open {s} folder"), Some("FolderOpenOutline"), false).clicked() { let _ = std::fs::create_dir_all(&r); open_path(&r.to_string_lossy()); } });
        });
    }
}

fn small_slider(ui: &mut Ui, p: &Palette, name: &str, shown: &str, v: &mut f64, r: &Range) -> bool {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(110.0, 26.0), Sense::hover());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, name, body(13.0), p.text2);
        let width = ui.available_width() - 84.0;
        let c = w::slider(ui, p, width, v, r, name).changed();
        super::panels::value_text(ui, p, shown);
        c
    }).inner
}

fn db_row(ui: &mut Ui, p: &Palette, icon: &str, t: &str, sub: &str, v: &mut f32, min: f64, max: f64) {
    w::row(ui, p, Some(icon), t, Some(sub), 0.0, |_| {});
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(w::ICON_BOX);
        let mut x = *v as f64;
        let width = ui.available_width() - 70.0;
        if w::slider(ui, p, width, &mut x, &Range { min, max, step: 0.5 }, t).changed() { *v = x as f32; }
        super::panels::value_text(ui, p, &format!("{x:+.1} dB"));
    });
}
