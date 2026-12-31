//! "Network devices" on My devices: speakers, Chromecasts, TVs and other computers on the home network, each used as an output, an input or not at all.

use super::theme::{body, semi};
use super::widgets as w;
use crate::app::App;
use crate::net::{self, Kind, Member, Target, Use};
use eframe::egui::*;

impl App {
    pub fn network_devices(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        w::section(ui, &p, "Network devices", Some(if cfg!(windows) { "Chromecasts, TVs and speakers on your home network. Switch one on and it plays what this computer plays. When you search, Windows may ask whether AudioDeck may use your private network: allow it, or the speakers get no sound." } else { "Speakers, Chromecasts, TVs and other computers on your home network. Switch one on and it is a sound device like the ones plugged in: in this list above, with volume and equalizer, for any app." }));
        // what is in use, and what the last search found
        let mut rows: Vec<Target> = self.set.streams.iter().filter(|t| t.kind() != Kind::Theater).cloned().collect();
        for f in self.finder.found() { let t = Target::from_found(&f); if !rows.iter().any(|x| x.key() == t.key()) { rows.push(t); } }
        rows.retain(|t| t.kind().here());
        rows.sort_by(|a, b| (a.kind(), a.name.to_lowercase()).cmp(&(b.kind(), b.name.to_lowercase())));
        let models: Vec<(String, String)> = self.finder.found().into_iter().map(|f| (Target::from_found(&f).key(), if f.zone() { Member::of(&f, &self.finder.zone(&f)).describe() } else { f.what })).collect();
        let mut set: Option<(Target, Use)> = None;
        let mut change: Option<Target> = None;
        w::card(ui, &p, |ui| {
            let searching = self.finder.searching();
            let hit = w::row(ui, &p, Some("Wifi"), "Find devices on my network", Some(if searching { "Searching for 10 seconds…" } else { "Searches for 10 seconds. After that it only looks again when a speaker in use has moved." }), 130.0, |ui| {
                if searching { ui.add(Spinner::new().size(18.0).color(p.a)); false } else { w::button(ui, &p, "Detect", Some("Magnify"), true).clicked() }
            });
            if hit { self.finder.detect(10); }
            for e in self.finder.errors().into_iter().chain(self.casts.errors()) { w::caption(ui, &p, &e); }
            if rows.is_empty() { return; }
            w::separator(ui, &p);
            let cols = [0.27, 0.12, 0.18, 0.14, 0.29];
            let room = ui.available_width();
            let cell = |ui: &mut Ui, i: usize, t: &str, font: FontId, color: Color32, icon: Option<&str>| {
                ui.allocate_ui_with_layout(vec2(room * cols[i], 30.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(room * cols[i]);
                    if let Some(icon) = icon { let (r, _) = ui.allocate_exact_size(vec2(30.0, 24.0), Sense::hover()); w::icon_at(ui.painter(), r.center() - vec2(4.0, 0.0), icon, 20.0, p.a); }
                    ui.add(Label::new(RichText::new(t).font(font).color(color)).truncate());
                });
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, h) in ["Name", "Type", "Model", "Address", "On"].iter().enumerate() { cell(ui, i, h, semi(12.5), p.text2, (i == 0).then_some("")); }
            });
            for t in &rows {
                w::separator(ui, &p);
                let kind = t.kind();
                let model = models.iter().find(|m| m.0 == t.key()).map_or(String::new(), |m| m.1.clone());
                let now = self.set.streams.iter().find(|x| x.key() == t.key()).map_or(Use::Off, |x| x.used);
                ui.push_id(t.key(), |ui| ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    cell(ui, 0, &t.name, semi(14.0), p.text, Some(kind.icon()));
                    cell(ui, 1, kind.name(), body(13.0), p.text2, None);
                    cell(ui, 2, &model, body(13.0), p.text2, None);
                    cell(ui, 3, &t.ip, body(13.0), p.text2, None);
                    // the app's on/off, and which way the sound goes where it can go both ways
                    let uses = kind.uses();
                    let both = uses.contains(&Use::Output) && uses.contains(&Use::Input);
                    ui.allocate_ui_with_layout(vec2(room * cols[4], 36.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let mut on = now != Use::Off;
                        if w::switch(ui, &p, &mut on, &t.name).changed() {
                            // switched on, it is an output first: the choice beside it turns it into an input
                            set = Some((t.clone(), if !on { Use::Off } else if uses.contains(&Use::Output) { Use::Output } else { Use::Input }));
                        }
                        if both && on {
                            let segs = [Use::Output, Use::Input].map(|u| w::Seg { label: u.name(), icon: None, on: now == u });
                            if let Some(i) = w::segmented(ui, &p, (room * cols[4] - 66.0).min(190.0), &segs) { set = Some((t.clone(), [Use::Output, Use::Input][i])); }
                        }
                    });
                }));
                // how a device in use gets its sound
                let Some(t) = self.set.streams.iter().find(|x| x.key() == t.key()).cloned() else { continue };
                let state = self.casts.status(&t.key()).unwrap_or_default();
                ui.push_id((t.key(), "how"), |ui| {
                    ui.horizontal(|ui| { ui.add_space(30.0); if let Some(t) = sent(ui, &p, &t) { change = Some(t); } });
                    ui.horizontal(|ui| {
                        ui.add_space(34.0);
                        let (text, bad) = doing(&t, &state);
                        ui.add(Label::new(RichText::new(text).font(body(12.5)).color(if bad { p.text } else { p.text2 })).wrap());
                    });
                    ui.add_space(6.0);
                    if state.playing || !state.note.is_empty() { ui.ctx().request_repaint_after(std::time::Duration::from_secs(1)); }
                });
            }
        });
        if let Some(t) = change {
            if let Some(x) = self.set.streams.iter_mut().find(|x| x.key() == t.key()) { *x = t; }
            self.save();
        }
        self.speaker_groups(ui);
        // a VBAN receiver doesn't announce itself: it is added by its address
        ui.add_space(8.0);
        w::card(ui, &p, |ui| {
            let id = ui.scope_id().with("vban address");
            let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let add = w::row(ui, &p, Some(Kind::Vban.icon()), "Send to a VBAN receiver", Some("Voicemeeter or another VBAN program, by its address. It listens on port 6980."), 300.0, |ui| {
                // the row lays out from the right: the button first, the field left of it
                let click = w::button(ui, &p, "Add", Some("Plus"), true).clicked();
                let e = ui.add(TextEdit::singleline(&mut text).hint_text("192.168.1.20").desired_width(170.0));
                click || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            });
            let ip = text.trim().to_string();
            if add && ip.parse::<std::net::IpAddr>().is_ok() {
                set = Some((Target { kind: "vban".into(), name: format!("VBAN {ip}"), ip, port: net::VBAN_PORT, ..Default::default() }, Use::Output));
                text.clear();
            }
            ui.data_mut(|d| d.insert_temp(id, text));
            // Windows only takes inputs from a driver
            if cfg!(windows) { return; }
            w::separator(ui, &p);
            let mut on = self.set.visible;
            let about = format!("Other AudioDecks can find \"{}\" and send their sound here. It arrives as the input \"Other AudioDecks (Wi-Fi)\".", net::computer_name());
            if w::row(ui, &p, Some("AccessPointNetwork"), "Other AudioDecks can send sound here", Some(&about), 50.0, |ui| w::switch(ui, &p, &mut on, "Other AudioDecks can send sound here").changed()) { self.set.visible = on; self.save(); }
        });
        self.switch_network(set);
    }
    /// Uses a network device from now on, or no longer.
    fn switch_network(&mut self, set: Option<(Target, Use)>) {
        if let Some((t, u)) = set {
            self.set.streams.retain(|x| x.key() != t.key());
            if u != Use::Off {
                self.toast(if cfg!(windows) { format!("{} plays what this computer plays, until you switch it off.", t.name) } else { format!("{} is now an {}. It is under My devices.", t.name, if u == Use::Input { "input" } else { "output" }) }, false);
                self.set.streams.push(Target { used: u, ..t });
            }
            self.save();
            // it is in the device list at once
            self.rescan();
        }
    }
}

