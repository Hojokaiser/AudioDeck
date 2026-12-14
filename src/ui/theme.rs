//! Colours, fonts and skins (profiles/skins/<id>/skin.json).

use crate::profile::load_json;
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextureHandle};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Skin {
    pub name: String,
    pub theme: String,
    pub colors: HashMap<String, String>,
    pub images: HashMap<String, String>,
    pub corner_radius: Option<f32>,
    pub effect_display: Option<String>,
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

#[derive(Debug, Clone)]
pub struct Palette {
    pub dark: bool, pub radius: f32, pub knobs: bool,
    pub bg: Color32, pub rail: Color32, pub card: Color32, pub card_hover: Color32, pub stroke: Color32, pub track: Color32, pub hover: Color32, pub selected: Color32,
    pub control: Color32, pub control_hover: Color32, pub text: Color32, pub text2: Color32, pub text3: Color32, pub a: Color32, pub b: Color32, pub on_accent: Color32,
    pub hero: Color32, pub hero_end: Color32, pub hero_stroke: Color32, pub plot: Color32, pub grid: Color32, pub good: Color32, pub bad: Color32,
}

pub fn parse_color(s: &str) -> Option<Color32> {
    let h = s.strip_prefix('#')?;
    if !h.is_ascii() { return None; }
    let n = u32::from_str_radix(h, 16).ok()?;
    let [x, r, g, b] = n.to_be_bytes();
    match h.len() { 6 => Some(Color32::from_rgb(r, g, b)), 8 => Some(Color32::from_rgba_unmultiplied(r, g, b, x)), _ => None }
}

impl Palette {
    pub fn new(s: &Skin) -> Palette {
        let c = |k: &str, d: &str| s.colors.get(k).and_then(|v| parse_color(v)).or_else(|| parse_color(d)).unwrap();
        Palette {
            dark: s.theme.eq_ignore_ascii_case("dark"), radius: s.corner_radius.unwrap_or(12.0).clamp(0.0, 30.0), knobs: s.effect_display.as_deref() == Some("knob"),
            bg: c("background", "#EEF0F3"), rail: c("sidebar", "#FFFFFF"), card: c("card", "#FFFFFF"), card_hover: c("cardHover", "#F7F8FA"), stroke: c("stroke", "#E2E5EA"),
            track: c("track", "#D9DDE3"), hover: c("hover", "#F3F4F7"), selected: c("selected", "#FFF0E5"), control: c("control", "#F1F2F5"), control_hover: c("controlHover", "#E7E9EE"),
            text: c("text", "#1D2026"), text2: c("text2", "#5B6170"), text3: c("text3", "#7A8090"), a: c("accentA", "#F26A1B"), b: c("accentB", "#FF9B42"), on_accent: c("onAccent", "#FFFFFF"),
            hero: c("hero", "#FFF2E8"), hero_end: c("heroEnd", "#FFFFFF"), hero_stroke: c("heroStroke", "#FAD9C2"), plot: c("plot", "#F8F9FB"), grid: c("grid", "#E9ECF0"),
            good: c("good", "#1FA855"), bad: c("bad", "#E5484D"),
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

pub fn body(s: f32) -> FontId { FontId::new(s, FontFamily::Proportional) }
pub fn semi(s: f32) -> FontId { FontId::new(s, FontFamily::Name("semi".into())) }
pub fn bold(s: f32) -> FontId { FontId::new(s, FontFamily::Name("bold".into())) }
pub fn icon_font(s: f32) -> FontId { FontId::new(s, FontFamily::Name("mdi".into())) }

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    for (n, d) in [("inter", &include_bytes!("../../assets/fonts/Inter-Regular.ttf")[..]), ("semi", include_bytes!("../../assets/fonts/Inter-SemiBold.ttf")), ("bold", include_bytes!("../../assets/fonts/Inter-Bold.ttf")), ("mdi", include_bytes!("../../assets/fonts/mdi.ttf"))] {
        f.font_data.insert(n.into(), Arc::new(FontData::from_static(d)));
    }
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (fam, n) in [(FontFamily::Proportional, "inter"), (FontFamily::Name("semi".into()), "semi"), (FontFamily::Name("bold".into()), "bold"), (FontFamily::Name("mdi".into()), "mdi")] {
        f.families.insert(fam, std::iter::once(n.to_string()).chain(fallback.iter().cloned()).collect());
    }
    ctx.set_fonts(f);
}

/// Pictures from profile folders, loaded once and again when the file changes.
#[derive(Default)]
pub struct Images { cache: HashMap<PathBuf, (Option<std::time::SystemTime>, Option<TextureHandle>)>, built_in: HashMap<String, TextureHandle> }

impl Images {
    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        if let Some((_, t)) = self.cache.get(path) { return t.clone(); }
        let load = || {
            let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
            let img = if img.width().max(img.height()) > 1600 { img.thumbnail(1600, 1600) } else { img }.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            Some(ctx.load_texture(path.to_string_lossy(), egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), opts))
        };
        let t = load();
        self.cache.insert(path.into(), (std::fs::metadata(path).and_then(|m| m.modified()).ok(), t.clone()));
        t
    }
    /// A picture that is part of the program, changed by `edit` once.
    pub fn built_in(&mut self, ctx: &egui::Context, key: &str, file: &[u8], edit: impl FnOnce(&mut image::RgbaImage)) -> Option<TextureHandle> {
        if let Some(t) = self.built_in.get(key) { return Some(t.clone()); }
        let mut img = image::load_from_memory(file).ok()?.to_rgba8();
        edit(&mut img);
        let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let t = ctx.load_texture(key, egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), opts);
        self.built_in.insert(key.into(), t.clone());
        Some(t)
    }
    pub fn forget_changed(&mut self) { self.cache.retain(|p, (m, _)| std::fs::metadata(p).and_then(|x| x.modified()).ok() == *m); }
}
