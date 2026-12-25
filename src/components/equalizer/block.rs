//! The Equalizer block, the same for every device, microphone and app: Basic or Expert, left and right, presets.

use super::band::{BAND_LABELS, BANDS, Band};
use super::{data, graph};
use crate::app::App;
use crate::effects::Chain;
use crate::system::{Dir, Endpoint};
use crate::ui::theme::body;
use crate::ui::widgets::{self as w, Seg};
use eframe::egui::*;

impl App {
    pub fn equalizer(&mut self, ui: &mut Ui, c: &mut Chain, key: &str, e: &Endpoint) {
        let p = self.pal.clone();
        // Basic: ten fixed bands and presets. Expert: any bands, over the live spectrum
        let segs = [Seg { label: "Basic", icon: Some("Tune"), on: !c.expert }, Seg { label: "Expert", icon: Some("ChartBellCurveCumulative"), on: c.expert }];
        if let Some(i) = w::segmented(ui, &p, w::segmented_width(ui, &segs), &segs) {
            c.expert = i == 1;
            // the first time, expert starts from what basic was set to
            if c.expert && c.custom.is_empty() { c.custom = BANDS.iter().zip(c.bands).map(|(f, g)| Band { freq: *f, gain: g, q: 1.41, ..Default::default() }).collect(); }
            if c.expert && c.right_custom.is_empty() { c.right_custom = BANDS.iter().zip(c.right_bands).map(|(f, g)| Band { freq: *f, gain: g, q: 1.41, ..Default::default() }).collect(); }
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
        let all: Vec<(String, [f32; 10])> = data().presets.iter().map(|x| (x.name.clone(), x.bands)).chain(self.set.my_presets.iter().cloned()).collect();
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
                    if data().presets.iter().any(|x| x.name.eq_ignore_ascii_case(&name)) { self.toast("That name belongs to a built-in preset", true); } else {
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
        if let Some(i) = ui.push_id(key, |ui| graph::basic(ui, &p, 280.0, &mut g, &labels, data().range, c.on, &live)).inner { c.bands[i] = g[i] as f32; }
    }
    /// What the device plays (or hears) right now, split into frequencies; empty where it can't be measured.
    pub fn live_spectrum(&mut self, ui: &Ui, e: &Endpoint) -> Vec<f32> {
        if !cfg!(target_os = "linux") || !self.set.meters { return vec![]; }
        // an app's own equalizer: what its stand-in carries
        let id = if crate::effects::is_app(e) { crate::effects::app_node(e) } else { e.id.clone() };
        let source = if e.dir == Dir::Out { format!("{id}.monitor") } else { id };
        let ctx = ui.ctx().clone();
        self.spectrum.get(&source, move || ctx.request_repaint_after(std::time::Duration::from_millis(50)))
    }
}
