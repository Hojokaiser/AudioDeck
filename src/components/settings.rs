//! The list of components in Settings: which version each one has, and the button that updates them.

use super::ALL;
use crate::app::App;
use crate::ui::widgets as w;
use eframe::egui::*;

impl App {
    pub fn components(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        w::section(ui, &p, "Components", Some("The parts AudioDeck is made of. Each can get new settings and pictures on its own, without a new AudioDeck. What you set yourself stays."));
        w::card(ui, &p, |ui| {
            for c in &ALL {
                let (version, updated) = c.version();
                let about = format!("{}\nVersion {version}{}", c.about, if updated { " · updated" } else { "" });
                let back = ui.push_id(c.id, |ui| w::row(ui, &p, Some(c.icon), c.name, Some(&about), if updated { 130.0 } else { 0.0 }, |ui| updated && w::button(ui, &p, "Original", Some("Restore"), false).on_hover_text("Back to the version that came with AudioDeck").clicked())).inner;
                if back { if let Err(e) = c.original() { self.toast(e, true); } self.rescan(); }
                w::separator(ui, &p);
            }
            let busy = self.pages.busy;
            if ui.add_enabled_ui(!busy, |ui| w::button(ui, &p, if busy { "Updating…" } else { "Update components" }, Some("Download"), true).clicked()).inner {
                self.pages.busy = true;
                let url = self.library_url();
                self.spawn(move || super::update(&url), |a, r| {
                    a.pages.busy = false;
                    match r {
                        Ok(v) if v.is_empty() => a.toast("Everything is up to date", false),
                        Ok(v) => { a.rescan(); a.toast(format!("Updated: {}", v.join(", ")), false); }
                        Err(e) => a.toast(format!("Not updated: {e}"), true),
                    }
                });
            }
            w::caption(ui, &p, "AudioDeck looks for updates on GitHub only when you click the button. Nothing about your computer is sent.");
        });
    }
}
