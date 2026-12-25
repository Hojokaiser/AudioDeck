//! The Virtual 7.1 block on the Speakers page: the switch, and the floor plan with the eight speakers.

use super::{SPEAKERS, data, node_of};
use crate::app::App;
use crate::effects::{self, Support};
use crate::system::{Dir, Endpoint};
use crate::ui::theme::semi;
use crate::ui::widgets as w;
use eframe::egui::*;

impl App {
    /// It needs PipeWire, and headphones: over speakers it would sound wrong.
    pub fn can_surround(&self) -> bool {
        cfg!(target_os = "linux") && self.fx == Support::Yes && self.dev.as_ref().is_some_and(|d| self.setup_end(d).is_some_and(|e| e.channels.len() >= 2 && (self.on_phones(d, &e) || self.set.surround.get(&effects::key(&e)).is_some_and(|s| s.on))))
    }
    pub fn surround_block(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(e) = self.dev.as_ref().and_then(|d| self.setup_end(d)) else { return };
        let key = effects::key(&e);
        let old = self.set.surround.get(&key).cloned().unwrap_or_default();
        let mut s = old.clone();
        self.head(ui, "@speakers/surround", "Virtual 7.1", None);
        w::card(ui, &p, |ui| {
            w::row(ui, &p, Some("SurroundSound"), "Virtual 7.1 surround", Some("Games and films play on eight speakers around you, through any headphones. Music is usually best with it off."), 50.0, |ui| w::switch(ui, &p, &mut s.on, "Virtual 7.1 surround"));
            if !s.on { return; }
            w::separator(ui, &p);
            let mut spots = s.places();
            let side = 230.0;
            let narrow = ui.available_width() < side + 316.0;
            let width = if narrow { ui.available_width() } else { ui.available_width() - side - 16.0 };
            let before = self.speaker;
            w::beside(ui, narrow, |ui| {
                let (_, moved) = w::speaker_map(ui, &p, width, 16, 0, &mut self.speaker, Some(&mut spots));
                if moved { s.spots = spots; }
                ui.vertical(|ui| {
                    w::label(ui, "Your virtual speakers", semi(15.0), p.text);
                    w::caption(ui, &p, "Click one to hear it. Drag it to where its sound should come from; nearer ones are louder.");
                    if !s.spots.is_empty() && w::button(ui, &p, "Usual places", Some("Restore"), false).clicked() { s.spots.clear(); }
                    ui.add_space(6.0);
                    w::caption(ui, &p, "Start a game or film after switching this on, and choose 7.1 in it if it asks. Switch this off when you use real speakers.");
                    w::caption(ui, &p, "Measured by Bill Gardner and Keith Martin, MIT Media Lab.");
                });
            });
            // the picked speaker plays the test sound
            if self.speaker != before && let Some(spot) = self.speaker.and_then(|x| w::SPOTS.iter().find(|y| y.0 == x)) && let Some(i) = SPEAKERS.iter().position(|x| x.0 == spot.4) && self.pages.testing.is_none() {
                let to = Endpoint { id: node_of(&e.id), channels: SPEAKERS.iter().map(|x| (x.0.to_string(), 1.0)).collect(), layout: SPEAKERS.map(|x| x.1).join(","), dir: Dir::Out, ..e.clone() };
                self.start_test(&to, i);
            }
        });
        // a place that is the usual one again needn't be kept
        let usual = data().places();
        s.spots.retain(|k, v| usual.get(k) != Some(v));
        if s != old { self.set.surround.insert(key, s); self.save(); }
    }
}
