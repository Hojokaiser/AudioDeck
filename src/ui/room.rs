//! The room correction: drag each speaker to where it stands; nearer ones are delayed and turned down.

use super::theme::semi;
use super::theme::body;
use super::widgets as w;
use crate::app::App;
use crate::effects::Chain;
use crate::system::Endpoint;
use eframe::egui::*;

impl App {
    /// The switch for the room correction and what it does to each speaker. True when something was changed.
    pub fn room_table(&mut self, ui: &mut Ui, c: &mut Chain, e: &Endpoint) -> bool {
        let p = self.pal.clone();
        let names: Vec<String> = e.channels.iter().map(|x| x.0.clone()).collect();
        let mut changed = false;
        ui.horizontal(|ui| {
            let mut on = c.room;
            if w::switch(ui, &p, &mut on, "Correct for where the speakers stand").changed() {
                c.room = on;
                for n in &names { c.spots.entry(n.clone()).or_insert_with(|| w::usual_place(n)); }
                changed = true;
            }
            w::label(ui, "Correct for where they stand", semi(13.5), p.text);
        });
        w::caption(ui, &p, "Drag each speaker to where it is. Nearer ones wait a moment and play softer, so all arrive together and equally loud.");
        let placed = c.placed(&names);
        let cell = |ui: &mut Ui, t: &str, f: FontId, col: Color32| { ui.add(Label::new(RichText::new(t).font(f).color(col)).wrap_mode(TextWrapMode::Extend)); };
        Grid::new(("room", &e.id)).num_columns(4).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
            for t in ["", "Away", "Waits", "Level"] { cell(ui, t, semi(11.5), p.text2); }
            ui.end_row();
            for (i, n) in names.iter().enumerate() {
                let short = w::SPOTS.iter().find(|s| s.4 == n).map_or(n.as_str(), |s| s.3);
                cell(ui, short, body(12.5), p.text);
                cell(ui, &format!("{:.1} m", c.spots.get(n).copied().unwrap_or_else(|| w::usual_place(n)).distance()), body(12.5), p.text2);
                let (d, l) = placed.get(i).copied().unwrap_or_default();
                cell(ui, &if c.room { format!("{:.1} ms", d * 1000.0) } else { "–".into() }, body(12.5), p.text2);
                cell(ui, &if c.room { format!("{l:+.1} dB") } else { "–".into() }, body(12.5), p.text2);
                ui.end_row();
            }
        });
        if c.spots.iter().any(|(n, s)| *s != w::usual_place(n)) && w::button(ui, &p, "Usual places", Some("Restore"), false).clicked() {
            for n in &names { c.spots.insert(n.clone(), w::usual_place(n)); }
            changed = true;
        }
        changed
    }
}
