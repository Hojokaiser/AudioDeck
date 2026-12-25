//! Pages described by JSON (panels/*.json) drawn with the app's controls.

use super::edit::{Catalog, main_switch};
use super::phones::{self, Phones};
use super::theme::{Images, Palette, body, bold, semi};
use super::widgets::{self as w, Range, Seg, Spk};
use crate::layout::Layout as Arranged;
use crate::profile::{Profile, ValueDef, Variant};
use crate::session::{Session, Val};
use eframe::egui::{self, *};
use indexmap::IndexMap;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppNav { pub output_switch: Option<String>, pub navigation: Vec<NavEntry> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct NavEntry { pub header: Option<String>, pub panel: Option<String> }

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PanelDef { pub id: String, pub title: String, pub icon: Option<String>, pub subtitle: Option<String>, pub image: Option<String>, pub sections: Vec<SectionDef> }

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SectionDef { pub title: Option<String>, pub overline: Option<String>, pub description: Option<String>, pub icon: Option<String>, pub image: Option<String>, pub style: String, pub controls: Vec<ControlDef>, pub when: Option<When> }
impl Default for SectionDef { fn default() -> Self { SectionDef { title: None, overline: None, description: None, icon: None, image: None, style: "card".into(), controls: vec![], when: None } } }

/// Only shown while a setting has this value, e.g. speaker settings while the speakers play.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct When { pub bind: String, pub is: String }

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlDef {
    #[serde(rename = "type")] pub kind: String,
    pub label: Option<String>, pub description: Option<String>, pub icon: Option<String>, pub image: Option<String>, pub text: Option<String>,
    pub bind: Option<String>, pub toggle: Option<String>, pub level: Option<String>,
    pub unit: Option<String>, pub min: f64, pub max: f64, pub step: f64, pub scale: Option<f64>, pub height: Option<f32>,
    pub panel: Option<String>, pub action: Option<String>,
    pub options: Vec<OptionDef>, pub items: Vec<ControlDef>, pub bands: Vec<String>, pub band_labels: Vec<String>,
    pub enable: Option<String>, pub preamp: Option<String>, pub range: f64, pub preamp_range: f64,
    pub mode: Option<String>, pub output: Option<String>, pub levels: HashMap<String, String>, pub polarity: HashMap<String, String>, pub surround: Option<String>, pub confirm: Option<String>, pub when: Option<When>,
    /// Its place in the catalog; empty for a part of another control.
    #[serde(skip)] pub home: String,
    /// The control it is a part of.
    #[serde(skip)] pub parent: String,
}
impl ControlDef {
    pub fn is_level(&self) -> bool { matches!(self.kind.as_str(), "effect" | "slider") }
    fn style_id(&self) -> &str { if self.home.is_empty() { &self.parent } else { &self.home } }
    /// Whether it can have a look, and a size, of its own.
    pub fn styles(&self) -> (bool, bool) { (self.kind == "toggle" || self.is_level() || (self.kind == "speakers" && !self.levels.is_empty()), self.is_level() || matches!(self.kind.as_str(), "eq" | "speakers" | "image" | "device")) }
    /// Names this control within its block.
    pub fn key(&self) -> Option<&String> { self.bind.as_ref().or(self.toggle.as_ref()).or(self.level.as_ref()).or(self.bands.first()).or(self.label.as_ref()) }
}
impl Default for ControlDef {
    fn default() -> Self {
        ControlDef { kind: String::new(), label: None, description: None, icon: None, image: None, text: None, bind: None, toggle: None, level: None, unit: None, min: 0.0, max: 100.0, step: 1.0,
            scale: None, height: None, panel: None, action: None, options: vec![], items: vec![], bands: vec![], band_labels: vec![], enable: None, preamp: None, range: 12.0, preamp_range: 6.0, mode: None, output: None,
            levels: HashMap::new(), polarity: HashMap::new(), surround: None, confirm: None, when: None, home: String::new(), parent: String::new() }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct OptionDef { pub label: String, pub description: Option<String>, pub icon: Option<String>, pub image: Option<String>, pub value: Option<Val> }
impl OptionDef { pub fn val(&self) -> Val { self.value.clone().unwrap_or_else(|| Val::Text(self.label.clone())) } }

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct EqPreset { pub name: String, pub gains: Vec<f64> }

/// A page with every value, for profiles that have no panels yet.
pub fn auto_panel(p: &Profile) -> PanelDef {
    let controls = p.values.iter().map(|(name, v)| {
        let c = ControlDef { label: Some(v.label.clone().unwrap_or_else(|| name.clone())), bind: Some(name.clone()), icon: Some("Tune".into()), ..Default::default() };
        match v.kind.as_str() {
            "bool" => ControlDef { kind: "toggle".into(), ..c },
            "enum" => ControlDef { kind: "segmented".into(), options: v.options.iter().flatten().map(|(k, _)| OptionDef { label: k.clone(), ..Default::default() }).collect(), ..c },
            _ => {
                let (min, max) = (v.min.unwrap_or(0.0), v.max.unwrap_or(if v.control.is_some() { 100.0 } else { 1.0 }));
                ControlDef { kind: "slider".into(), min, max, step: if max - min > 10.0 { 1.0 } else { 0.01 }, unit: v.control.as_ref().map(|_| "%".into()), ..c }
            }
        }
    }).collect();
    PanelDef { id: "values".into(), title: "All settings".into(), icon: Some("Tune".into()), subtitle: Some("Everything this profile knows about the device.".into()), sections: vec![SectionDef { controls, ..Default::default() }], ..Default::default() }
}

/// Values shown on screen and the open device behind them.
#[derive(Default)]
pub struct Hub {
    pub values: HashMap<String, Val>,
    pub db: HashMap<String, f64>,
    pub missing: HashSet<String>,
    pub defs: IndexMap<String, ValueDef>,
    pub session: Option<Session>,
    pub written: HashMap<String, Instant>,
}
impl Hub {
    pub fn get(&self, k: &str) -> Option<&Val> { self.values.get(k) }
    pub fn on(&self, k: &Option<String>) -> Option<bool> { k.as_ref().and_then(|k| self.get(k)).map(Val::on) }
    pub fn has(&self, k: &str) -> bool { self.defs.contains_key(k) && !self.missing.contains(k) }
    pub fn write(&mut self, k: &str, v: Val) {
        self.values.insert(k.into(), v.clone());
        self.written.insert(k.into(), Instant::now());
        if let Some(s) = &self.session { s.write(k, v); }
    }
    /// A value from the device. Ignored right after the user changed it: it may still be the old one.
    pub fn load(&mut self, k: String, v: Val) {
        if self.written.get(&k).is_some_and(|t| t.elapsed() < Duration::from_millis(700)) { return; }
        self.values.insert(k, v);
    }
}

/// Over-ear, headset or in-ear: those that the device can be. `width` is for all three.
pub fn phone_kinds(ui: &mut Ui, p: &Palette, width: f32, can: &[Phones], now: Phones) -> Option<Phones> {
    if can.len() < 2 { return None; }
    let width = width * can.len() as f32 / 3.0;
    let segs: Vec<_> = can.iter().map(|k| Seg { label: k.name(), icon: None, on: *k == now }).collect();
    w::segmented(ui, p, width, &segs).map(|i| can[i])
}

pub enum Go { Page(String), Variant(String), Action(String), Confirm { message: String, key: String }, TestSide(usize), Speakers(u32), Pref(String, String) }

pub struct Ctx<'a> {
    pub p: &'a Palette,
    pub hub: &'a mut Hub,
    pub images: &'a mut Images,
    pub profile: Option<&'a Profile>,
    pub variant: Option<&'a Variant>,
    pub panels: &'a IndexMap<String, PanelDef>,
    pub presets: &'a [EqPreset],
    pub device_title: &'a str,
    pub device_icon: &'a str,
    /// The device itself is a headset, headphones or earphones.
    pub worn: bool,
    pub status: (&'a str, Color32),
    pub phones: Phones,
    pub wear: &'a [Phones],
    /// The user's own picture of the device.
    pub device_picture: Option<std::path::PathBuf>,
    /// How the user arranged this device's pages, and everything there is to arrange.
    pub layout: &'a Arranged,
    pub catalog: &'a Catalog,
    pub edit: bool,
    /// A folding title is already drawn above the block.
    pub titled: bool,
    /// Where each control was drawn (catalog id, place), collected while editing.
    pub spots: Vec<(String, Rect)>,
    /// Strips of the Mixer's own drawn in the same row as the block's levels, and what was done to them.
    pub extra: Vec<w::Extra>,
    pub extra_out: Vec<w::ExtraHit>,
    pub extra_drawn: bool,
    /// The side a test sound is playing on.
    pub testing: Option<usize>,
    pub speaker: &'a mut Option<Spk>,
    pub go: &'a mut Vec<Go>,
    /// What the device plays right now, split into frequencies, behind its own equalizer.
    pub live: Vec<f32>,
}

impl Ctx<'_> {
    fn usable(&self, keys: &[&Option<String>]) -> bool { keys.iter().filter_map(|k| k.as_ref()).any(|k| self.hub.has(k)) }

    /// Controls for things this particular card doesn't have are left out.
    fn visible(&self, c: &ControlDef) -> bool { self.fits(&c.when) && self.exists(c) }
    /// Not known yet counts as yes.
    fn fits(&self, w: &Option<When>) -> bool { w.as_ref().is_none_or(|w| self.hub.get(&w.bind).is_none_or(|v| v.text().eq_ignore_ascii_case(&w.is))) }
    fn exists(&self, c: &ControlDef) -> bool {
        match c.kind.as_str() {
            "toggle" | "slider" | "segmented" | "choice" | "speakers" => c.bind.is_none() || self.usable(&[&c.bind]),
            "effect" => self.usable(&[&c.toggle, &c.level]),
            "eq" => c.bands.iter().any(|b| self.hub.has(b)),
            _ => true,
        }
    }

    fn picture(&mut self, ui: &Ui, rel: &str) -> Option<TextureHandle> {
        let path = self.profile?.resolve(rel)?;
        self.images.get(ui.ctx(), &path)
    }

    /// What a block shows now, in the user's order and with the user's names.
    fn list(&self, id: &str) -> Vec<ControlDef> {
        let Some(b) = self.catalog.blocks.get(id) else { return vec![] };
        self.layout.view(&format!("block/{id}"), &b.own).iter().filter_map(|c| self.catalog.controls.get(c)).filter(|c| self.fits(&c.when) && self.visible(&c.def))
            .map(|c| ControlDef { label: self.layout.name(&c.def.home).map(String::from).or(c.def.label.clone()), ..c.def.clone() }).collect()
    }
    /// Whether a block has something to show. One that the user emptied still counts while editing, so it can be filled again.
    pub fn shows(&self, id: &str) -> bool {
        let Some((b, s)) = self.catalog.section(self.panels, id) else { return false };
        self.fits(&s.when) && (s.controls.is_empty() || !self.list(id).is_empty() || main_switch(s).is_some() || (self.edit && self.layout.view(&format!("block/{id}"), &b.own).is_empty()))
    }
    pub fn block(&mut self, ui: &mut Ui, id: &str) {
        let Some((_, s)) = self.catalog.section(self.panels, id) else { return };
        let (p, list) = (self.p, self.list(id));
        if s.style == "hero" { if !self.edit { ui.add_space(20.0); } w::hero(ui, p, |ui| self.hero(ui, s, &list, self.layout.name(id))); return; }
        // the bar above the block has the title while editing
        if !self.edit && self.titled { if let Some(d) = &s.description { w::caption(ui, p, d); ui.add_space(6.0); } }
        else if !self.edit { w::section(ui, p, self.layout.name(id).or(s.title.as_deref()).unwrap_or(""), s.description.as_deref()); }
        if list.is_empty() && !s.controls.is_empty() { w::card(ui, p, |ui| w::caption(ui, p, "Nothing here yet. Add something below, or drag it here.")); return; }
        self.parts(ui, &list, s.style == "card");
    }
    /// Controls the user put into one of AudioDeck's own blocks.
    pub fn guests(&mut self, ui: &mut Ui, id: &str) {
        let list = self.list(id);
        if !list.is_empty() { ui.add_space(10.0); self.parts(ui, &list, true); }
    }
    fn parts(&mut self, ui: &mut Ui, list: &[ControlDef], card: bool) {
        let p = self.p;
        let refs: Vec<_> = list.iter().collect();
        let (levels, rest) = self.sort(&refs);
        if !levels.is_empty() { w::card(ui, p, |ui| self.levels(ui, &levels, &rest)); return; }
        let body = |ui: &mut Ui, me: &mut Self| for (i, c) in list.iter().enumerate() {
            if i > 0 { if card { w::separator(ui, p) } else { ui.add_space(12.0) } }
            ui.push_id(&c.home, |ui| me.control(ui, c));
        };
        if card { w::card(ui, p, |ui| body(ui, self)) } else { body(ui, self) }
    }

    /// Levels, each with what belongs to it, and everything else.
    fn sort(&self, list: &[&ControlDef]) -> (Vec<Vec<ControlDef>>, Vec<ControlDef>) {
        let (mut levels, mut rest) = (vec![], vec![]);
        for c in list {
            if !c.is_level() { rest.push((*c).clone()); continue; }
            let mut unit = vec![(*c).clone()];
            for x in c.items.iter().filter(|x| self.visible(x)) {
                let x = ControlDef { icon: x.icon.clone().or(c.icon.clone()), parent: c.home.clone(), home: String::new(), ..x.clone() };
                // a level gets its place in the frame, a short choice goes under its level; anything bigger is named after it and follows
                if x.is_level() || x.kind == "segmented" { unit.push(x) } else { rest.push(ControlDef { label: Some([c.label.as_deref(), x.label.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ")), ..x }) }
            }
            levels.push(unit);
        }
        (levels, rest)
    }
    fn levels(&mut self, ui: &mut Ui, levels: &[Vec<ControlDef>], rest: &[ControlDef]) {
        let p = self.p;
        let each: Vec<(Palette, usize)> = levels.iter().map(|u| (self.drawn_as(&u[0]), u.iter().filter(|c| c.is_level()).count())).collect();
        // the Mixer's own strips: the first ones before the device's, the rest after
        let pre: Vec<usize> = (0..self.extra.len()).filter(|&i| self.extra[i].first).collect();
        let post: Vec<usize> = (0..self.extra.len()).filter(|&i| !self.extra[i].first).collect();
        let (np, nl) = (pre.len(), levels.len());
        let mut all: Vec<(Palette, usize)> = pre.iter().map(|_| (p.clone(), 1)).collect();
        all.extend(each);
        all.extend(post.iter().map(|_| (p.clone(), 1)));
        let each = all;
        self.extra_drawn = !self.extra.is_empty();
        self.extra_out = vec![w::ExtraHit::default(); self.extra.len()];
        let one = |me: &mut Self, ui: &mut Ui, i: usize| {
            let k = if i < np { pre[i] } else if i < np + nl { return me.unit(ui, &levels[i - np]) } else { post[i - np - nl] };
            let r = ui.scope(|ui| me.extra_out[k] = w::extra(ui, p, &me.extra[k])).response.rect;
            // in Edit: moved and taken off like any control
            if me.edit { me.spots.push((me.extra[k].id.clone(), r)); }
        };
        // in the Mixer: a heading over the device's inputs and one over the apps
        let tags: Vec<&str> = if self.extra.is_empty() { vec![] } else {
            pre.iter().map(|&k| self.extra[k].group).chain((0..nl).map(|_| super::pages::HARDWARE)).chain(post.iter().map(|&k| self.extra[k].group)).collect()
        };
        if rest.is_empty() { w::mixed_tagged(ui, p, &each, &tags, |ui, i| one(self, ui, i)); return; }
        w::mixed_and_tagged(ui, p, &each, &tags, |ui, i| match i {
            Some(i) => one(self, ui, i),
            None => for (i, c) in rest.iter().enumerate() { if i > 0 { w::separator(ui, p); } ui.push_id(("rest", i), |ui| self.control(ui, c)); },
        });
    }
    /// A level and what belongs to it. They are one thing: moved, sized and removed together.
    fn unit(&mut self, ui: &mut Ui, unit: &[ControlDef]) {
        let p = self.drawn_as(&unit[0]);
        let levels: Vec<_> = unit.iter().filter(|c| c.is_level()).collect();
        let r = ui.scope(|ui| if levels.len() > 1 { w::unit(ui, &p, levels.len(), |ui, i| { ui.vertical(|ui| { self.strip(ui, levels[i]); if i == 0 { self.short_choices(ui, &p, unit); } }); }); } else { ui.vertical(|ui| { self.strip(ui, levels[0]); self.short_choices(ui, &p, unit); }); }).response.rect;
        if self.edit && !unit[0].home.is_empty() { self.spots.push((unit[0].home.clone(), r)); }
    }
    fn short_choices(&mut self, ui: &mut Ui, p: &Palette, unit: &[ControlDef]) {
        for c in unit.iter().filter(|c| c.kind == "segmented") {
            let Some(k) = c.bind.clone() else { continue };
            let now = self.hub.get(&k).cloned();
            let names: Vec<_> = c.options.iter().map(|o| (o.label.clone(), true)).collect();
            let cur = c.options.iter().find(|o| now.as_ref().is_some_and(|v| v.same(&o.val()))).map_or("Choose…".into(), |o| o.label.clone());
            let name = c.label.clone().unwrap_or_else(|| "Type".into());
            let hit = if p.look == super::theme::Look::Slider { ui.horizontal(|ui| { ui.add_space(24.0); ui.vertical(|ui| w::row(ui, p, None, &name, None, 170.0, |ui| w::dropdown(ui, &k, 170.0, &cur, &names))).inner }).inner } else {
                ui.add_space(4.0);
                let inset = (w::strip_width(p).unwrap_or(94.0) - 94.0).max(0.0) / 2.0;
                ui.horizontal(|ui| { ui.add_space(inset); w::dropdown(ui, &k, 94.0, &cur, &names) }).inner
            };
            if let Some(i) = hit { let v = c.options[i].val(); self.hub.write(&k, v); }
        }
    }

    fn hero(&mut self, ui: &mut Ui, s: &SectionDef, list: &[ControlDef], name: Option<&str>) {
        let p = self.p;
        let main = main_switch(s);
        let width = ui.available_width();
        let tw = width - 82.0 - if main.is_some() { 76.0 } else { 0.0 };
        let start = ui.cursor().min;
        let img = s.image.as_deref().and_then(|i| self.picture(ui, i));
        let block = ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(start + vec2(82.0, 0.0), vec2(tw, 2000.0))).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if let Some(o) = &s.overline { w::overline(ui, p, o); }
            if let Some(t) = name.or(s.title.as_deref()) { w::label(ui, t, semi(20.0), p.text); }
            if let Some(d) = &s.description { w::label(ui, d, body(13.0), p.text2); }
        }).response.rect;
        let h = block.height().max(60.0);
        let icon = Rect::from_center_size(pos2(start.x + 30.0, start.y + h / 2.0), Vec2::splat(60.0));
        if let Some(t) = img { egui::Image::new(&t).fit_to_exact_size(icon.size()).paint_at(ui, icon); } else {
            w::gradient(ui.painter(), icon, p.radius, p.a, p.b, w::DIAG);
            w::icon_at(ui.painter(), icon.center(), s.icon.as_deref().unwrap_or("Tune"), 30.0, p.on_accent);
        }
        if let Some(c) = main {
            let r = Rect::from_center_size(pos2(start.x + width - 26.0, start.y + h / 2.0), vec2(48.0, 30.0));
            ui.scope_builder(UiBuilder::new().max_rect(r), |ui| self.toggle(ui, &c.bind, &c.confirm, s.title.as_deref().unwrap_or("")));
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(start, vec2(width, h)));
        for c in list { ui.add_space(10.0); ui.push_id(&c.home, |ui| self.control(ui, c)); }
    }

    fn toggle(&mut self, ui: &mut Ui, key: &Option<String>, confirm: &Option<String>, name: &str) { let p = self.p.clone(); self.toggle_as(ui, &p, key, confirm, name) }
    /// On or off, in the look this item has.
    fn toggle_as(&mut self, ui: &mut Ui, p: &Palette, key: &Option<String>, confirm: &Option<String>, name: &str) {
        let Some(k) = key else { return };
        let mut on = self.hub.get(k).is_some_and(Val::on);
        let ok = self.hub.has(k);
        ui.add_enabled_ui(ok, |ui| if w::switch(ui, p, &mut on, name).changed() {
            match confirm { Some(m) if on => self.go.push(Go::Confirm { message: m.clone(), key: k.clone() }), _ => self.hub.write(k, Val::Bool(on)) }
        });
    }

    /// The palette for one control: its own look and size, else those around it.
    fn drawn_as(&self, c: &ControlDef) -> Palette { self.p.styled(&self.layout.style(c.style_id())) }

    pub fn control(&mut self, ui: &mut Ui, c: &ControlDef) {
        if !self.edit || c.home.is_empty() { self.draw(ui, c); return; }
        let r = ui.scope(|ui| self.draw(ui, c)).response.rect;
        // levels say themselves where they are
        if !c.is_level() { self.spots.push((c.home.clone(), r)); }
    }
    fn draw(&mut self, ui: &mut Ui, c: &ControlDef) {
        let p = self.p;
        let label = c.label.clone().unwrap_or_default();
        let (icon, desc) = (c.icon.as_deref(), c.description.as_deref());
        match c.kind.as_str() {
            "toggle" => w::row(ui, p, icon, &label, desc, 50.0, |ui| { let mine = self.drawn_as(c); self.toggle_as(ui, &mine, &c.bind, &c.confirm, &label) }),
            "effect" | "slider" => { let (levels, rest) = self.sort(&[c]); self.levels(ui, &levels, &rest); }
            "segmented" => self.segmented(ui, c),
            "choice" => self.choice(ui, c),
            "tiles" => self.tiles(ui, c),
            "eq" => self.eq(ui, c),
            "speakers" => self.speakers(ui, c),
            "device" => self.device(ui, c),
            "text" => if c.label.is_none() && icon.is_none() { w::caption(ui, p, c.text.as_deref().unwrap_or("")) } else { w::row(ui, p, icon, &label, c.text.as_deref().or(desc), 0.0, |_| {}) },
            "image" => if let Some(t) = c.image.as_deref().and_then(|i| self.picture(ui, i)) { cover(ui, &t, c.height.unwrap_or(200.0) * self.drawn_as(c).scale, p.radius) },
            "button" => {
                let text = c.text.clone().unwrap_or_else(|| label.clone());
                let mut hit = false;
                if desc.is_some() { w::row(ui, p, None, &label, desc, 170.0, |ui| hit = w::button(ui, p, &text, icon, false).clicked()) } else { hit = w::button(ui, p, &text, icon, false).clicked() }
                if hit { self.follow(c); }
            }
            x => { w::label(ui, &format!("Unknown control type \"{x}\""), body(13.0), p.bad); }
        }
    }

    fn follow(&mut self, c: &ControlDef) {
        if let Some(x) = &c.panel { self.go.push(Go::Page(x.clone())) } else if let Some(a) = &c.action { self.go.push(Go::Action(a.clone())) }
    }

    fn strip(&mut self, ui: &mut Ui, c: &ControlDef) {
        let effect = c.kind == "effect";
        let (switch, level) = if effect { (&c.toggle, &c.level) } else { (&None, &c.bind) };
        let on = self.hub.on(switch).unwrap_or(true);
        let range = if effect { w::PERCENT } else { Range { min: c.min, max: c.max, step: c.step } };
        let scale = c.scale.unwrap_or(if effect { 0.01 } else { 1.0 });
        let mut v = level.as_ref().and_then(|k| self.hub.get(k)).map_or(range.min, |v| v.num() / scale);
        let note = level.as_ref().and_then(|k| self.hub.db.get(k)).map_or(String::new(), |db| if *db < -90.0 { "off".into() } else { format!("{db:.0} dB") });
        let s = w::Strip { icon: c.icon.as_deref().unwrap_or("Tune"), label: c.label.as_deref().unwrap_or(""), hint: c.description.as_deref(), on, enabled: level.as_ref().is_some_and(|k| self.hub.has(k)),
            unit: c.unit.as_deref().unwrap_or(if effect || range.max == 100.0 { "%" } else { "" }), range, note: (!note.is_empty()).then_some(note.as_str()), level: None, decibels: false, shine: false, button: switch.as_ref().map(|_| (if on { "On" } else if note.is_empty() { "Off" } else { "Muted" }, on, true)) };
        let p = self.drawn_as(c);
        let (changed, clicked) = w::strip(ui, &p, &s, &mut v);
        if changed && let Some(k) = level { self.hub.write(k, Val::Num(v * scale)); }
        if clicked && let Some(k) = switch { match &c.confirm { Some(m) if !on => self.go.push(Go::Confirm { message: m.clone(), key: k.clone() }), _ => self.hub.write(k, Val::Bool(!on)) } }
    }

    fn segmented(&mut self, ui: &mut Ui, c: &ControlDef) {
        let p = self.p;
        let Some(k) = c.bind.clone() else { return };
        let now = self.hub.get(&k).cloned();
        let items: Vec<Seg> = c.options.iter().map(|o| Seg { label: &o.label, icon: o.icon.as_deref(), on: now.as_ref().is_some_and(|v| v.same(&o.val())) }).collect();
        let width = w::segmented_width(ui, &items);
        // long lists become a drop-down
        let list = items.len() > 4 || width > ui.available_width() * 0.62;
        let mut hit = None;
        let mut draw = |ui: &mut Ui| {
            hit = if list {
                let names: Vec<_> = c.options.iter().map(|o| (o.label.clone(), true)).collect();
                let cur = c.options.iter().zip(&items).find(|x| x.1.on).map(|x| x.0.label.clone()).or(now.as_ref().map(Val::text)).unwrap_or_else(|| "Choose…".into());
                w::dropdown(ui, &k, 230.0, &cur, &names)
            } else { w::segmented(ui, p, width, &items) };
        };
        if c.label.is_none() && c.icon.is_none() { draw(ui) } else { w::row(ui, p, c.icon.as_deref(), c.label.as_deref().unwrap_or(""), c.description.as_deref(), if list { 230.0 } else { width }, draw) }
        if let Some(i) = hit { let v = c.options[i].val(); self.hub.write(&k, v); }
    }

    fn choice(&mut self, ui: &mut Ui, c: &ControlDef) {
        let p = self.p;
        let Some(k) = c.bind.clone() else { return };
        let now = self.hub.get(&k).cloned();
        let n = c.options.len().max(1);
        let per = (((ui.available_width() + 14.0) / 184.0) as usize).clamp(1, n);
        let width = (ui.available_width() - 14.0 * (per - 1) as f32) / per as f32;
        let texts: Vec<_> = c.options.iter().map(|o| (ui.painter().layout(o.label.clone(), semi(16.0), p.text, width - 48.0), o.description.as_ref().map(|d| ui.painter().layout(d.clone(), body(12.5), p.text2, width - 48.0)))).collect();
        let h = texts.iter().map(|t| t.0.size().y + t.1.as_ref().map_or(0.0, |d| d.size().y + 6.0)).fold(0.0, f32::max) + 108.0;
        let mut hit = None;
        let mut cards = c.options.iter().zip(texts).enumerate();
        for _ in 0..n.div_ceil(per) { ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for (i, (o, (t, d))) in cards.by_ref().take(per) {
                let on = now.as_ref().is_some_and(|v| v.same(&o.val()));
                let (r, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &o.label));
                let q = ui.painter();
                if on { w::gradient(q, r, p.radius, p.hero, p.hero_end, vec2(1.0, 0.0)); } else { q.rect_filled(r, p.radius, if resp.hovered() { p.card_hover } else { p.card }); }
                q.rect_stroke(r, p.radius, Stroke::new(if on || resp.has_focus() { 2.0 } else { 1.0 }, if on || resp.has_focus() { p.a } else { p.stroke }), StrokeKind::Inside);
                if on { q.circle_filled(r.right_top() + vec2(-28.0, 28.0), 12.0, p.a); w::icon_at(q, r.right_top() + vec2(-28.0, 28.0), "Check", 15.0, p.on_accent); }
                w::icon_at(q, r.min + vec2(46.0, 46.0), o.icon.as_deref().unwrap_or("Tune"), 44.0, p.a);
                let y = r.top() + 82.0;
                let th = t.size().y;
                q.galley(pos2(r.left() + 24.0, y), t, p.text);
                if let Some(d) = d { q.galley(pos2(r.left() + 24.0, y + th + 6.0), d, p.text2); }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { hit = Some(i); }
            }
        }); }
        if let Some(i) = hit { let v = c.options[i].val(); self.hub.write(&k, v); }
    }

    fn tiles(&mut self, ui: &mut Ui, c: &ControlDef) {
        let p = self.p;
        let n = ((ui.available_width() + 14.0) / 246.0).floor().max(1.0) as usize;
        let width = (ui.available_width() - 14.0 * (n - 1) as f32) / n as f32;
        for chunk in c.items.chunks(n) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for item in chunk {
                    let panel = item.panel.as_ref().and_then(|x| self.panels.get(x));
                    let title = item.label.clone().or(item.panel.as_ref().and_then(|x| self.layout.name(x)).map(String::from)).or(panel.map(|x| x.title.clone())).unwrap_or_default();
                    let desc = item.description.clone().or(panel.and_then(|x| x.subtitle.clone())).unwrap_or_default();
                    let icon = item.icon.clone().or(panel.and_then(|x| x.icon.clone())).unwrap_or_else(|| "Tune".into());
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 148.0), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
                    let q = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                    q.rect(r, p.radius, if resp.hovered() { p.card_hover } else { p.card }, Stroke::new(if resp.has_focus() { 2.0 } else { 1.0 }, if resp.hovered() || resp.has_focus() { p.a } else { p.stroke }), StrokeKind::Inside);
                    let b = Rect::from_min_size(r.min + vec2(18.0, 18.0), Vec2::splat(40.0));
                    q.rect_filled(b, p.radius * 0.66, p.control);
                    w::icon_at(&q, b.center(), &icon, 21.0, p.a);
                    q.text(r.min + vec2(18.0, 72.0), Align2::LEFT_TOP, &title, semi(15.0), p.text);
                    let g = q.layout(desc, body(12.5), p.text2, width - 36.0);
                    q.galley(r.min + vec2(18.0, 94.0), g, p.text2);
                    if let Some(t) = item.toggle.as_ref().or(item.bind.as_ref()) {
                        let sr = Rect::from_min_size(pos2(r.right() - 64.0, r.top() + 26.0), vec2(48.0, 26.0));
                        let mut over = ui.new_child(UiBuilder::new().max_rect(sr).id_salt(t)); // on top of the tile, without moving the next one
                        self.toggle(&mut over, &Some(t.clone()), &item.confirm, &title);
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { self.follow(item); }
                }
            });
            ui.add_space(6.0);
        }
    }

    fn eq(&mut self, ui: &mut Ui, c: &ControlDef) {
        let p = self.p;
        if c.bands.len() < 2 { w::label(ui, "eq: \"bands\" needs at least two values", body(13.0), p.bad); return; }
        let mut gains: Vec<f64> = c.bands.iter().map(|b| self.hub.get(b).map_or(0.0, Val::num)).collect();
        let cur = self.presets.iter().find(|x| x.gains.len() >= gains.len() && gains.iter().zip(&x.gains).all(|(a, b)| (a - b).abs() < 0.01)).map_or("Custom", |x| &x.name).to_string();
        let mut apply: Option<Vec<f64>> = None;
        ui.horizontal(|ui| {
            w::label(ui, "Preset", body(13.0), p.text2);
            let names: Vec<_> = self.presets.iter().map(|x| (x.name.clone(), true)).collect();
            if let Some(i) = w::dropdown(ui, "preset", if ui.available_width() < 520.0 { 120.0 } else { 200.0 }, &cur, &names) { apply = Some(self.presets[i].gains.clone()); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::button(ui, p, "Reset", Some("Restore"), false).clicked() { apply = Some(vec![0.0; c.bands.len()]); if let Some(k) = &c.preamp { self.hub.write(k, Val::Num(0.0)); } }
                if c.enable.is_some() { self.toggle(ui, &c.enable, &None, "Equalizer"); ui.label(RichText::new(c.label.as_deref().unwrap_or("Equalizer")).font(semi(13.5))); }
            });
        });
        if let Some(g) = apply { for (b, v) in c.bands.iter().zip(g) { self.hub.write(b, Val::Num(v)); } }
        let active = self.hub.on(&c.enable).unwrap_or(true);
        if let Some(i) = crate::components::equalizer::graph::basic(ui, p, c.height.unwrap_or(300.0) * self.drawn_as(c).scale, &mut gains, &c.band_labels, c.range, active, &self.live) { self.hub.write(&c.bands[i], Val::Num(gains[i])); }
        if c.preamp.is_some() {
            w::separator(ui, p);
            self.control(ui, &ControlDef { kind: "slider".into(), bind: c.preamp.clone(), label: Some("Level".into()), icon: Some("VolumeHigh".into()), description: Some("Raises or lowers the signal before the equalizer".into()), unit: Some("dB".into()), min: -c.preamp_range, max: c.preamp_range, step: 0.5, ..Default::default() });
        }
    }

    pub fn banner(&mut self, ui: &mut Ui, image: &str) { if let Some(t) = self.picture(ui, image) { cover(ui, &t, 170.0, self.p.radius); ui.add_space(18.0); } }
    pub fn device_art(&mut self, ui: &mut Ui, r: Rect) {
        let img = self.variant.and_then(|v| v.image.clone()).or_else(|| self.profile.and_then(|x| x.image.clone()));
        let mine = self.device_picture.as_ref().and_then(|f| self.images.get(ui.ctx(), f));
        if let Some(t) = mine.or_else(|| img.and_then(|i| self.picture(ui, &i))) {
            let s = t.resolution_vec2();
            let k = (r.width() / s.x).min(r.height() / s.y);
            ui.painter().image(t.id(), Rect::from_center_size(r.center(), s * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            return;
        }
        if self.worn { super::phones::thumbnail(ui, self.p, self.images, r, self.phones); return; }
        let b = Rect::from_center_size(r.center(), vec2((r.height() * 1.7).min(r.width()), r.height() * 0.92));
        w::gradient(ui.painter(), b, self.p.radius, Color32::from_rgb(0x30, 0x33, 0x3C), Color32::from_rgb(0x14, 0x15, 0x19), vec2(0.0, 1.0));
        w::icon_at(ui.painter(), b.center(), self.device_icon, r.height() * 0.45, self.p.a);
    }

    fn device(&mut self, ui: &mut Ui, c: &ControlDef) {
        let p = self.p;
        let h = c.height.unwrap_or(120.0) * self.drawn_as(c).scale;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2((h * 1.15).min(ui.available_width() * 0.4), h), Sense::hover());
            self.device_art(ui, r);
            ui.add_space(20.0);
            ui.vertical(|ui| {
                w::overline(ui, p, c.text.as_deref().unwrap_or("Your device"));
                w::label(ui, c.label.as_deref().unwrap_or(self.device_title), semi(21.0), p.text);
                status_line(ui, p, self.status);
                ui.add_space(4.0);
                self.variants(ui, true);
                if let Some(d) = &c.description { w::caption(ui, p, d); }
                for (i, s) in c.items.iter().enumerate() { if self.visible(s) { ui.add_space(6.0); ui.push_id(i, |ui| self.control(ui, s)); } }
            });
        });
    }

    /// Two-colour swatches for the colour editions of a device.
    pub fn variants(&mut self, ui: &mut Ui, with_label: bool) {
        let Some(list) = self.profile.map(|x| &x.variants).filter(|v| v.len() > 1) else { return };
        ui.horizontal_wrapped(|ui| {
            for v in list {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::RadioButton, true, &v.label));
                let col = |i: usize| v.colors.get(i).and_then(|c| super::theme::parse_color(c)).unwrap_or(Color32::GRAY);
                let (c, q) = (r.center(), ui.painter());
                q.circle_filled(c, 13.0, col(0));
                let half: Vec<_> = (0..=24).map(|i| c + Vec2::angled((-45.0 + i as f32 * 7.5_f32).to_radians()) * 13.0).collect();
                q.add(Shape::convex_polygon(half, col(1), Stroke::NONE));
                q.circle_stroke(c, 13.0, Stroke::new(1.0, p_gray()));
                if self.variant.is_some_and(|x| x.id == v.id) { q.circle_stroke(c, 16.0, Stroke::new(2.0, self.p.a)); }
                let tip = v.note.as_ref().map_or(v.label.clone(), |n| format!("{} — {n}", v.label));
                if resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked() { self.go.push(Go::Variant(v.id.clone())); }
            }
            if with_label && let Some(v) = self.variant { ui.label(RichText::new(&v.label).font(body(12.5)).color(self.p.text2)); }
        });
    }

    fn speakers(&mut self, ui: &mut Ui, c: &ControlDef) {
        let styled = self.drawn_as(c);
        let p = &styled;
        let Some(key) = c.bind.clone() else { return };
        let on_phones = c.output.as_ref().and_then(|k| self.hub.get(k)).is_some_and(|v| v.text().eq_ignore_ascii_case("headphones"));
        let total = ui.available_width();
        let side = 250.0;
        let narrow = total < side + 324.0;
        let map_w = if narrow { total } else { total - side - 24.0 };
        if on_phones {
            let vs = self.hub.on(&c.surround).unwrap_or(false);
            w::beside(ui, narrow, |ui| {
                if let Some(side) = phones::show(ui, p, self.images, map_w, self.phones, self.testing) { self.go.push(Go::TestSide(side)); }
                ui.vertical(|ui| {
                    w::overline(ui, p, "Headphones");
                    w::label(ui, self.phones.name(), bold(34.0), p.a);
                    w::label(ui, if vs { "Stereo · virtual surround on" } else { "Stereo" }, semi(15.0), p.text);
                    if let Some(k) = phone_kinds(ui, p, 240.0, self.wear, self.phones) { self.go.push(Go::Pref("headphoneType".into(), k.id().into())); }
                    w::caption(ui, p, if self.phones == Phones::InEar { "Earphones are very sensitive. Keep High gain off to avoid hiss and sudden loud sound." } else { "Studio headphones of 150–600 Ω may need High gain." });
                    w::caption(ui, p, "Click a side to test it. Your speaker layout is kept for when you switch back to speakers.");
                });
            });
            return;
        }
        let layout = self.hub.get(&key).map_or(1, |v| v.num().round().clamp(1.0, 8.0) as u32);
        let mut new = None;
        w::beside(ui, narrow, |ui| {
            if let (Some(s), _) = w::speaker_map(ui, p, map_w, layout, 7, self.speaker, None) { new = Some(((layout - 1) ^ s.bit()) + 1); }
            ui.vertical(|ui| {
                w::overline(ui, p, "Speaker layout");
                w::label(ui, &w::layout_name(layout), bold(40.0), p.a);
                w::label(ui, w::layout_text(layout), semi(15.0), p.text);
                let names: Vec<_> = (1..=8).map(|l| (format!("{}  ·  {}", w::layout_name(l), w::layout_text(l)), true)).collect();
                if let Some(i) = w::dropdown(ui, "layout", side - 10.0, &names[layout as usize - 1].0, &names) { new = Some(i as u32 + 1); }
                w::caption(ui, p, "Click a speaker to add or remove it. Click a front speaker, or right-click any speaker, to calibrate it.");
                if let Some(s) = self.speaker.filter(|s| w::present(layout, *s)) {
                    let spot = w::SPOTS.iter().find(|x| x.0 == s).unwrap();
                    ui.add_space(6.0);
                    w::label(ui, spot.4, semi(14.5), p.text);
                    if let Some(k) = c.levels.get(spot.5) {
                        let mut v = self.hub.get(k).map_or(0.0, Val::num);
                        let s = w::Strip { icon: "Speaker", label: "Level", hint: None, on: true, enabled: self.hub.has(k), range: Range { min: -20.0, max: 20.0, step: 1.0 }, unit: "dB", note: None, level: None, decibels: false, shine: false, button: None };
                        if w::strip(ui, p, &s, &mut v).0 { self.hub.write(k, Val::Num(v)); }
                    }
                    if let Some(k) = c.polarity.get(spot.5) { ui.horizontal(|ui| { self.toggle(ui, &Some(k.clone()), &None, "Invert polarity"); w::caption(ui, p, "Invert polarity"); }); }
                }
            });
        });
        if let Some(n) = new {
            // the computer sends sound for the same speakers
            if c.mode.is_some() { self.go.push(Go::Speakers(n - 1)); } else { self.hub.write(&key, Val::Num(n as f64)); }
        }
    }
}

fn p_gray() -> Color32 { Color32::from_rgba_unmultiplied(128, 128, 128, 90) }

pub fn value_text(ui: &mut Ui, p: &Palette, t: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().max(40.0), 24.0), Sense::hover());
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, t, body(12.5), p.text2);
}

pub fn status_line(ui: &mut Ui, p: &Palette, s: (&str, Color32)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, s.1);
        w::caption(ui, p, s.0);
    });
}

fn cover(ui: &mut Ui, t: &TextureHandle, height: f32, radius: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let (s, k) = (t.resolution_vec2(), r.size());
    let f = (k.x / s.x).max(k.y / s.y);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(k.x / f / s.x, k.y / f / s.y));
    egui::Image::new(t).uv(uv).corner_radius(radius).paint_at(ui, r);
}
