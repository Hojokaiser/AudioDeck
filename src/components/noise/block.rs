//! The Noise block, the same for every microphone, output and app.

use super::{data, engine::available};
use crate::app::App;
use crate::effects::{self, Chain};
use crate::system::{Dir, Endpoint};
use crate::ui::theme::Look;
use crate::ui::widgets as w;
use eframe::egui::*;

impl App {
    pub fn noise_effects(&mut self, ui: &mut Ui, c: &mut Chain, e: &Endpoint) {
        let p = self.pal.clone();
        let mic = e.dir == Dir::In;
        let d = data();
        self.head(ui, "@effects/mic", "Noise", None);
        w::card(ui, &p, |ui| {
            // off values, what they start with, and what they do
            let mut list = vec![];
            if available() {
                let about = if mic { "Takes fans, keyboards and street noise out while you talk, so others hear only your voice." }
                    else if effects::is_app(e) { "Takes the noise around voices out of this app, for calls and videos. Not for music: it loses detail." }
                    else { "Takes the noise around voices out of what you hear, for calls and videos. Music loses detail: pick only your call app under \"Equalizer for\"." };
                list.push(("AccountVoice", "Noise cancellation", about, "%", d.cancel.range(), 0.0, d.cancel.start, &mut c.noise));
            }
            if mic { list.push(("SineWave", "Cut rumble", "Removes desk bumps, wind and hum below your voice", "Hz", d.rumble.range(), 0.0, d.rumble.start, &mut c.low_cut)); }
            if mic && cfg!(target_os = "linux") { list.insert(list.len() - 1, ("MicrophoneOff", "Noise gate", "Silence when you aren't talking: no fan, keyboard or room noise. The level is how loud you must be to be heard.", "dB", d.gate.range(), -90.0, d.gate.start, &mut c.gate)); }
            let texts: Vec<_> = list.iter().map(|x| (x.0, x.1, x.2)).collect();
            // sliders have room for the explanation themselves
            let both = p.look != Look::Slider;
            let count = list.len();
            let mut draw = |ui: &mut Ui, i: Option<usize>| match i {
                Some(i) => {
                    let (icon, label, hint, unit, range, off, start, v) = &mut list[i];
                    let on = **v > *off;
                    let mut x = if on { **v } else { *start } as f64;
                    let s = w::Strip { icon, label, hint: Some(hint), on, enabled: true, range: *range, unit, note: None, level: None, decibels: false, shine: false, button: Some((if on { "On" } else { "Off" }, on, true)) };
                    let (changed, clicked) = w::strip(ui, &p, &s, &mut x);
                    if clicked { **v = if on { *off } else { *start }; } else if changed { **v = x as f32; }
                }
                None => for (i, (icon, name, text)) in texts.iter().enumerate() { if i > 0 { w::separator(ui, &p); } w::row(ui, &p, Some(icon), name, Some(text), 0.0, |_| {}); },
            };
            if both { w::strips_and(ui, &p, count, draw); } else { w::strips(ui, &p, count, |ui, i| draw(ui, Some(i))); }
        });
    }
}
