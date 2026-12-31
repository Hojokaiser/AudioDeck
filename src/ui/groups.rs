//! "Speaker groups" on My devices: speakers, Google groups and TVs as one output with the same sound. As a home theater, each has its own place.

use super::theme::{body, semi};
use super::widgets as w;
use super::wifi::{doing, sent};
use crate::app::App;
use crate::net::{Found, Kind, Member, PLACES, Target, Use, WHOLE, Zone};
use eframe::egui::*;

/// Correction for speakers that are quicker than the others, in milliseconds.
const LATER: [u32; 16] = [0, 2, 5, 10, 15, 20, 25, 30, 40, 50, 60, 80, 100, 150, 200, 300];

/// The place behind an entry of the list; the first one is "Not in this group".
fn place(c: usize) -> String { if c == 1 { WHOLE.0 } else { PLACES[c - 2].0 }.into() }
/// What a group is called while the user hasn't named it.
fn called(m: &[Member]) -> String {
    if m.is_empty() { return "New group".into(); }
    if m.iter().any(|m| !matches!(m.place.as_str(), "ALL" | "FL" | "FR")) { return "Home theater".into(); }
    let names: Vec<&str> = m.iter().take(3).map(|m| m.name.as_str()).collect();
    names.join(" + ") + if m.len() > 3 { " + …" } else { "" }
}

