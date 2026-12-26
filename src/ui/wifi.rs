//! "Network devices" on My devices: speakers, Chromecasts, TVs and other computers on the home network, each used as an output, an input or not at all.

use super::theme::{body, semi};
use super::widgets as w;
use crate::app::App;
use crate::net::{self, Kind, Target, Use};
use eframe::egui::*;

impl App {
    pub fn network_devices(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        w::section(ui, &p, "Network devices", Some("Speakers, Chromecasts, TVs and other computers on your home network. Switch one on and it is a sound device like the ones plugged in: in this list above, with volume and equalizer, for any app."));
        if cfg!(windows) { w::card(ui, &p, |ui| w::caption(ui, &p, "Not on Windows yet.")); return; }
        // what is in use, and what the last search found
        let mut rows: Vec<Target> = self.set.streams.clone();
        for f in self.finder.found() { let t = Target::from_found(&f); if !rows.iter().any(|x| x.key() == t.key()) { rows.push(t); } }
        rows.sort_by(|a, b| (a.kind(), a.name.to_lowercase()).cmp(&(b.kind(), b.name.to_lowercase())));
        let models: Vec<(String, String)> = self.finder.found().into_iter().map(|f| (Target::from_found(&f).key(), f.what)).collect();
        let mut set: Option<(Target, Use)> = None;
        let mut change: Option<Target> = None;
        w::card(ui, &p, |ui| {
            let searching = self.finder.searching();
            let hit = w::row(ui, &p, Some("Wifi"), "Find devices on my network", Some(if searching { "Searching for 10 seconds…" } else { "Searches for 10 seconds. Nothing searches in the background." }), 130.0, |ui| {
                if searching { ui.add(Spinner::new().size(18.0).color(p.a)); false } else { w::button(ui, &p, "Detect", Some("Magnify"), true).clicked() }
            });
            if hit { self.finder.detect(10); }
            for e in self.finder.errors().into_iter().chain(self.casts.errors.lock().unwrap().iter().cloned()) { w::caption(ui, &p, &e); }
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
                // how a Chromecast in use gets its sound
                let Some(t) = self.set.streams.iter().find(|x| x.key() == t.key() && x.used == Use::Output && x.kind() == Kind::Chromecast).cloned() else { continue };
                let state = self.casts.status(&t.key()).unwrap_or_default();
                ui.push_id((t.key(), "how"), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(30.0);
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let segs = [("Live", false), ("Buffered", true)].map(|(label, b)| w::Seg { label, icon: None, on: t.buffered == b });
                        if let Some(i) = w::segmented(ui, &p, 190.0, &segs) { change = Some(Target { buffered: i == 1, ..t.clone() }); }
                        if t.buffered { return; }
                        ui.add_space(6.0);
                        ui.label(RichText::new("Accepted delay").font(body(13.0)).color(p.text2));
                        // while dragging only the number moves; the speaker follows when the slider is let go
                        let id = ui.scope_id().with("delay");
                        let mut v = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(t.accepted() as f64);
                        let r = w::slider(ui, &p, 170.0, &mut v, &w::Range { min: 50.0, max: 1000.0, step: 10.0 }, true, "Accepted delay");
                        ui.label(RichText::new(format!("{v:.0} ms")).font(semi(13.0)).color(p.text));
                        if r.is_pointer_button_down_on() || r.dragged() { ui.data_mut(|d| d.insert_temp(id, v)); }
                        else {
                            ui.data_mut(|d| d.remove::<f64>(id));
                            if v as u32 != t.accepted() { change = Some(Target { delay: v as u32, ..t.clone() }); }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(34.0);
                        let late = state.of > 200 && state.late * 200 > state.of;
                        let text = if !state.note.is_empty() { state.note.clone() }
                            else if t.buffered { "Works with every Chromecast, about 10 seconds behind the computer.".into() }
                            else if !state.playing { "Plays when an app uses it. Lower is quicker; higher holds up better on a busy network.".into() }
                            else if late { format!("Delay now {} ms, but {} of the last {} pieces of sound came too late. Accept more delay if it crackles.", state.delay, state.late, state.of) }
                            else { format!("Delay now {} ms. {}", state.delay, if state.late == 0 { "All sound arrives in time.".into() } else { format!("{} of the last {} pieces of sound came too late.", state.late, state.of) }) };
                        ui.add(Label::new(RichText::new(text).font(body(12.5)).color(if late { p.text } else { p.text2 })).wrap());
                    });
                    if state.playing || !state.note.is_empty() { ui.ctx().request_repaint_after(std::time::Duration::from_secs(1)); }
                });
            }
        });
        if let Some(t) = change {
            if let Some(x) = self.set.streams.iter_mut().find(|x| x.key() == t.key()) { *x = t; }
            self.save();
        }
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
            w::separator(ui, &p);
            let mut on = self.set.visible;
            let about = format!("Other AudioDecks can find \"{}\" and send their sound here. It arrives as the input \"Other AudioDecks (Wi-Fi)\".", net::computer_name());
            if w::row(ui, &p, Some("AccessPointNetwork"), "Other AudioDecks can send sound here", Some(&about), 50.0, |ui| w::switch(ui, &p, &mut on, "Other AudioDecks can send sound here").changed()) { self.set.visible = on; self.save(); }
        });
        if let Some((t, u)) = set {
            self.set.streams.retain(|x| x.key() != t.key());
            if u != Use::Off {
                self.toast(format!("{} is now an {}. It is under My devices.", t.name, if u == Use::Input { "input" } else { "output" }), false);
                self.set.streams.push(Target { used: u, ..t });
            }
            self.save();
            // it is in the device list at once
            self.rescan();
        }
    }
}
