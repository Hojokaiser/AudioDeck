//! The theme engine: colours, shapes and backgrounds of the whole app. The themes are folders (profiles/skins/<id>/skin.json);
//! what they leave out, and the ready colours in Settings, are in themes.json.

mod color;
mod fonts;
mod images;
pub use color::*;
pub use fonts::*;
pub use images::Images;

use crate::profile::load_json;
use eframe::egui::{self, Color32, FontId};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

#[derive(Debug, Clone, Deserialize)]
pub struct Accent { pub name: String, pub color: String }
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Themes {
    pub corner_radius: f32,
    /// The ready colours in Settings.
    pub accents: Vec<Accent>,
    /// What a theme gets for every colour it doesn't name.
    pub colors: HashMap<String, String>,
}
static DATA: super::Data<Themes> = super::Data::new("themes");
static BUILT_IN: LazyLock<Themes> = LazyLock::new(|| super::parse(super::get("themes").built_in).expect("themes.json"));
pub fn data() -> Arc<Themes> { DATA.get() }
pub fn forget() { DATA.forget(); }
pub fn check(text: &str) -> Result<(), String> {
    let t: Themes = super::parse(text)?;
    if t.accents.is_empty() || t.accents.len() > 8 { return Err("there must be 1 to 8 ready colours".into()); }
    match t.colors.values().chain(t.accents.iter().map(|a| &a.color)).find(|c| parse_color(c).is_none()) { Some(c) => Err(format!("\"{c}\" isn't a colour")), None => Ok(()) }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Skin {
    pub name: String,
    pub theme: String,
    pub colors: HashMap<String, String>,
    pub images: HashMap<String, String>,
    pub corner_radius: Option<f32>,
    pub background_opacity: Option<f32>,
    #[serde(skip)] pub id: String,
    #[serde(skip)] pub folder: PathBuf,
}

impl Skin {
    pub fn image(&self, name: &str) -> Option<PathBuf> {
        let f = self.images.get(name)?;
        let f = f.strip_prefix("skin:").unwrap_or(f);
        Some(self.folder.join(f)).filter(|p| p.is_file())
    }
}

pub fn discover(roots: &[(String, PathBuf)]) -> Vec<Skin> {
    let mut by_id = BTreeMap::new();
    for (_, root) in roots {
        for d in std::fs::read_dir(root.join("skins")).into_iter().flatten().flatten() {
            let Ok(mut s) = load_json::<Skin>(&d.path().join("skin.json")) else { continue };
            s.id = d.file_name().to_string_lossy().into_owned();
            s.folder = d.path();
            if s.name.trim().is_empty() { s.name = s.id.clone(); }
            by_id.insert(s.id.clone(), s);
        }
    }
    let mut v: Vec<_> = by_id.into_values().collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// How every level in the app is drawn. The user's choice, the same on all pages and for all devices.
/// How on and off looks, for the whole app or one item.
pub const SWITCH: &str = "switch";
pub const TICK: &str = "tick";
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Look { #[default] Fader, Knob, Slider }
impl Look {
    pub const ALL: [Look; 3] = [Look::Fader, Look::Knob, Look::Slider];
    pub fn id(self) -> &'static str { match self { Look::Fader => "fader", Look::Knob => "knob", Look::Slider => "slider" } }
    pub fn of(id: &str) -> Look { Look::ALL.into_iter().find(|l| l.id() == id).unwrap_or_default() }
    /// One of them, named short.
    pub fn one(self) -> &'static str { match self { Look::Fader => "Soundboard", Look::Knob => "Arc", Look::Slider => "Slider" } }
    pub fn name(self) -> &'static str { match self { Look::Fader => "Soundboard", Look::Knob => "Knobs", Look::Slider => "Sliders" } }
}

#[derive(Debug, Clone)]
pub struct Palette {
    pub dark: bool, pub radius: f32, pub look: Look,
    /// On and off drawn as a tick box instead of a switch.
    pub tick: bool,
    /// Size of levels and pictures, 1 is normal.
    pub scale: f32,
    pub bg: Color32, pub rail: Color32, pub card: Color32, pub card_hover: Color32, pub stroke: Color32, pub track: Color32, pub hover: Color32, pub selected: Color32,
    pub control: Color32, pub control_hover: Color32, pub text: Color32, pub text2: Color32, pub text3: Color32, pub a: Color32, pub b: Color32, pub on_accent: Color32,
    pub hero: Color32, pub hero_end: Color32, pub hero_stroke: Color32, pub plot: Color32, pub grid: Color32, pub good: Color32, pub bad: Color32,
}

impl Palette {
    /// With the look and size the user gave one thing.
    pub fn styled(&self, s: &crate::layout::Style) -> Palette {
        let tick = match s.look.as_deref() { Some(TICK) => true, Some(SWITCH) => false, _ => self.tick };
        let look = s.look.as_deref().filter(|l| *l != TICK && *l != SWITCH).map_or(self.look, Look::of);
        Palette { look, tick, scale: s.scale().unwrap_or(self.scale), ..self.clone() }
    }
    /// The same style in another colour: everything tinted follows it, greys and text stay.
    pub fn recolour(&mut self, to: Color32) {
        let ([h0, ..], [h1, s1, _]) = (hsv(self.a), hsv(to));
        // a colour that can't be told from the cards would hide every switch and slider
        let mut a = to;
        for _ in 0..40 { if contrast(a, self.card) >= 2.6 { break; } a = a.lerp_to_gamma(if self.dark { Color32::WHITE } else { Color32::BLACK }, 0.06); }
        let [_, sb, vb] = hsv(self.b);
        let turn = |c: Color32, s: f32, v: f32| rgb([h1 + ((hsv(c)[0] - h0 + 0.5).rem_euclid(1.0) - 0.5) * 0.3, s, v]);
        self.b = turn(self.b, (hsv(a)[1] * (sb + 0.1)).min(1.0), vb.max(hsv(a)[2]));
        for c in [&mut self.selected, &mut self.hero, &mut self.hero_end, &mut self.hero_stroke] { let [_, s, v] = hsv(*c); *c = rgb([h1, s * s1.min(1.0), v]); }
        self.a = a;
        self.on_accent = if contrast(a, Color32::WHITE) >= 2.4 { Color32::WHITE } else { Color32::from_rgb(0x14, 0x15, 0x18) };
    }
    pub fn new(s: &Skin) -> Palette {
        let d = data();
        let c = |k: &str| [&s.colors, &d.colors, &BUILT_IN.colors].iter().find_map(|m| parse_color(m.get(k)?)).unwrap_or(Color32::GRAY);
        Palette {
            dark: s.theme.eq_ignore_ascii_case("dark"), radius: s.corner_radius.unwrap_or(d.corner_radius).clamp(0.0, 30.0), look: Look::default(), tick: false, scale: 1.0,
            bg: c("background"), rail: c("sidebar"), card: c("card"), card_hover: c("cardHover"), stroke: c("stroke"),
            track: c("track"), hover: c("hover"), selected: c("selected"), control: c("control"), control_hover: c("controlHover"),
            text: c("text"), text2: c("text2"), text3: c("text3"), a: c("accentA"), b: c("accentB"), on_accent: c("onAccent"),
            hero: c("hero"), hero_end: c("heroEnd"), hero_stroke: c("heroStroke"), plot: c("plot"), grid: c("grid"),
            good: c("good"), bad: c("bad"),
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let theme = if self.dark { egui::Theme::Dark } else { egui::Theme::Light };
        ctx.set_theme(theme);
        let r = egui::CornerRadius::same((self.radius * 0.66) as u8);
        ctx.style_mut_of(theme, |st| {
            let v = &mut st.visuals;
            v.panel_fill = self.bg;
            v.window_fill = self.card;
            v.window_stroke = egui::Stroke::new(1.0, self.stroke);
            v.extreme_bg_color = self.control;
            v.text_edit_bg_color = Some(self.control);
            v.override_text_color = Some(self.text);
            v.selection.bg_fill = self.a.gamma_multiply(0.35);
            v.selection.stroke = egui::Stroke::new(1.0, self.a);
            v.hyperlink_color = self.a;
            v.menu_corner_radius = r;
            for (w, bg, st) in [(&mut v.widgets.noninteractive, self.card, self.stroke), (&mut v.widgets.inactive, self.control, self.stroke), (&mut v.widgets.hovered, self.control_hover, self.text3),
                (&mut v.widgets.active, self.control_hover, self.a), (&mut v.widgets.open, self.control_hover, self.a)] {
                w.bg_fill = bg; w.weak_bg_fill = bg; w.bg_stroke = egui::Stroke::new(1.0, st); w.fg_stroke = egui::Stroke::new(1.0, self.text); w.corner_radius = r; w.expansion = 0.0;
            }
            st.spacing.item_spacing = egui::vec2(8.0, 8.0);
            st.spacing.button_padding = egui::vec2(12.0, 7.0);
            st.spacing.interact_size.y = 32.0;
            st.spacing.scroll.floating = true;
            st.text_styles = [(egui::TextStyle::Body, body(13.5)), (egui::TextStyle::Button, body(13.5)), (egui::TextStyle::Small, body(12.0)), (egui::TextStyle::Heading, semi(20.0)), (egui::TextStyle::Monospace, FontId::monospace(12.5))].into();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours_turn_around_and_back() { for c in ["#E4002B", "#2B7BFF", "#FFFFFF", "#000000", "#12AB34", "#808080"] { assert_eq!(hex(rgb(hsv(parse_color(c).unwrap()))), c); } }
    #[test]
    fn any_colour_stays_usable() {
        for theme in ["Dark", "Light"] { for c in ["#000000", "#FFFFFF", "#FFFF00", "#0000FF", "#2B7BFF", "#101010"] {
            let mut s = Skin { theme: theme.into(), ..Default::default() };
            if theme == "Dark" { s.colors.insert("card".into(), "#151517".into()); }
            let mut p = Palette::new(&s);
            p.recolour(parse_color(c).unwrap());
            assert!(contrast(p.a, p.card) >= 2.6, "{theme} {c}");
            assert!(contrast(p.a, p.on_accent) >= 2.4, "{theme} {c}");
        } }
    }
}
