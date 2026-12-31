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
            let mut get: Option<Option<&'static str>> = None;
            let busy = self.pages.busy;
            for c in &ALL {
                let (version, updated) = c.version();
                let new = self.pages.updates.iter().find(|u| u.0 == c.id).map(|u| u.1.clone());
                let about = format!("{}\nVersion {version}{}{}", c.about, if updated { " · updated" } else { "" }, new.as_ref().map_or(String::new(), |v| format!(" · {v} is available")));
                let wide = if updated { 130.0 } else { 0.0 } + if new.is_some() { 120.0 } else { 0.0 };
                let (up, back) = ui.push_id(c.id, |ui| w::row(ui, &p, Some(c.icon), c.name, Some(&about), wide, |ui| {
                    let up = new.is_some() && ui.add_enabled_ui(!busy, |ui| w::button(ui, &p, "Update", Some("Download"), true).clicked()).inner;
                    (up, updated && w::button(ui, &p, "Original", Some("Restore"), false).on_hover_text("Back to the version that came with AudioDeck").clicked())
                })).inner;
                if up { get = Some(Some(c.id)); }
                if back { if let Err(e) = c.original() { self.toast(e, true); } self.rescan(); self.component_news(); }
                w::separator(ui, &p);
            }
            if ui.add_enabled_ui(!busy, |ui| w::button(ui, &p, if busy { "Updating…" } else { "Update all" }, Some("Download"), self.pages.updates.is_empty()).clicked()).inner { get = Some(None); }
            if let Some(only) = get {
                self.pages.busy = true;
                let url = self.library_url();
                self.spawn(move || super::update(&url, only), |a, r| {
                    a.pages.busy = false;
                    match r {
                        Ok(v) if v.is_empty() => a.toast("Everything is up to date", false),
                        Ok(v) => { a.rescan(); a.component_news(); a.toast(format!("Updated: {}", v.join(", ")), false); }
                        Err(e) => a.toast(format!("Not updated: {e}"), true),
                    }
                });
            }
            w::caption(ui, &p, "AudioDeck looks for updates when it starts, if \"Look for profiles and updates\" is on, and when you click the button. It never installs one by itself, and sends nothing about your computer.");
        });
    }
}