/// How a network device or group gets its sound: each way brings its own delay. A list only where there is a choice.
pub fn sent(ui: &mut Ui, p: &super::theme::Palette, t: &Target) -> Option<Target> {
    ui.spacing_mut().item_spacing.x = 10.0;
    let text = |i: usize, f: &str| match t.delay_as(i) {
        None => f.to_string(),
        Some(ms) if ms < 1000 => format!("{f} · {ms} ms delay"),
        Some(ms) => format!("{f} · {} s delay", ms as f32 / 1000.0),
    };
    let formats = t.formats();
    let list: Vec<_> = formats.iter().enumerate().map(|(i, f)| (text(i, f.1), true)).collect();
    let now = &list[t.format_now()].0;
    if list.len() == 1 { ui.label(RichText::new(now).font(body(13.0)).color(p.text2)); return None; }
    ui.label(RichText::new("Sent as").font(body(13.0)).color(p.text2));
    let i = w::dropdown(ui, "format", 270.0, now, &list)?;
    let mut new = t.clone();
    new.set_format(i);
    Some(new)
}
const WAITS: &str = if cfg!(windows) { "Plays everything this computer plays. The computer's own speakers play too, a little earlier: mute them if you only want this one." } else { "Plays when an app uses it." };
/// What a device or a speaker of a group does now, and whether that needs a look.
pub fn doing(t: &Target, s: &crate::cast::Status) -> (String, bool) {
    if !s.note.is_empty() { return (s.note.clone(), true); }
    if t.used == Use::Input { return ("Arriving sound is held this long, so none is missing.".into(), false); }
    match t.kind() {
        Kind::AudioDeck | Kind::Vban => return ("The computer that receives the sound sets the delay.".into(), false),
        Kind::AirPlay => return (WAITS.into(), false),
        _ if cfg!(windows) && !t.live() => return ("Plays everything this computer plays, 10 seconds later. The computer's own speakers play too: mute them if you only want this one.".into(), false),
        _ if !t.live() => return ("Sound is sent this far ahead, so it plays without gaps. For music; pictures won't match it.".into(), false),
        _ => {}
    }
    if !s.playing { return (WAITS.into(), false); }
    if s.of > 200 && s.late * 200 > s.of { return (format!("Delay now {} ms, but {} of the last {} pieces of sound came too late. AudioDeck adds a little delay by itself when that is needed.", s.delay, s.late, s.of), true); }
    (format!("Delay now {} ms. {}", s.delay, if s.late == 0 { "All sound arrives in time.".into() } else { format!("{} of the last {} pieces of sound came too late.", s.late, s.of) }), false)
}
