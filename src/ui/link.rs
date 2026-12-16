//! One setup, not three: the card's profile in the sound server, the speakers set on this device itself, and what is recorded follow each other.

use super::panels::ControlDef;
use super::theme::semi;
use super::widgets::{self as w};
use crate::app::App;
use crate::detect::Device;
use crate::session::Val;
use crate::speakers::{self, Mode, Socket};
use crate::system::{Action, Dir, Endpoint};
use eframe::egui::*;

/// The speakers the computer sends sound for.
pub struct Sent { pub set: u32, pub offered: Vec<u32> }
enum To { Port(String), Mode(String) }

impl App {
    fn modes_of(&self, d: &Device) -> (Vec<Mode>, Option<Mode>) {
        let Some(card) = self.card_of(d) else { return (vec![], None) };
        let modes: Vec<_> = card.modes.iter().filter_map(|m| speakers::parse(&m.id, m.available)).collect();
        let now = modes.iter().find(|m| m.id == card.mode).cloned();
        (modes, now)
    }
    /// The speaker setting inside a device that has one (Sound Blaster X7).
    pub fn own_speakers(&self) -> Option<&ControlDef> { self.panels.values().flat_map(|x| &x.sections).flat_map(|x| &x.controls).find(|c| c.kind == "speakers" && c.mode.is_some() && c.bind.as_ref().is_some_and(|k| self.hub.has(k))) }
    /// The speakers it is set to, while it plays on speakers.
    fn own_set(&self) -> Option<u32> {
        let c = self.own_speakers()?;
        if self.hub.get(c.output.as_ref()?)?.text().eq_ignore_ascii_case("headphones") { return None; }
        Some(self.hub.get(c.bind.as_ref()?)?.num().round().clamp(1.0, 8.0) as u32 - 1)
    }
    /// None when the sound leaves digitally: then a receiver has the speakers, not this device.
    pub fn sent(&self) -> Option<Sent> {
        let d = self.dev.as_ref().filter(|d| !d.preview)?;
        let (modes, now) = self.modes_of(d);
        if let Some(now) = now { return (now.socket == Socket::Analog).then(|| Sent { set: now.set, offered: modes.iter().filter(|m| m.socket == Socket::Analog).map(|m| m.set).collect() }); }
        let e = self.endpoints_of(d).into_iter().filter(|e| e.dir == Dir::Out && !e.speakers.is_empty()).max_by_key(|e| (e.speakers.len(), e.default))?;
        Some(Sent { set: speakers::of_channels(&e.channels), offered: e.speakers })
    }
    /// Asks the sound server for these speakers, or the nearest it has.
    fn send(&mut self, set: u32) {
        let (Some(d), Some(s)) = (self.dev.clone(), self.sent()) else { return };
        let Some(want) = speakers::nearest(&s.offered, set).filter(|x| *x != s.set) else { return };
        let (modes, now) = self.modes_of(&d);
        if let (Some(now), Some(card)) = (&now, self.card_of(&d)) {
            if let Some(m) = speakers::find(&modes, Some(now), Socket::Analog, want) { self.system.run(Action::Mode { card: card.id.clone(), mode: m.id.clone() }); }
        } else if let Some(e) = self.endpoints_of(&d).into_iter().filter(|e| e.dir == Dir::Out && !e.speakers.is_empty()).max_by_key(|e| (e.speakers.len(), e.default)) { self.system.run(Action::Speakers { endpoint: e.id, set: want }); }
    }
    fn set_own(&mut self, set: u32) {
        let Some((bind, mode)) = self.own_speakers().and_then(|c| Some((c.bind.clone()?, c.mode.clone()?))) else { return };
        // the maker's app sets the speaker mode (2 stereo, 4 multichannel) first, then the layout
        self.hub.write(&mode, Val::Num(if set == 0 { 2.0 } else { 4.0 }));
        self.hub.write(&bind, Val::Num((set + 1) as f64));
    }
    /// The user picked speakers, wherever that was: the device and the computer both get them.
    pub fn choose_speakers(&mut self, set: u32) { self.set_own(set); self.send(set); }
    /// What the computer sends and what the device is set to, when they don't belong together.
    fn apart(&self) -> Option<(u32, u32)> {
        let (s, own) = (self.sent()?, self.own_set()?);
        (speakers::nearest(&s.offered, own)? != s.set && s.set & 7 != own).then_some((s.set & 7, own))
    }
    /// The profile was changed, here or in the system's own settings: the device goes along.
    pub fn follow(&mut self) {
        let now = self.dev.as_ref().map(|d| d.key.clone()).zip(self.sent().map(|s| s.set));
        let before = std::mem::replace(&mut self.followed, now.clone());
        let (Some((key, _)), Some((old, _))) = (&now, &before) else { return };
        if key == old && now != before && let Some((set, _)) = self.apart() { self.set_own(set); }
    }
    pub fn apart_notice(&mut self, ui: &mut Ui) {
        let Some((sent, own)) = self.apart() else { return };
        let p = self.pal.clone();
        let name = |s: u32| format!("{} {}", w::layout_name(s + 1), w::layout_text(s + 1).to_lowercase());
        let mut pick = None;
        ui.add_space(10.0);
        Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.a)).corner_radius(p.radius).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            w::label(ui, "Which speakers do you have?", semi(15.0), p.text);
            w::caption(ui, &p, &format!("The computer sends {}, but the device is set to {}. Pick one and both use it.", name(sent), name(own)));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| for s in [sent, own] { if w::button(ui, &p, &name(s), Some("SpeakerMultiple"), false).clicked() { pick = Some(s); } });
        });
        ui.add_space(10.0);
        if let Some(s) = pick { self.choose_speakers(s); }
    }

    // ================================================================ rows of Output and Input
    /// Whether the rows below cover the whole profile, so the long list isn't needed.
    pub fn plain_profile(&self, d: &Device) -> bool { self.modes_of(d).1.is_some() && self.screens_of(d).is_empty() }

    /// Where it plays: the sockets of one output and those that need another profile, in one list.
    pub fn play_through(&self, d: &Device, e: &Endpoint) -> (Vec<(String, bool)>, usize, Vec<String>) {
        let (modes, now) = self.modes_of(d);
        let mut v: Vec<(String, bool, To)> = vec![];
        let mut cur = 0;
        let mut all: Vec<Socket> = vec![];
        if let Some(n) = &now {
            for m in modes.iter().filter(|m| !matches!(m.socket, Socket::Hdmi(_))) { if !all.contains(&m.socket) { all.push(m.socket); } }
            // headsets often claim a digital output they don't have
            if (d.kind.worn() || d.sockets().is_some()) && !self.jacks_of(d).iter().any(|j| j.digital && j.out) { all.retain(|s| *s != Socket::Digital || n.socket == *s); }
        }
        let here = now.as_ref().map(|n| n.socket);
        if all.is_empty() { all.extend(here); }
        let ports = |v: &mut Vec<(String, bool, To)>, cur: &mut usize| for x in &e.ports { if x.id == e.port { *cur = v.len(); } v.push((if x.available { x.name.clone() } else { format!("{} (unplugged)", x.name) }, true, To::Port(x.id.clone()))); };
        if here.is_none() { ports(&mut v, &mut cur); }
        for s in all {
            let name = if s == Socket::Digital { "Optical / digital out" } else if d.kind.worn() { "Headphones" } else { "Speakers / headphones" };
            if Some(s) == here {
                if e.ports.len() > 1 { ports(&mut v, &mut cur) } else { cur = v.len(); v.push((name.into(), true, To::Port(e.port.clone()))); }
            } else if let Some(m) = now.as_ref().and_then(|n| speakers::find(&modes, now.as_ref(), s, n.set).or(speakers::find(&modes, now.as_ref(), s, 0))) { v.push((name.into(), true, To::Mode(m.id.clone()))); }
        }
        (v.iter().map(|x| (x.0.clone(), x.1)).collect(), cur, v.into_iter().map(|x| match x.2 { To::Port(p) => format!("p{p}"), To::Mode(m) => format!("m{m}") }).collect())
    }
    /// What is recorded, "Nothing" included. `e` is the input in use, if any.
    pub fn record_from(&self, d: &Device, e: Option<&Endpoint>) -> (Vec<(String, bool)>, usize, Vec<String>) {
        let mut v: Vec<(String, String)> = vec![];
        let mut cur = 0;
        let ports = |v: &mut Vec<(String, String)>, cur: &mut usize| for x in e.iter().flat_map(|e| &e.ports) { if e.is_some_and(|e| e.port == x.id) { *cur = v.len(); } v.push((if x.available { x.name.clone() } else { format!("{} (unplugged)", x.name) }, format!("p{}", x.id))); };
        let now = self.card_of(d).map(|c| (speakers::output(&c.mode), c));
        match now.filter(|(out, _)| !out.is_empty()) {
            Some((out, card)) => {
                let mut list: Vec<_> = card.modes.iter().filter(|m| speakers::output(&m.id) == out).collect();
                list.sort_by_key(|m| match speakers::recorded(&m.id) { "" => 2, x if x.contains("iec958") => 1, _ => 0 });
                for m in list {
                    let input = speakers::recorded(&m.id);
                    let here = m.id == card.mode;
                    if here && !input.is_empty() && e.is_some_and(|e| e.ports.len() > 1) { ports(&mut v, &mut cur); continue; }
                    if here { cur = v.len(); }
                    v.push((speakers::input_name(input), format!("m{}", m.id)));
                }
            }
            None => ports(&mut v, &mut cur),
        }
        (v.iter().map(|x| (x.0.clone(), true)).collect(), cur, v.into_iter().map(|x| x.1).collect())
    }
    /// Does what was picked from one of those two lists.
    pub fn pick_end(&mut self, d: &Device, e: Option<&Endpoint>, dir: Dir, what: &str) {
        let (kind, id) = what.split_at(1);
        if kind == "p" { if let Some(e) = e { self.system.run(Action::Port { endpoint: e.id.clone(), dir, port: id.into() }); } }
        else if let Some(card) = self.card_of(d) { self.system.run(Action::Mode { card: card.id.clone(), mode: id.into() }); }
    }
    /// Recording can be switched on although there is no input now.
    pub fn can_record(&self, d: &Device) -> bool { self.record_from(d, None).0.len() > 1 }

    /// "Speakers: 5.1", with the way to the page where they are set. The same speakers everywhere, so only one place to set them.
    pub fn speakers_row(&mut self, ui: &mut Ui, d: &Device, e: &Endpoint, line: impl Fn(&mut Ui)) {
        if d.kind.worn() || e.port.to_lowercase().contains("headphone") || self.own_speakers().is_some() && self.own_set().is_none() { return; }
        let (modes, now) = self.modes_of(d);
        let choices = now.as_ref().map_or(e.speakers.len(), |n| { let mut v: Vec<u32> = modes.iter().filter(|m| m.socket == n.socket).map(|m| m.set).collect(); v.sort(); v.dedup(); v.len() });
        if choices < 2 { return; }
        let set = now.map_or_else(|| speakers::of_channels(&e.channels), |n| n.set);
        let p = self.pal.clone();
        line(ui);
        let set = if self.apart().is_none() { self.sent().and(self.own_set()).unwrap_or(set) } else { set };
        if w::row(ui, &p, Some("SurroundSound"), "Speakers", Some(&format!("{}  ·  {}", w::layout_name(set + 1), w::layout_text(set + 1))), 150.0, |ui| w::button(ui, &p, "Set up", Some("ArrowRight"), false).clicked()) {
            self.page = self.catalog.speakers.clone().unwrap_or("@speakers".into());
        }
    }
}