impl App {
    pub fn speaker_groups(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        // everything that can take part: just found, in use, or in a group already
        let mut known: Vec<Member> = self.finder.found().iter().filter(|f| f.kind == Kind::Chromecast).map(|f| Member::of(f, &self.finder.zone(f))).collect();
        for t in self.set.streams.iter().filter(|t| t.kind() == Kind::Chromecast) {
            let Ok(addr) = t.ip.parse() else { continue };
            let m = Member::of(&Found { kind: Kind::Chromecast, id: String::new(), name: t.name.clone(), what: String::new(), addr, port: t.port, seen: std::time::Instant::now(), info: t.info.clone() }, &Zone::default());
            if !known.iter().any(|k| k.same(&m)) { known.push(m); }
        }
        for m in self.set.streams.iter().flat_map(|t| &t.members) { if !known.iter().any(|k| k.same(m)) { known.push(Member { place: String::new(), later: 0, ..m.clone() }); } }
        // the two halves of a stereo pair only play as the pair
        let halves: Vec<String> = known.iter().filter(|m| m.what == "Stereo pair").flat_map(|m| m.inside.iter().map(|i| i.0.clone())).collect();
        known.retain(|m| m.what == "Stereo pair" || !halves.contains(&m.id));
        let order = |m: &Member| ["Google group", "Stereo pair", "Speaker", "Screen"].iter().position(|w| *w == m.what);
        known.sort_by_key(|m| (order(m), m.name.to_lowercase()));
        let mut twice: Option<String> = None;

        let (mut change, mut remove, mut add): (Option<Target>, Option<String>, bool) = (None, None, false);
        ui.add_space(8.0);
        w::card(ui, &p, |ui| {
            let text = if known.len() < 2 { "Speakers, Google groups and TVs with Google Cast playing together as one output. Press Detect above to find them first." } else { "Make your own groups: choose any speakers, Google groups and TVs with Google Cast, and they play together as one output. Google Home isn't needed." };
            ui.add_enabled_ui(known.len() >= 2, |ui| add = w::row(ui, &p, Some("SpeakerMultiple"), "Speaker groups", Some(text), 130.0, |ui| w::button(ui, &p, "New group", Some("Plus"), true).clicked()));
            for t in self.set.streams.iter().filter(|t| t.kind() == Kind::Theater) {
                w::separator(ui, &p);
                let mut new = t.clone();
                ui.push_id(t.key(), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        // the name counts once typing is done: it is the output's name in every app
                        let id = ui.scope_id().with("name");
                        let mut name: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| t.name.clone());
                        let r = ui.add(TextEdit::singleline(&mut name).font(semi(14.0)).desired_width(230.0).char_limit(40));
                        if r.lost_focus() { if !name.trim().is_empty() { new.name = name.trim().into(); } ui.data_mut(|d| d.remove::<String>(id)); } else if r.has_focus() { ui.data_mut(|d| d.insert_temp(id, name)); }
                        let n = t.members.len();
                        let about = if n == 0 { "Switch on who plays along".into() } else { format!("{n} device{}{}", if n == 1 { "" } else { "s" }, if t.theater() { format!(" · {}", t.layout()) } else { String::new() }) };
                        ui.label(RichText::new(about).font(body(13.0)).color(p.text2));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut on = t.used != Use::Off;
                            ui.add_enabled_ui(on || n > 0, |ui| if w::switch(ui, &p, &mut on, &t.name).changed() { new.used = if on { Use::Output } else { Use::Off }; });
                            if w::button(ui, &p, "Remove", None, false).clicked() { remove = Some(t.key()); }
                        });
                    });
                    ui.add_space(6.0);
                    let theater = t.theater();
                    let kinds = [("Same sound", "SpeakerMultiple"), ("Home theater", "Television")].map(|(label, icon)| w::Seg { label, icon: Some(icon), on: (label == "Home theater") == theater });
                    if let Some(i) = w::segmented(ui, &p, w::segmented_width(ui, &kinds), &kinds) && (i == 1) != theater {
                        new.set_theater(i == 1);
                        if new.name == called(&t.members) { new.name = called(&new.members); }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| if let Some(x) = sent(ui, &p, &new) { new = x; });
                    ui.add_space(6.0);
                    // only where there are more places than left and right
                    if t.channels().len() > 2 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            w::switch(ui, &p, &mut new.fill, "Stereo on all speakers");
                            ui.label(RichText::new("Stereo on all speakers").font(body(13.0)).color(p.text)).on_hover_text("Music is mostly stereo. On: the other speakers play along. Off: only Left and Right play it. Films in surround sound always play as they were made.");
                        });
                        ui.add_space(6.0);
                    }
                    w::caption(ui, &p, if theater { "Choose the place of each speaker. If you hear one before the others, let that one play later." } else { "All of them play the same music. If you hear one before the others, let that one play later." });
                    ui.add_space(4.0);
                    for k in &known {
                        let i = t.members.iter().position(|m| m.same(k));
                        let state = i.and_then(|i| self.casts.member_status(&t.key(), i)).unwrap_or_default();
                        ui.push_id((&k.id, &k.name), |ui| ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 32.0), Sense::hover());
                            w::icon_at(ui.painter(), r.center(), match k.what.as_str() { "Google group" | "Stereo pair" => "SpeakerMultiple", "Screen" => "Television", _ => "CastAudio" }, 18.0, if i.is_some() { p.a } else { p.text3 });
                            ui.allocate_ui_with_layout(vec2(230.0, 38.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_width(230.0);
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(Label::new(RichText::new(&k.name).font(semi(13.5)).color(if i.is_some() { p.text } else { p.text2 })).truncate());
                                ui.add(Label::new(RichText::new(k.describe()).font(body(11.5)).color(p.text3)).truncate());
                            });
                            let mut pick = None;
                            if !theater {
                                let mut on = i.is_some();
                                if w::switch(ui, &p, &mut on, &k.name).changed() { pick = Some(on as usize); }
                            }
                            let now = i.map_or("Not in this group", |i| std::iter::once((WHOLE.0, 0, WHOLE.1)).chain(PLACES).find(|x| x.0 == t.members[i].place).map_or("", |x| x.2));
                            let list: Vec<_> = ["Not in this group", WHOLE.1].into_iter().chain(PLACES.iter().map(|x| x.2)).map(|x| (x.to_string(), true)).collect();
                            if theater { pick = w::dropdown(ui, "place", 160.0, now, &list); }
                            if let Some(c) = pick {
                                match (c, i) {
                                    (0, Some(i)) => { new.members.remove(i); if new.members.is_empty() { new.used = Use::Off; } }
                                    (0, None) => {}
                                    (c, Some(i)) => new.members[i].place = place(c),
                                    // it can only take one connection, so it can't play for two members
                                    (c, None) => match t.members.iter().find_map(|m| m.shares(k).map(|s| (s, m))) {
                                        Some((s, m)) => twice = Some(format!("{s} already plays in this group through {}. It can't play twice.", if m.name == s { k.name.clone() } else { m.name.clone() })),
                                        None => new.members.push(Member { place: place(c), ..k.clone() }),
                                    },
                                }
                                // the group is called after who is in it, until the user names it
                                if new.name == called(&t.members) { new.name = called(&new.members); }
                            }
                            let Some(i) = i else { return };
                            let ms = |v: u32| if v == 0 { "In step".to_string() } else { format!("{v} ms later") };
                            let list: Vec<_> = LATER.iter().map(|v| (ms(*v), true)).collect();
                            if let Some(c) = w::dropdown(ui, "later", 120.0, &ms(t.members[i].later), &list) { new.members[i].later = LATER[c]; }
                            if t.used == Use::Off { return; }
                            let (text, bad) = if state.playing || !state.note.is_empty() { doing(t, &state) } else { ("Ready".into(), false) };
                            ui.add(Label::new(RichText::new(text).font(body(12.0)).color(if bad { p.text } else { p.text2 })).truncate());
                            if state.playing || bad { ui.ctx().request_repaint_after(std::time::Duration::from_secs(1)); }
                        }));
                    }
                    ui.add_space(6.0);
                });
                if new != *t { change = Some(new); }
            }
        });
        if add {
            // the number tells groups apart, whatever they are called
            let mine = || self.set.streams.iter().filter(|t| t.kind() == Kind::Theater);
            let port = (1..).find(|n| !mine().any(|t| t.port == *n)).unwrap();
            let name = called(&[]);
            self.set.streams.push(Target { kind: Kind::Theater.id().into(), name, port, fill: true, ..Default::default() });
            self.save();
        }
        if let Some(x) = twice { self.toast(x, true); }
        if let Some(k) = remove { self.set.streams.retain(|t| t.key() != k); self.save(); self.rescan(); }
        if let Some(t) = change && let Some(x) = self.set.streams.iter_mut().find(|x| x.key() == t.key()) {
            let other = x.used != t.used || x.name != t.name;
            if x.used == Use::Off && t.used != Use::Off { self.toast(format!("{} is now an output. It is under My devices.", t.name), false); }
            if let Some(x) = self.set.streams.iter_mut().find(|x| x.key() == t.key()) { *x = t; }
            self.save();
            if other { self.rescan(); }
        }
    }
}
