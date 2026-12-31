//! Edit mode: the side panel and the pages of a device, arranged by the user. Drag to move, pencil to rename, cross to remove, "Add" to bring back.

use super::panels::{ControlDef, PanelDef, SectionDef, When};
use super::theme::{Palette, body, semi};
use super::widgets::{self as w, Seg};
use crate::app::App;
use crate::detect::Kind;
use crate::effects::Support;
use super::theme::{self, Look};
use crate::layout::{self, At, Layout, LayoutFile, Style};
use crate::system::Dir;
use eframe::egui::{Layout as Layout_, *};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

/// The switch in the corner of a highlighted block. It belongs to the block and can't be moved.
pub fn main_switch(s: &SectionDef) -> Option<&ControlDef> { (s.style == "hero").then(|| s.controls.iter().find(|c| c.kind == "toggle" && c.label.is_none())).flatten() }

pub struct Block { pub page: String, index: Option<usize>, pub name: String, pub own: Vec<String> }
pub struct Item { pub def: ControlDef, pub when: Option<When>, pub name: String, page: String }
/// Everything on a device's pages that can be arranged. Blocks and controls are named "<page>/<block>/<control>".
#[derive(Default)]
pub struct Catalog {
    pub blocks: IndexMap<String, Block>,
    pub controls: IndexMap<String, Item>,
    /// The device's own pages for its speakers and its equalizer. They replace AudioDeck's, so nothing is there twice.
    pub speakers: Option<String>,
    pub equalizer: Option<String>,
    /// The Output and Input blocks cover the card's whole profile, so its long list is only there for those who add it.
    pub plain: bool,
    /// The device's own speaker blocks, which the universal speaker setup stands in for.
    pub replaced: Vec<String>,
}

/// AudioDeck's own blocks: their id, the page they are on, their name. Each page is about one direction: what comes out
/// (Speakers, or the device's own speaker page), what goes in (Recording), and how it sounds (Equalizer & effects).
const BUILT_IN: [(&str, &str, &str); 17] = [
    ("@sound/default", "@speakers", "Listen on"), ("@sound/out", "@speakers", "Output"), ("@speakers/setup", "@speakers", "Speaker setup"), ("@speakers/surround", "@speakers", "Virtual 7.1"), ("@speakers/sockets", "@speakers", "Sockets"), ("@sound/mode", "@speakers", "Linux profile"), ("@sound/windows", "@speakers", "Windows"),
    ("@record/talk", "@mixer", "Talk into"), ("@sound/in", "@mixer", "Input"), ("@record/sockets", "@mixer", "Sockets"), ("@speakers/hear", "@mixer", "Hear yourself"),
    ("@effects/switch", "@effects", "Effects on or off"), ("@effects/mic", "@effects", "Noise"), ("@effects/eq", "@effects", "Equalizer"), ("@effects/tone", "@effects", "Tone and level"),
    ("@mixer/heard", "@mixer", "Playback"), ("@mixer/recorded", "@mixer", "Recording"),
];
/// The lists that hold the order of the output and of the input sockets.
pub fn is_sockets(list: &str) -> bool { list == SOCKETS || list == SOCKETS_IN }
pub const SOCKETS_IN: &str = "sockets-in";

impl Catalog {
    pub fn build(panels: &IndexMap<String, PanelDef>) -> Catalog {
        let mut c = Catalog::default();
        for (page, d) in panels {
            for (i, s) in d.sections.iter().enumerate() {
                let main = main_switch(s).map(|m| m as *const ControlDef);
                let id = free(&c.blocks, format!("{page}/{}", s.title.clone().unwrap_or_else(|| format!("#{i}"))));
                let first = s.controls.iter().find_map(|x| x.label.clone());
                let mut own = vec![];
                for (n, x) in s.controls.iter().enumerate().filter(|(_, x)| main != Some(*x as *const _)) {
                    let key = free(&c.controls, format!("{id}/{}", x.key().cloned().unwrap_or_else(|| format!("#{n}"))));
                    let name = x.label.clone().or_else(|| s.title.clone()).unwrap_or_else(|| match x.kind.as_str() { "device" => "Your device", "tiles" => "Shortcuts", "choice" | "segmented" => "Choice", "image" => "Picture", _ => &d.title }.into());
                    c.controls.insert(key.clone(), Item { def: ControlDef { home: key.clone(), ..x.clone() }, when: s.when.clone(), name, page: d.title.clone() });
                    own.push(key);
                }
                c.blocks.insert(id, Block { page: page.clone(), index: Some(i), name: s.title.clone().or(first).unwrap_or_else(|| d.title.clone()), own });
            }
        }
        let with = |kind: &str| panels.iter().find(|p| p.1.sections.iter().flat_map(|s| &s.controls).any(|c| c.kind == kind)).map(|p| p.0.clone());
        // a device's own speaker picture and its speakers-or-headphones choice give way to the one every device has
        let outs: Vec<String> = panels.values().flat_map(|p| &p.sections).flat_map(|s| &s.controls).filter(|c| c.kind == "speakers").filter_map(|c| c.output.clone()).collect();
        let speakerish = |s: &SectionDef| s.controls.iter().all(|c| c.kind == "speakers" || (c.kind == "choice" && c.bind.as_ref().is_some_and(|b| outs.contains(b))));
        c.replaced = c.blocks.iter().filter(|(_, b)| b.index.is_some_and(|i| panels.get(&b.page).and_then(|p| p.sections.get(i)).is_some_and(|s| !s.controls.is_empty() && speakerish(s)))).map(|x| x.0.clone()).collect();
        (c.speakers, c.equalizer) = (with("speakers"), with("eq"));
        let speakers = c.speakers.clone().unwrap_or_else(|| "@speakers".into());
        for (id, page, name) in BUILT_IN { c.blocks.insert(id.into(), Block { page: if page == "@speakers" { speakers.clone() } else { page.into() }, index: None, name: name.into(), own: vec![] }); }
        // the mixer page holds the inputs, heard and recorded; the chip's other switches are about the outputs, so they go with the speakers
        for b in c.blocks.values_mut().filter(|b| b.page == crate::mixer::PAGE) {
            let title = panels.get(crate::mixer::PAGE).and_then(|p| p.sections.get(b.index?)).and_then(|s| s.title.clone());
            if title.as_deref() == Some("Options") { (b.page, b.name) = (speakers.clone(), "Hardware options".into()); }
        }
        // the microphone heard through the outputs stays with the other inputs under Playback: that is hearing yourself
        c
    }
    pub fn section<'a>(&'a self, panels: &'a IndexMap<String, PanelDef>, id: &str) -> Option<(&'a Block, &'a SectionDef)> {
        let b = self.blocks.get(id)?;
        // the mixer's options sit on Speakers, but their controls are still on the mixer page
        let from = if id.starts_with("@mixer/") { crate::mixer::PAGE } else { b.page.as_str() };
        Some((b, panels.get(from)?.sections.get(b.index?)?))
    }
    fn of_page(&self, page: &str) -> Vec<String> {
        let speakers = self.speakers.clone().unwrap_or_else(|| "@speakers".into());
        let ours = |p: &str| BUILT_IN.iter().filter(|x| x.1 == p).map(|x| x.0.to_string()).collect::<Vec<_>>();
        let theirs = |mixer: bool| self.blocks.iter().filter(|b| b.1.page == page && b.1.index.is_some() && b.0.starts_with("@mixer/") == mixer && !self.replaced.contains(b.0)).map(|b| b.0.clone()).collect::<Vec<_>>();
        let v = if page == speakers {
            // the setup first, the device's own blocks, then sockets, the chip's controls and the long profile list
            let o = ours("@speakers");
            [o[..3].to_vec(), theirs(false), o[3..4].to_vec(), theirs(true), o[4..].to_vec()].concat()
        } else if page == crate::mixer::PAGE {
            // what you hear, then what you record (the input, the card's sources, the sockets), the device's own, then the apps
            let chip = theirs(true);
            let named = |n: &str| chip.iter().filter(|x| self.blocks.get(*x).is_some_and(|b| b.name == n)).cloned().collect::<Vec<_>>();
            let (heard, recorded) = (named(crate::mixer::HEARD), named(crate::mixer::RECORDED));
            let rest: Vec<String> = chip.iter().filter(|x| !heard.contains(x) && !recorded.contains(x)).cloned().collect();
            let s = |x: &str| vec![x.to_string()];
            // the card's own heard and recorded sources are drawn inside the two strip cards' blocks
            let _ = (heard, recorded);
            [s("@mixer/heard"), s("@record/talk"), s("@mixer/recorded"), s("@speakers/hear"), s("@record/sockets"), theirs(false), rest].concat() // "Hear yourself" only where the device has a sidetone of its own (Windows)
        }
        else { [ours(page), theirs(false), theirs(true)].concat() };
        v.into_iter().filter(|x| !(self.plain && x == "@sound/mode")).collect()
    }
}
pub const HEAR_ABOUT: &str = "Your own voice in your headphones, straight from the device, so you don't talk too loud.";
fn free<T>(m: &IndexMap<String, T>, id: String) -> String { if !m.contains_key(&id) { return id; } (2..).map(|n| format!("{id}~{n}")).find(|x| !m.contains_key(x)).unwrap() }

struct Drag { id: String, from: String, name: String }
/// A place something can be dropped at. `across`: its neighbours are left and right of it. An empty `id` stands for the start of the list.
struct Spot { list: String, id: String, rect: Rect, across: bool }
struct Naming { id: String, own: String, text: String, fresh: bool,
    /// A socket: what its hardware file says, changed in the window and saved with Done.
    socket: Option<crate::profile::SocketDef>,
    /// The list it is in, and its look and size before. Only for blocks and controls.
    list: String, before: Style,
    /// The window goes to the left side, when the thing itself is on the right.
    left: bool }
/// Pulling at the corner: what, its size and height at the start, and where the pointer was.
struct Grip { id: String, size: f32, height: f32, from: f32 }
/// Resting on a page in the side panel while dragging opens it.
struct Rest { page: String, since: f64 }

#[derive(Default)]
pub struct Edit {
    pub on: bool,
    /// The page to go back to afterwards.
    pub back: Option<String>,
    before: Layout,
    drag: Option<Drag>,
    spots: Vec<Spot>,
    own: HashMap<String, Vec<String>>,
    naming: Option<Naming>,
    grip: Option<Grip>,
    rest: Option<Rest>,
    /// The pages in the side panel, and where they are.
    doors: Vec<(String, Rect)>,
    /// What is on a page right now. Everything else is offered to be added.
    used: HashSet<String>,
    /// Typed into the search box of the Elements panel.
    search: String,
    /// The Mixer's strips, as drawn this time: list → (id, name). They can be removed and put back like controls.
    pub strips: HashMap<String, Vec<(String, String)>>,
}

/// Where something dragged out of the Elements panel comes from: a block, a control, a new socket or heading.
const NEW_BLOCK: &str = "page/@elements";
const NEW_CONTROL: &str = "block/@elements";
const NEW_SOCKET: &str = "sockets-new";
const NEW_STRIP: &str = "strips-new";
fn from_elements(list: &str) -> bool { list == NEW_BLOCK || list == NEW_CONTROL || list == NEW_SOCKET || list == NEW_STRIP }
/// The lists of the Mixer's two rows of strips.
fn is_strips(list: &str) -> bool { list == NEW_STRIP || list == "block/@mixer/heard" || list == "block/@mixer/recorded" }
/// One thing in the Elements panel: its id, name, the list it is dragged from and its group.
struct El { id: String, name: String, from: &'static str, group: String, icon: &'static str }

/// 0 groups, 1 pages in the side panel, 2 blocks, 3 controls. Only things of one sort change places.
/// Things only move within their own kind of list: sockets stay among sockets.
fn sort(list: &str) -> u8 { if is_strips(list) { 5 } else if list == "side" { 0 } else if list.starts_with("side/") { 1 } else if list.starts_with("page/") { 2 } else if is_sockets(list) || list == NEW_SOCKET { 4 } else { 3 } }
/// The list that holds the order of a device's sockets ("socket:" and its name) and the headings over them ("heading:").
pub const SOCKETS: &str = "sockets";
/// What a heading is called until the user names it: the hardware's place, or "New heading" for one the user added.
pub fn heading_usual(h: &str) -> &str { if h.starts_with("my ") { "New heading" } else { h } }

pub struct Group { pub id: String, pub name: String, pub items: Vec<(String, String, String)> }

fn small(ui: &mut Ui, p: &Palette, r: Rect, icon: &str, name: &str, id: Id) -> bool {
    let b = ui.interact(r, id, Sense::click());
    b.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let hot = b.hovered() || b.has_focus();
    ui.painter().rect(r.shrink(1.0), p.radius * 0.5, if hot { p.control_hover } else { p.control }, Stroke::new(1.0, if hot { p.a } else { p.stroke }), StrokeKind::Inside);
    w::icon_at(ui.painter(), r.center(), icon, 14.0, if hot { p.a } else { p.text2 });
    b.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

impl App {
    fn arrange(&mut self, f: impl FnOnce(&mut Layout)) {
        f(&mut self.layout);
        let text = if self.layout == self.usual_layout() { String::new() } else { serde_json::to_string(&self.layout).unwrap_or_default() };
        self.set_pref("layout", text);
    }
    /// The arrangement that came with the profile.
    fn usual_layout(&self) -> Layout { self.profile().and_then(|p| p.resolve("layout.json")).and_then(|f| crate::profile::load_json(&f).ok()).unwrap_or_default() }
    pub fn load_layout(&mut self) {
        self.layout = self.pref("layout").and_then(|t| serde_json::from_str(t).ok()).unwrap_or_else(|| self.usual_layout());
        // the Recording page is now part of the Mixer: its blocks go back to their usual places there
        self.layout.lists.remove("page/@record");
        // the Mixer's Apps block became its two strip cards
        for l in self.layout.lists.values_mut() { l.order.retain(|x| x != "@mixer/apps"); }
    }
    pub fn start_edit(&mut self) {
        // the app's own pages can't be arranged
        if matches!(self.page.as_str(), "@apps" | "@devices" | "@teach" | "@settings" | "@tools") { self.page = self.home(); }
        self.edit = Edit { on: true, before: self.layout.clone(), ..Default::default() };
    }
    pub fn stop_edit(&mut self) { if let Some(p) = std::mem::take(&mut self.edit).back { self.page = p; } }
    /// The user's name for a page, else the usual one.
    pub fn called(&self, id: &str, usual: &str) -> String { self.layout.name(id).unwrap_or(usual).into() }
    pub fn view(&mut self, list: &str, own: &[String]) -> Vec<String> {
        if self.edit.on { self.edit.own.insert(list.into(), own.to_vec()); }
        self.layout.view(list, own)
    }

    // ================================================================ side panel
    /// The pages this device has, in their own order: group, page, title, icon.
    fn own_side(&self) -> Vec<(String, String, String, String)> {
        let mut v = vec![];
        let mut group = String::new();
        for n in &self.nav.navigation {
            if let Some(h) = &n.header { group = h.clone(); }
            if let Some(id) = &n.panel { let d = self.panels.get(id); v.push((group.clone(), id.clone(), d.map_or(id.clone(), |d| d.title.clone()), d.and_then(|d| d.icon.clone()).unwrap_or_else(|| "ChevronRight".into()))); }
        }
        let Some(d) = self.dev.as_ref().filter(|d| !d.preview) else { return v };
        let mut add = |id: &str, t: &str, i: &str| v.push(("Sound device".into(), id.into(), t.into(), i.into()));
        let (ends, jacks) = (self.endpoints_of(d), self.jacks_of(d));
        let out = ends.iter().any(|e| e.dir == Dir::Out) || jacks.iter().any(|j| j.out) || self.set.follow;
        if self.catalog.speakers.is_none() && out { add("@speakers", if d.kind.worn() { "Headphones" } else { "Speakers" }, if d.kind == Kind::Headset { "Headphones" } else { "SurroundSound" }); }
        // every device has one: at least the apps are on it
        add(crate::mixer::PAGE, "Mixer", "TuneVertical");
        // next to the device's own equalizer only while it is doing something
        let ends = self.endpoints_of(d);
        if !ends.is_empty() && (self.catalog.equalizer.is_none() || ends.iter().any(|e| self.set.effects.get(&crate::effects::key(e)).is_some_and(|c| c.on))) { add("@effects", if self.catalog.equalizer.is_some() { "Computer's equalizer" } else { "Equalizer & effects" }, "Equalizer"); }
        if cfg!(target_os = "linux") && d.hid.is_some() && d.profile.as_ref().is_some_and(|p| p.uses("hid")) && self.needs_access() { add("@access", "Device access", "ShieldKeyOutline"); }
        v
    }
    /// The side panel as the user arranged it, and the pages they left out.
    pub fn side(&self) -> (Vec<Group>, Vec<(String, String, String)>) {
        let all = self.own_side();
        let mut groups: Vec<String> = vec![];
        for a in &all { if !groups.contains(&a.0) { groups.push(a.0.clone()); } }
        let mut seen = std::collections::HashSet::new();
        let name = |a: &(String, String, String, String)| (a.1.clone(), self.called(&a.1, &a.2), a.3.clone());
        let list = self.layout.view("side", &groups).into_iter().map(|g| {
            let own: Vec<String> = all.iter().filter(|a| a.0 == g).map(|a| a.1.clone()).collect();
            let items = self.layout.view(&format!("side/{g}"), &own).iter().filter_map(|id| all.iter().find(|a| a.1 == *id)).filter(|a| seen.insert(a.1.clone())).map(name).collect();
            Group { name: self.called(&format!("side/{g}"), if g.starts_with("my ") { "New group" } else { &g }), id: g, items }
        }).collect();
        (list, all.iter().filter(|a| !seen.contains(&a.1)).map(name).collect())
    }

    pub fn side_list(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let (groups, left_out) = self.side();
        let edit = self.edit.on;
        if edit {
            let all = self.own_side();
            let mut own: Vec<String> = vec![];
            for a in &all { if !own.contains(&a.0) { own.push(a.0.clone()); } }
            for g in &groups { self.edit.own.insert(format!("side/{}", g.id), all.iter().filter(|a| a.0 == g.id).map(|a| a.1.clone()).collect()); }
            self.edit.own.insert("side".into(), own);
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut first = true;
        for g in groups {
            if g.items.is_empty() && !edit { continue; }
            let key = format!("side/{}", g.id);
            let mut folded = false;
            if !g.name.is_empty() || edit {
                ui.add_space(if first { 0.0 } else { 10.0 });
                if edit { self.group_bar(ui, &g) } else {
                    folded = self.layout.folded.contains(&g.id);
                    let here = g.items.iter().any(|i| i.0 == self.page);
                    if self.fold_bar(ui, &g.name, folded, here) { self.arrange(|l| if folded { l.folded.retain(|x| *x != g.id) } else { l.folded.push(g.id.clone()) }); }
                }
            }
            first = false;
            if folded { continue; }
            for (id, title, icon) in &g.items { self.side_item(ui, id, title, icon, edit.then_some(key.as_str())); }
        }
        if edit {
            ui.add_space(10.0);
            if !left_out.is_empty() {
                let names: Vec<_> = left_out.iter().map(|x| (x.1.clone(), true)).collect();
                if let Some(i) = w::dropdown(ui, "add page", ui.available_width(), "Add a page…", &names) {
                    let id = left_out[i].0.clone();
                    // back to where it came from, if that is still there
                    let home = self.own_side().iter().find(|a| a.1 == id).map(|a| format!("side/{}", a.0)).unwrap_or_default();
                    let own = self.edit.own.get(&home).cloned().unwrap_or_default();
                    self.arrange(|l| { l.put(&home, &own, &id, &At::End); let g = home.trim_start_matches("side/").to_string(); if let Some(s) = l.lists.get_mut("side") && !s.order.contains(&g) { s.off.retain(|x| *x != g); } });
                }
                ui.add_space(6.0);
            }
            if w::button_w(ui, &p, "New group", Some("Plus"), false, Some(ui.available_width())).clicked() {
                let id = (1..).map(|n| format!("my {n}")).find(|x| !self.layout.lists.get("side").is_some_and(|l| l.order.contains(x))).unwrap();
                let own = self.edit.own.get("side").cloned().unwrap_or_default();
                self.arrange(|l| l.put("side", &own, &id, &At::End));
                self.edit.naming = Some(Naming { id: format!("side/{id}"), own: "New group".into(), text: String::new(), fresh: true, socket: None, list: String::new(), before: Style::default(), left: false });
            }
            return;
        }
        ui.add_space(if first { 0.0 } else { 10.0 });
        // with a device open, the apps are on its Mixer page
        let mut items = if self.dev.as_ref().is_some_and(|d| !d.preview) { vec![] } else { vec![("@apps", "Apps", "Apps")] };
        items.extend([("@devices", "My devices", "SpeakerMultiple"), ("@teach", "Teach a device", "SchoolOutline"), ("@settings", "Settings", "CogOutline")]);
        if self.set.advanced { items.push(("@tools", "Developer tools", "Radar")); }
        let here = items.iter().any(|i| i.0 == self.page);
        if self.fold_bar(ui, "This computer", self.set.fold_computer, here) { self.set.fold_computer = !self.set.fold_computer; self.save(); }
        if !self.set.fold_computer { for (id, t, i) in items { self.side_item(ui, id, t, i, None); } }
    }

    /// The heading of a group. A click folds it.
    fn fold_bar(&mut self, ui: &mut Ui, name: &str, folded: bool, here: bool) -> bool {
        let p = self.pal.clone();
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        b.widget_info(|| WidgetInfo::selected(Role::Button, true, !folded, name));
        let c = if folded && here { p.a } else if b.hovered() || b.has_focus() { p.text } else { p.text3 };
        let g = ui.painter().layout(name.to_uppercase(), semi(10.5), c, r.width() - 34.0);
        ui.painter().galley(pos2(r.left() + 6.0, r.center().y - g.size().y / 2.0), g, c);
        w::icon_at(ui.painter(), pos2(r.right() - 12.0, r.center().y), if folded { "ChevronRight" } else { "ChevronDown" }, 16.0, c);
        b.on_hover_text(if folded { "Open" } else { "Fold" }).on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    fn group_bar(&mut self, ui: &mut Ui, g: &Group) {
        let p = self.pal.clone();
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::drag());
        let key = format!("side/{}", g.id);
        let name = if g.name.is_empty() { "No heading" } else { &g.name };
        ui.painter().rect_filled(r, p.radius * 0.5, if b.hovered() { p.hover } else { p.control.gamma_multiply(0.5) });
        w::icon_at(ui.painter(), pos2(r.left() + 11.0, r.center().y), "DragVertical", 16.0, p.text3);
        ui.painter().text(pos2(r.left() + 23.0, r.center().y), Align2::LEFT_CENTER, name.to_uppercase(), semi(10.5), p.text2);
        self.spot("side", &g.id, r, false);
        self.spot(&key, "", r, false);
        let b = b.on_hover_cursor(CursorIcon::Grab);
        if b.drag_started() { self.edit.drag = Some(Drag { id: g.id.clone(), from: "side".into(), name: name.into() }); }
        let at = |n: f32| Rect::from_center_size(pos2(r.right() - 14.0 - n * 26.0, r.center().y), Vec2::splat(24.0));
        let mine = g.id.starts_with("my ");
        if mine && g.items.is_empty() && small(ui, &p, at(1.0), "Close", "Remove this group", b.id.with("x")) { self.arrange(|l| { l.take("side", &[], &g.id); l.names.remove(&key); l.lists.remove(&key); }); }
        if small(ui, &p, at(0.0), "PencilOutline", "Rename", b.id.with("n")) { self.rename(&key, if mine { "New group" } else { &g.id }, name); }
    }

    fn side_item(&mut self, ui: &mut Ui, id: &str, title: &str, icon: &str, list: Option<&str>) {
        let p = self.pal.clone();
        let on = self.page == id;
        let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), if list.is_some() { Sense::click_and_drag() } else { Sense::click() });
        b.widget_info(|| WidgetInfo::selected(Role::Button, true, on, title));
        let rad = p.radius * 0.66;
        if on { ui.painter().rect_filled(r, rad, p.selected); } else if b.hovered() { ui.painter().rect_filled(r, rad, p.hover); }
        if b.has_focus() { ui.painter().rect_stroke(r, rad, Stroke::new(1.5, p.a), StrokeKind::Inside); }
        let x = r.left() + if list.is_some() { 14.0 } else { 0.0 };
        if list.is_some() { w::icon_at(ui.painter(), pos2(r.left() + 11.0, r.center().y), "DragVertical", 16.0, p.text3); }
        w::icon_at(ui.painter(), pos2(x + 22.0, r.center().y), icon, 19.0, if on { p.a } else { p.text2 });
        let mut job = text::LayoutJob::simple_singleline(title.into(), if on { semi(13.5) } else { body(13.5) }, p.text);
        job.wrap = text::TextWrapping::truncate_at_width(r.right() - x - 43.0 - if list.is_some() { 58.0 } else { 4.0 });
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(x + 43.0, r.center().y - g.size().y / 2.0), g, p.text);
        if id == "@settings" && !self.pages.updates.is_empty() {
            ui.painter().circle_filled(pos2(r.right() - 14.0, r.center().y), 4.0, p.a);
            b.clone().on_hover_text("An update for a component is available");
        }
        if b.clicked() { self.page = id.into(); }
        let Some(list) = list else { b.on_hover_cursor(CursorIcon::PointingHand); return };
        self.spot(list, id, r, false);
        self.edit.doors.push((id.into(), r));
        if b.drag_started() { self.edit.drag = Some(Drag { id: id.into(), from: list.into(), name: title.into() }); }
        let at = |n: f32| Rect::from_center_size(pos2(r.right() - 14.0 - n * 26.0, r.center().y), Vec2::splat(24.0));
        if small(ui, &p, at(1.0), "PencilOutline", "Rename", b.id.with("n")) {
            let usual = self.own_side().into_iter().find(|a| a.1 == id).map_or(String::new(), |a| a.2);
            self.rename(id, &usual, title);
        }
        if small(ui, &p, at(0.0), "Close", "Take it off the side panel", b.id.with("x")) { let own = self.edit.own.get(list).cloned().unwrap_or_default(); self.arrange(|l| l.take(list, &own, id)); }
        b.on_hover_cursor(CursorIcon::Grab);
    }

    // ================================================================ pages
    /// Whether a block has something to show on this device right now.
    pub fn block_shows(&mut self, id: &str) -> bool {
        let Some(b) = self.catalog.blocks.get(id) else { return false };
        if b.index.is_some() { return self.with_ctx(|c| c.shows(id)); }
        let Some(d) = self.dev.clone().filter(|d| !d.preview) else { return false };
        let has = |dir: Dir| self.endpoints_of(&d).iter().any(|e| e.dir == dir);
        match id {
            "@sound/out" | "@speakers/setup" => has(Dir::Out), "@sound/in" => has(Dir::In) || self.can_record(&d) || (self.set.follow && self.default_end(Dir::In).is_some()),
            "@sound/mode" => self.card_of(&d).is_some_and(|c| !self.screens_of(&d).is_empty() || c.modes.len() > 1),
            "@sound/windows" => cfg!(windows),
            "@speakers/surround" => self.can_surround(),
            // choosing where sound goes belongs to "Default device" only
            // Listen on and Talk into sit at the top of Output and Input; alone only when those aren't on a page
            "@sound/default" => self.set.follow && !self.on_a_page("@sound/out"), "@record/talk" => self.set.follow && !self.on_a_page("@sound/in"),
            // while editing an empty one shows, so sockets can be added to it
            "@speakers/sockets" => self.jacks_of(&d).iter().any(|j| j.out) || (self.edit.on && has(Dir::Out)), "@record/sockets" => self.jacks_of(&d).iter().any(|j| !j.out) || (self.edit.on && (has(Dir::In) || self.can_record(&d))),
            "@speakers/hear" => !b.own.is_empty() || !self.hear_controls(&d).is_empty(),
            "@mixer/heard" | "@mixer/recorded" => true,
            "@effects/mic" => self.fx == Support::Yes && self.fx_now().is_some_and(|x| x.0.dir == Dir::In || crate::components::noise::available()),
            _ => self.fx == Support::Yes && (has(Dir::Out) || has(Dir::In)),
        }
    }
    /// The heading of a built-in block. While editing the bar above the block has it.
    pub fn head(&self, ui: &mut Ui, id: &str, usual: &str, about: Option<&str>) {
        if self.edit.on { return; }
        // under a folding title only what it is about
        if self.titled { if let Some(a) = about { w::caption(ui, &self.pal, a); ui.add_space(6.0); } return; }
        w::section(ui, &self.pal, self.layout.name(id).unwrap_or(usual), about);
    }
    fn folded(&self, id: &str) -> bool { self.pref("folded").is_some_and(|f| f.lines().any(|x| x == id)) }
    /// A block under a title that folds it away, remembered per device. Big switches at the top of a page don't fold.
    fn folding(&mut self, ui: &mut Ui, id: &str) {
        let Some(b) = self.catalog.blocks.get(id) else { return };
        let hero = id == "@effects/switch" || self.catalog.section(&self.panels, id).is_some_and(|(_, s)| s.style == "hero");
        if hero { self.block(ui, id); return; }
        let name = self.called(id, &b.name.clone());
        let folded = self.folded(id);
        let p = self.pal.clone();
        ui.add_space(20.0);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        let hot = resp.hovered();
        w::icon_at(ui.painter(), pos2(r.left() + 8.0, r.center().y), if folded { "ChevronRight" } else { "ChevronDown" }, 18.0, if hot { p.a } else { p.text3 });
        ui.painter().text(pos2(r.left() + 22.0, r.center().y), Align2::LEFT_CENTER, &name, semi(14.5), if hot { p.a } else { p.text });
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, !folded, &name));
        if resp.on_hover_text(if folded { "Show" } else { "Fold away" }).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let mut all: Vec<String> = self.pref("folded").map(|f| f.lines().map(String::from).collect()).unwrap_or_default();
            if folded { all.retain(|x| x != id); } else { all.push(id.into()); }
            self.set_pref("folded", all.join("\n"));
        }
        if folded { return; }
        ui.add_space(4.0);
        self.titled = true;
        self.block(ui, id);
        self.titled = false;
    }

    fn block(&mut self, ui: &mut Ui, id: &str) {
        let usual = (self.pal.look, self.pal.scale);
        self.pal = self.pal.styled(&self.layout.style(id));
        self.block_(ui, id);
        (self.pal.look, self.pal.scale) = usual;
    }
    fn block_(&mut self, ui: &mut Ui, id: &str) {
        // AudioDeck's own blocks; a profile's or the mixer's are drawn with what was put into them
        let ours = self.catalog.blocks.get(id).is_some_and(|b| b.index.is_none());
        match id {
            "@sound/default" => self.default_choice(ui, Dir::Out), "@record/talk" => self.default_choice(ui, Dir::In), "@sound/out" => self.ends(ui, Dir::Out), "@sound/in" => self.ends(ui, Dir::In), "@sound/mode" => self.mode(ui), "@sound/windows" => self.windows_sound(ui),
            "@speakers/setup" => self.speaker_setup(ui), "@speakers/surround" => self.surround_block(ui), "@speakers/sockets" => self.sockets(ui, true), "@record/sockets" => self.sockets(ui, false), "@speakers/hear" => self.hear(ui), "@mixer/heard" | "@mixer/recorded" => self.mix_strips(ui, id),
            "@effects/switch" | "@effects/mic" | "@effects/eq" | "@effects/tone" => self.fx_block(ui, id),
            _ => { let spots = self.with_ctx(|c| { c.block(ui, id); std::mem::take(&mut c.spots) }); self.drawn = spots; }
        }
        if ours { let guests = self.with_ctx(|c| { c.guests(ui, id); std::mem::take(&mut c.spots) }); self.drawn.extend(guests); }
    }

    /// A page made of blocks, in the user's order and sizes.
    pub fn blocks(&mut self, ui: &mut Ui, page: &str) {
        let p = self.pal.clone();
        self.catalog.plain = self.dev.as_ref().is_some_and(|d| self.plain_profile(d));
        let (key, own) = (format!("page/{page}"), self.catalog.of_page(page));
        let ids: Vec<String> = self.view(&key, &own).into_iter().filter(|b| self.block_shows(b)).collect();
        // the speaker row holds the main volume when it is on this page with two or more speakers
        self.pages.master_with_speakers = self.dev.clone().filter(|_| ids.iter().any(|b| b == "@speakers/setup"))
            .and_then(|d| self.setup_end(&d)).filter(|e| e.channels.len() > 1).map(|e| e.id);
        if self.edit.on { self.edit.used = self.in_use(); }
        if !self.edit.on && (page == "@sound" || self.catalog.speakers.as_deref() == Some(page)) { self.apart_notice(ui); }
        let widths: Vec<u8> = ids.iter().map(|b| self.layout.width(page, b)).collect();
        let gap = 18.0;
        for row in layout::rows(&widths, ui.available_width(), gap, 340.0) {
            if let [(i, _)] = row[..] && widths[i] == 6 { ui.push_id(&ids[i], |ui| self.framed(ui, page, &ids[i], false)); continue; }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, size) in row {
                    ui.push_id(&ids[i], |ui| ui.allocate_ui_with_layout(vec2(size, 0.0), Layout_::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(size);
                        self.framed(ui, page, &ids[i], true);
                    }));
                }
            });
        }
        if !self.edit.on { return; }
        ui.add_space(20.0);
        if ids.is_empty() { w::card(ui, &p, |ui| w::caption(ui, &p, "This page is empty. Drag something onto it from Elements, on the right.")); }
        self.spot(&key, "", Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 40.0)), false);
        ui.add_space(60.0);
    }
    /// On the Mixer: true for a Recording block, false for a Playback one, None for one shown under both.
    fn mix_side(&self, id: &str) -> Option<bool> {
        let name = self.catalog.blocks.get(id).map(|b| b.name.as_str());
        if id == "@mixer/recorded" || id.starts_with("@record/") || name == Some(crate::mixer::RECORDED) { Some(true) }
        else if id == "@mixer/heard" || id == "@speakers/hear" || name == Some(crate::mixer::HEARD) { Some(false) }
        else { None }
    }
    fn page_name(&self, page: &str) -> String {
        let usual = match page { "@record" => "Recording", "@mixer" => "Mixer", "@speakers" => "Speakers", "@effects" => "Equalizer & effects", x => self.panels.get(x).map_or(x, |d| &d.title) };
        self.called(page, usual)
    }

    /// One block; while editing with a bar to move, size, rename and remove it, and handles on what is inside.
    fn framed(&mut self, ui: &mut Ui, page: &str, id: &str, across: bool) {
        if !self.edit.on {
            // the Mixer's tab: only Playback's blocks, or only Recording's
            if page == crate::mixer::PAGE && let Some(rec) = self.mix_side(id) {
                if rec != self.pages.mix_rec { return; }
                // the tab already names it: no folding title of its own
                if id.starts_with("@mixer/") { ui.add_space(10.0); self.titled = true; self.block(ui, id); self.titled = false; return; }
            }
            self.folding(ui, id);
            return;
        }
        let p = self.pal.clone();
        let list = format!("page/{page}");
        let Some((usual, own, theirs)) = self.catalog.blocks.get(id).map(|b| (b.name.clone(), b.own.clone(), b.index.is_some())) else { return };
        let name = self.called(id, &usual);
        ui.add_space(16.0);
        let edge = ui.painter().add(Shape::Noop);
        let inside = Frame::new().inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::drag());
            w::icon_at(ui.painter(), pos2(r.left() + 9.0, r.center().y), "DragVertical", 20.0, if b.hovered() { p.a } else { p.text3 });
            // sizes, then rename, then remove, from the right
            let sizes = [(2, "⅓"), (3, "½"), (4, "⅔"), (6, "Full")];
            let now = self.layout.width(page, id);
            let segs = sizes.map(|s| Seg { label: s.1, icon: None, on: s.0 == now });
            let seg = Rect::from_min_size(pos2(r.right() - 62.0 - 168.0, r.top() - 2.0), vec2(160.0, 36.0));
            let mut job = text::LayoutJob::simple_singleline(name.clone(), semi(14.0), p.text);
            job.wrap = text::TextWrapping::truncate_at_width((seg.left() - r.left() - 30.0).max(20.0));
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, p.text);
            let b = b.on_hover_cursor(CursorIcon::Grab);
            if b.drag_started() { self.edit.drag = Some(Drag { id: id.into(), from: list.clone(), name: name.clone() }); }
            let mut side = ui.new_child(UiBuilder::new().max_rect(seg).id_salt("size"));
            if let Some(i) = w::segmented(&mut side, &p, 160.0, &segs) { self.arrange(|l| l.set_width(page, id, sizes[i].0)); }
            let at = |n: f32| Rect::from_center_size(pos2(r.right() - 13.0 - n * 29.0, r.center().y), Vec2::splat(27.0));
            if small(ui, &p, at(1.0), "PencilOutline", &format!("Change {name}"), b.id.with("n")) { self.change(id, &usual, &name, &list); }
            if small(ui, &p, at(0.0), "Close", "Take it off this page", b.id.with("x")) { let own = self.catalog.of_page(page); self.arrange(|l| l.take(&list, &own, id)); }
            ui.add_space(6.0);
            self.drawn.clear();
            let drawn = ui.scope(|ui| { ui.disable(); ui.set_opacity(0.8); self.block(ui, id); }).response.rect;
            if !theirs && self.styles(id).1 { self.grip(ui, id, drawn); }
            let key = format!("block/{id}");
            let mut own = own.clone();
            if let Some(s) = self.edit.strips.get(&key) { own.extend(s.iter().map(|x| x.0.clone())); }
            self.edit.own.insert(key.clone(), own);
            let spots = std::mem::take(&mut self.drawn);
            if spots.is_empty() { self.spot(&key, "", if theirs { drawn } else { drawn.with_min_y(drawn.bottom() - 12.0) }, false); }
            let sockets = if id == "@record/sockets" { SOCKETS_IN } else { SOCKETS };
            for (c, r) in spots {
                // a control of a block drawn inside this one (the card's own mixer, in a row of strips) stays in its own block's list
                let inner = c.rsplit_once('/').map(|x| x.0.to_string()).filter(|b| b != id && self.catalog.blocks.contains_key(b)).map(|b| format!("block/{b}"));
                let list = if c.starts_with("socket:") || c.starts_with("heading:") { sockets.to_string() } else { inner.unwrap_or_else(|| key.clone()) };
                if !self.edit.own.contains_key(&list) { let o = self.own_list(&list); self.edit.own.insert(list.clone(), o); }
                self.handle(ui, &list, &c, r.expand2(vec2(0.0, 2.0)));
            }
            if id == "@speakers/sockets" || id == "@record/sockets" {
                // an empty list still takes sockets and headings dragged in
                if !self.edit.spots.iter().any(|s| s.list == sockets) { self.spot(sockets, "", drawn, false); }
                ui.add_space(8.0);
                w::caption(ui, &p, "Drag sockets under a heading; a heading holds the sockets after it. New sockets and headings are in Elements, on the right. The pencil on a socket changes it.");
            }
        }).response.rect;
        ui.painter().set(edge, epaint::RectShape::new(inside, p.radius, p.bg.gamma_multiply(0.6), Stroke::new(1.0, p.a.gamma_multiply(0.55)), StrokeKind::Inside));
        self.spot(&list, id, inside, across);
    }
    /// Controls the device really has, worth offering.
    fn hub_has(&self, c: &ControlDef) -> bool { let keys = [&c.bind, &c.toggle, &c.level]; keys.iter().all(|k| k.is_none()) && !c.kind.is_empty() || keys.iter().filter_map(|k| k.as_ref()).any(|k| self.hub.has(k)) }

    /// Move, rename and remove one control inside a block.
    fn handle(&mut self, ui: &mut Ui, list: &str, id: &str, r: Rect) {
        let p = self.pal.clone();
        let strip = self.edit.strips.values().flatten().find(|x| x.0 == id).map(|x| x.1.clone());
        let usual = if let Some(s) = strip { s } else { self.catalog.controls.get(id).map_or_else(|| id.strip_prefix("socket:").or(id.strip_prefix("heading:").map(heading_usual)).unwrap_or_default().to_string(), |c| c.name.clone()) };
        let name = self.called(id, &usual);
        let socket = id.starts_with("socket:");
        let across = socket || (!is_sockets(list) && r.width() < 240.0);
        self.spot(list, id, r, across);
        let b = ui.interact(r, ui.scope_id().with(("handle", list, id)), Sense::drag());
        let hot = b.hovered() || b.dragged();
        ui.painter().rect(r, p.radius * 0.66, if hot { p.a.gamma_multiply(0.07) } else { Color32::TRANSPARENT }, Stroke::new(1.0, if hot { p.a } else { p.text3.gamma_multiply(0.45) }), StrokeKind::Inside);
        if b.drag_started() { self.edit.drag = Some(Drag { id: id.into(), from: list.into(), name: name.clone() }); }
        b.clone().on_hover_cursor(CursorIcon::Grab);
        // on a narrow one the icon sits between them
        let at = |n: f32| Rect::from_min_size(pos2(if across && n > 0.0 { r.left() + 2.0 } else { r.right() - 25.0 - n * 24.0 }, r.top() + 2.0), Vec2::splat(23.0));
        if small(ui, &p, at(1.0), "PencilOutline", &format!("Change {name}"), b.id.with("n")) { self.change(id, &usual, &name, list); }
        // a socket is part of the device: it goes away in its window, from the hardware file
        if socket { return; }
        if small(ui, &p, at(0.0), "Close", &format!("Remove {name}"), b.id.with("x")) { let own = self.edit.own.get(list).cloned().unwrap_or_default(); self.arrange(|l| l.take(list, &own, id)); }
        if self.styles(id).1 { self.grip(ui, id, r); }
    }

    /// Whether a block or control can have a look, and a size, of its own.
    fn styles(&self, id: &str) -> (bool, bool) {
        if let Some(c) = self.catalog.controls.get(id) { return c.def.styles(); }
        let Some(b) = self.catalog.blocks.get(id) else { return (false, false) };
        let own = match id { "@sound/out" | "@sound/in" | "@speakers/setup" | "@effects/mic" | "@effects/tone" => (true, true), "@effects/eq" => (false, true), _ => (false, false) };
        self.layout.view(&format!("block/{id}"), &b.own).iter().filter_map(|c| self.catalog.controls.get(c)).map(|c| c.def.styles()).fold(own, |a, b| (a.0 || b.0, a.1 || b.1))
    }
    /// The corner to pull at, for a bigger or smaller one.
    fn grip(&mut self, ui: &mut Ui, id: &str, r: Rect) {
        let p = self.pal.clone();
        let c = Rect::from_min_max(r.max - Vec2::splat(22.0), r.max);
        let g = ui.interact(c, ui.scope_id().with(("grip", id)), Sense::drag());
        g.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Size"));
        let y = ui.input(|i| i.pointer.latest_pos()).map_or(0.0, |at| at.y);
        if g.drag_started() { let size = self.layout.style(id).scale().unwrap_or(1.0); self.edit.grip = Some(Grip { id: id.into(), size, height: r.height().max(40.0), from: y }); }
        let held = self.edit.grip.as_ref().filter(|x| x.id == id).map(|x| x.size * (1.0 + (y - x.from) / x.height));
        let hot = g.hovered() || held.is_some();
        ui.painter().rect_filled(c.shrink(1.0), p.radius * 0.5, if hot { p.control_hover } else { p.control });
        for n in [5.0, 10.0, 15.0] { ui.painter().line_segment([c.right_bottom() - vec2(n + 2.0, 4.0), c.right_bottom() - vec2(4.0, n + 2.0)], Stroke::new(1.5, if hot { p.a } else { p.text3 })); }
        if let Some(size) = held {
            let size = ((size * 20.0).round() * 5.0).clamp(Style::LEAST as f32, Style::MOST as f32) as u16;
            let mut s = self.layout.style(id);
            s.size = (size != 100).then_some(size);
            self.layout.set_style(id, s);
            g.clone().show_tooltip_text(format!("{size} %"));
            // written to disk once, when let go
            if !ui.input(|i| i.pointer.any_down()) { self.edit.grip = None; self.arrange(|_| {}); }
        }
        g.on_hover_cursor(CursorIcon::ResizeNwSe).on_hover_text("Pull to change the size");
    }

    // ================================================================ dragging, names, the bar on top
    fn spot(&mut self, list: &str, id: &str, rect: Rect, across: bool) { self.edit.spots.push(Spot { list: list.into(), id: id.into(), rect, across }); }
    fn rename(&mut self, id: &str, own: &str, now: &str) { self.change(id, own, now, ""); }
    fn change(&mut self, id: &str, own: &str, now: &str, list: &str) {
        let socket = id.strip_prefix("socket:").and_then(|s| self.dev.clone().and_then(|d| self.socket_defs(&d).into_iter().find(|x| x.name == s)));
        self.edit.naming = Some(Naming { id: id.into(), own: own.into(), text: now.into(), fresh: list.is_empty(), list: list.into(), socket, before: self.layout.style(id), left: self.ctx.input(|i| i.pointer.latest_pos().is_some_and(|at| at.x > i.content_rect().center().x + 60.0)) });
    }

    /// Near the edge while dragging: the page moves along.
    pub fn edge_scroll(&self, ui: &mut Ui, view: Rect) {
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| self.edit.drag.is_some() && view.x_range().contains(at.x)) else { return };
        let speed = if at.y > view.bottom() - 60.0 { -14.0 } else if at.y < view.top() + 60.0 { 14.0 } else { return };
        ui.scroll_with_delta(vec2(0.0, speed));
        ui.ctx().request_repaint();
    }

    /// After everything is drawn: shows where a dragged thing would go, and puts it there.
    pub fn finish_edit(&mut self, ctx: &Context) {
        let p = self.pal.clone();
        let spots = std::mem::take(&mut self.edit.spots);
        let doors = std::mem::take(&mut self.edit.doors);
        let rest = self.edit.rest.take();
        if let Some(d) = self.edit.drag.take() {
            let at = ctx.input(|i| i.pointer.latest_pos());
            let target = at.and_then(|at| {
                let near = spots.iter().filter(|s| sort(&s.list) == sort(&d.from)).min_by(|a, b| a.rect.distance_to_pos(at).total_cmp(&b.rect.distance_to_pos(at))).filter(|s| s.rect.distance_to_pos(at) < 90.0)?;
                let after = !near.id.is_empty() && if near.across { at.x > near.rect.center().x } else { at.y > near.rect.center().y };
                Some((near, after))
            });
            // a block or control held over a page in the side panel goes there
            let over = at.filter(|_| (2..4).contains(&sort(&d.from))).and_then(|at| doors.into_iter().find(|x| x.1.contains(at)));
            let now = ctx.input(|i| i.time);
            if let Some((page, _)) = over.as_ref().filter(|x| x.0 != self.page) {
                let r = rest.filter(|r| r.page == *page).unwrap_or(Rest { page: page.clone(), since: now });
                if now - r.since > 0.45 { self.page = page.clone(); } else { self.edit.rest = Some(r); }
            }
            let done = ctx.input(|i| !i.pointer.any_down());
            let stop = ctx.input(|i| i.key_pressed(Key::Escape));
            if !done && !stop {
                let q = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragging")));
                if let Some((_, r)) = &over { q.rect_stroke(*r, p.radius * 0.66, Stroke::new(2.0, p.a), StrokeKind::Inside); }
                if over.is_none() && let Some((s, after)) = &target {
                    let line = Stroke::new(3.0, p.a);
                    if s.across { q.vline(if *after { s.rect.right() + 3.0 } else { s.rect.left() - 3.0 }, s.rect.y_range(), line); } else { q.hline(s.rect.x_range(), if *after || s.id.is_empty() { s.rect.bottom() + 2.0 } else { s.rect.top() - 2.0 }, line); }
                }
                if let Some(at) = at {
                    let g = q.layout_no_wrap(d.name.clone(), semi(13.0), p.on_accent);
                    let r = Rect::from_min_size(at + vec2(14.0, 10.0), g.size() + vec2(20.0, 12.0));
                    q.rect_filled(r, p.radius * 0.66, p.a);
                    q.galley(r.min + vec2(10.0, 6.0), g, p.on_accent);
                }
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                ctx.request_repaint();
                self.edit.drag = Some(d);
            } else if !stop && let Some((page, _)) = over.filter(|x| x.0 != self.page) {
                // let go on the name of a page: to the end of it, a control into its first block with controls
                let all: Vec<_> = self.places(&d.id, &d.from).into_iter().filter(|x| x.2 == page).collect();
                let takes = |x: &str| x.strip_prefix("block/").is_some_and(|b| self.catalog.blocks.get(b).is_some_and(|b| !b.own.is_empty()));
                if let Some((to, name, _)) = all.iter().find(|x| takes(&x.0)).or(all.first()).cloned() {
                    let from = self.edit.own.get(&d.from).cloned().unwrap_or_default();
                    let own = self.own_list(&to);
                    if from_elements(&d.from) { self.arrange(|l| l.put(&to, &own, &d.id, &At::End)); } else { self.arrange(|l| l.hand_over((&d.from, &from), (&to, &own), &d.id)); }
                    self.toast(format!("{} moved to {name}", d.name), false);
                }
            } else if !stop && let Some((s, after)) = target {
                let own = |l: &str| self.edit.own.get(l).cloned().unwrap_or_default();
                let (from, to) = (own(&d.from), own(&s.list));
                let place = if s.id.is_empty() { self.layout.view(&s.list, &to).into_iter().find(|x| *x != d.id).map_or(At::End, At::Before) } else if after { At::After(s.id.clone()) } else { At::Before(s.id.clone()) };
                let list = s.list.clone();
                if d.from == NEW_SOCKET { self.new_socket(&d.id, &list, &place); }
                else if list != d.from || s.id != d.id { self.arrange(|l| { if list != d.from && !from_elements(&d.from) { l.take(&d.from, &from, &d.id); } l.put(&list, &to, &d.id, &place); }); }
            }
        }
        self.item_window(ctx);
    }

    /// The pencil: name, look, size and page of one thing. What you pick shows behind the window straight away.
    fn item_window(&mut self, ctx: &Context) {
        let p = self.pal.clone();
        let Some(mut n) = self.edit.naming.take() else { return };
        let (look, size) = if n.list.is_empty() { (false, false) } else { self.styles(&n.id) };
        let places = self.places(&n.id, &n.list);
        let id = Id::unique("naming");
        // beside the page, not on top of what is being changed
        let mut m = Modal::new(id).frame(Frame::popup(&ctx.global_style()).inner_margin(18.0));
        if !n.list.is_empty() { m = m.backdrop_color(Color32::from_black_alpha(50)).area(if n.left { Modal::default_area(id).anchor(Align2::LEFT_BOTTOM, vec2(300.0, -24.0)) } else { Modal::default_area(id).anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -24.0)) }); }
        let mut to = None;
        let r = m.show(ctx, |ui| {
            let wide = 360.0;
            ui.set_width(wide);
            w::label(ui, "Name", semi(if n.list.is_empty() { 18.0 } else { 14.0 }), p.text);
            let t = ui.add(TextEdit::singleline(&mut n.text).hint_text(&n.own).char_limit(40).desired_width(wide - 20.0).margin(Margin::symmetric(10, 8)));
            if n.fresh {
                n.fresh = false;
                t.request_focus();
                // typing replaces the old name
                let mut st = text_edit::TextEditState::load(ui.ctx(), t.id).unwrap_or_default();
                st.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(n.text.chars().count()))));
                st.store(ui.ctx(), t.id);
            }
            let enter = t.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let mut s = self.layout.style(&n.id);
            let old = s.clone();
            let onoff = self.catalog.controls.get(&n.id).is_some_and(|c| c.def.kind == "toggle");
            if look && onoff {
                ui.add_space(10.0);
                w::label(ui, "Looks like", semi(14.0), p.text);
                let ids = [theme::SWITCH, theme::TICK];
                let mut segs = vec![Seg { label: "Usual", icon: None, on: s.look.is_none() }];
                segs.extend([("Switch", ids[0]), ("Tick box", ids[1])].map(|(l, id)| Seg { label: l, icon: None, on: s.look.as_deref() == Some(id) }));
                if let Some(i) = w::segmented(ui, &p, wide, &segs) { s.look = (i > 0).then(|| ids[i - 1].to_string()); }
                w::caption(ui, &p, "Usual is the look you picked for the whole app in Settings.");
            } else if look {
                ui.add_space(10.0);
                w::label(ui, "Looks like", semi(14.0), p.text);
                let mut segs = vec![Seg { label: "Usual", icon: None, on: s.look.is_none() }];
                segs.extend(Look::ALL.map(|l| Seg { label: l.one(), icon: None, on: s.look.as_deref() == Some(l.id()) }));
                if let Some(i) = w::segmented(ui, &p, wide, &segs) { s.look = (i > 0).then(|| Look::ALL[i - 1].id().to_string()); }
                w::caption(ui, &p, "Usual is the look you picked for the whole app in Settings.");
            }
            if size {
                ui.add_space(10.0);
                let mut v = s.size.unwrap_or(100) as f64;
                ui.horizontal(|ui| {
                    w::label(ui, &format!("Size  {v:.0} %"), semi(14.0), p.text);
                    if s.size.is_some() { ui.with_layout(Layout_::right_to_left(Align::Center), |ui| if ui.add(Link::new("Normal size")).clicked() { v = 100.0; }); }
                });
                w::slider(ui, &p, wide, &mut v, &w::Range { min: Style::LEAST as f64, max: Style::MOST as f64, step: 5.0 }, true, "Size");
                s.size = (v as u16 != 100).then_some(v as u16);
            }
            if s != old { self.layout.set_style(&n.id, s); }
            if let Some(s) = n.socket.as_mut() {
                let seg = |ui: &mut Ui, label: &str, items: &[(&str, bool)]| { ui.add_space(10.0); w::label(ui, label, semi(14.0), p.text); w::segmented(ui, &p, wide, &items.iter().map(|x| Seg { label: x.0, icon: None, on: x.1 }).collect::<Vec<_>>()) };
                if let Some(i) = seg(ui, "Sound goes", &[("Out", s.out), ("In", !s.out)]) { s.out = i == 0; }
                if let Some(i) = seg(ui, "Where it is", &crate::ui::setup::PLACES.map(|x| (x.1, x.0 == s.place))) { s.place = crate::ui::setup::PLACES[i].0.into(); }
                if let Some(i) = seg(ui, "Carries", &crate::jacks::CHANNELS.map(|x| (x.1, x.0 == s.channel))) { s.channel = crate::jacks::CHANNELS[i].0.into(); }
                ui.add_space(10.0);
                w::label(ui, "Type", semi(14.0), p.text);
                let shape = if s.kind.is_empty() && s.digital { "optical".to_string() } else { s.kind.clone() };
                let jack = crate::jacks::is_jack(&shape);
                let names: Vec<_> = crate::jacks::KINDS.iter().map(|k| (k.1.to_string(), true)).collect();
                let now = if jack { "Jack" } else { crate::jacks::KINDS.iter().find(|k| k.0 == shape).map_or("Other", |k| k.1) };
                if let Some(i) = w::dropdown(ui, "socket kind", wide - 10.0, now, &names) { s.kind = crate::jacks::KINDS[i].0.into(); s.digital = crate::jacks::is_digital(&s.kind); }
                // a jack: its size
                if crate::jacks::is_jack(&s.kind) && !s.digital && let Some(i) = seg(ui, "Size", &crate::jacks::SIZES.map(|x| (x.1, x.0 == s.kind))) { s.kind = crate::jacks::SIZES[i].0.into(); }
                ui.add_space(10.0);
                w::label(ui, "Colour", semi(14.0), p.text);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (name, c) in std::iter::once(("", [0x8A, 0x8F, 0x9A])).chain(crate::jacks::COLORS) {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(25.0), Sense::click());
                        let on = s.color == name;
                        let label = if name.is_empty() { "No colour" } else { name };
                        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
                        ui.painter().circle(r.center(), 8.0, Color32::from_rgb(c[0], c[1], c[2]), Stroke::new(1.0, p.text3));
                        if on { ui.painter().circle_stroke(r.center(), 11.5, Stroke::new(2.0, p.a)); }
                        if resp.on_hover_text(label).on_hover_cursor(CursorIcon::PointingHand).clicked() { s.color = name.into(); }
                    }
                });
                w::caption(ui, &p, "These are saved in the device's hardware file, so they go along when you share it.");
                ui.add_space(6.0);
                if w::button(ui, &p, "Remove this socket", Some("Close"), false).clicked() { s.name.clear(); }
            }
            if !places.is_empty() {
                ui.add_space(10.0);
                w::label(ui, "Move to", semi(14.0), p.text);
                let names: Vec<_> = places.iter().map(|x| (x.1.clone(), true)).collect();
                if let Some(i) = w::dropdown(ui, "move to", wide - 10.0, if sort(&n.list) == 2 { "Another page…" } else { "Another page or block…" }, &names) { to = Some(i); }
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let save = w::button(ui, &p, if n.list.is_empty() { "Save" } else { "Done" }, Some("Check"), true).clicked() || enter;
                let back = self.layout.names.contains_key(&n.id) && w::button(ui, &p, "Original name", Some("Undo"), false).clicked();
                (save, back, w::button(ui, &p, "Cancel", None, false).clicked())
            }).inner
        });
        let (save, back, cancel) = r.inner;
        // a socket's hardware: Done keeps it, removing it takes it out of the device
        if let Some(s) = n.socket.clone().filter(|_| save || back) {
            let old = n.id.trim_start_matches("socket:").to_string();
            let mut all = self.dev.clone().map(|d| self.socket_defs(&d)).unwrap_or_default();
            if s.name.is_empty() { all.retain(|x| x.name != old); } else if let Some(x) = all.iter_mut().find(|x| x.name == old) { *x = s; }
            self.set_sockets(all);
        }
        if save || back || to.is_some() {
            let text = n.text.trim().to_string();
            let own = |l: &str| self.edit.own.get(l).cloned().unwrap_or_default();
            let from = own(&n.list);
            let place = to.map(|i| places[i].clone());
            let there = place.as_ref().map(|x| self.own_list(&x.0));
            self.arrange(|l| {
                if back || text.is_empty() || text == n.own { l.names.remove(&n.id); } else { l.names.insert(n.id.clone(), text); }
                if let (Some(x), Some(own)) = (&place, &there) { l.hand_over((&n.list, &from), (&x.0, own), &n.id); }
            });
            if let Some(x) = place { self.page = x.2; }
        } else if cancel || r.should_close() { self.layout.set_style(&n.id, n.before); } else { self.edit.naming = Some(n); }
    }

    /// Whether a block is on one of this device's pages.
    fn on_a_page(&self, block: &str) -> bool {
        self.side().0.into_iter().flat_map(|g| g.items).any(|(page, _, _)| self.layout.view(&format!("page/{page}"), &self.catalog.of_page(&page)).iter().any(|b| b == block))
    }
    /// Blocks on the pages of the side panel, and the controls in them. What isn't here is free to be added anywhere.
    fn in_use(&self) -> HashSet<String> {
        let mut used = HashSet::new();
        for (page, _, _) in self.side().0.into_iter().flat_map(|g| g.items) {
            for b in self.layout.view(&format!("page/{page}"), &self.catalog.of_page(&page)) {
                let own = self.catalog.blocks.get(&b).map_or(vec![], |x| x.own.clone());
                used.extend(self.layout.view(&format!("block/{b}"), &own));
                used.insert(b);
            }
        }
        // the card's own mixer blocks, drawn inside the Mixer's rows of strips
        for (b, x) in &self.catalog.blocks { if b.starts_with("@mixer/") && x.index.is_some() { used.extend(self.layout.view(&format!("block/{b}"), &x.own)); } }
        used
    }
    /// A control goes where it is put, out of every block that still holds it, so it is never there twice.
    fn bring(&mut self, to: &str, to_own: &[String], id: &str) {
        let holders: Vec<(String, Vec<String>)> = self.catalog.blocks.iter().map(|(b, x)| (format!("block/{b}"), x.own.clone())).filter(|(k, own)| k != to && self.layout.view(k, own).iter().any(|c| c == id)).collect();
        self.arrange(|l| { for (k, own) in &holders { l.take(k, own, id); } l.put(to, to_own, id, &At::End); });
    }

    /// What a page or block holds by itself.
    fn own_list(&self, list: &str) -> Vec<String> { match list.strip_prefix("page/") { Some(page) => self.catalog.of_page(page), None => self.catalog.blocks.get(list.trim_start_matches("block/")).map_or(vec![], |b| b.own.clone()) } }
    /// Where a block or control could go: list, name, page.
    fn places(&mut self, id: &str, from: &str) -> Vec<(String, String, String)> {
        // sockets belong to the device: they only change order and name
        if from.is_empty() || is_sockets(from) { return vec![]; }
        let pages: Vec<(String, String)> = self.side().0.into_iter().flat_map(|g| g.items).filter(|i| i.0 != "@access").map(|i| (i.0, i.1)).collect();
        if sort(from) == 2 {
            return pages.into_iter().map(|(page, name)| (format!("page/{page}"), name, page)).filter(|x| x.0 != from).collect();
        }
        let mut v = vec![];
        for (page, name) in pages {
            let own = self.catalog.of_page(&page);
            for b in self.layout.view(&format!("page/{page}"), &own) {
                if format!("block/{b}") == from || id.is_empty() || !self.block_shows(&b) { continue; }
                let block = self.called(&b, &self.catalog.blocks[&b].name.clone());
                v.push((format!("block/{b}"), if block == name { name.clone() } else { format!("{name}  ·  {block}") }, page.clone()));
            }
        }
        v
    }

    // ================================================================ the Elements panel
    /// Everything that can be put on a page and isn't on one: blocks, controls, new sockets and headings.
    fn elements_list(&mut self) -> Vec<El> {
        let used = self.in_use();
        let speakers = self.catalog.speakers.clone().unwrap_or_else(|| "@speakers".into());
        let shown: HashMap<String, String> = self.side().0.into_iter().flat_map(|g| g.items).map(|i| (i.0, i.1)).collect();
        let mut v = vec![];
        let inside = |id: &str, b: &Block| id.starts_with("@mixer/") && b.index.is_some() && (b.name == crate::mixer::HEARD || b.name == crate::mixer::RECORDED);
        let blocks: Vec<(String, String, String)> = self.catalog.blocks.iter().filter(|b| !used.contains(b.0) && !inside(b.0, b.1)).map(|(id, b)| (id.clone(), b.name.clone(), b.page.clone())).collect();
        for (id, name, page) in blocks {
            if !self.block_shows(&id) { continue; }
            let (group, icon) = if id.starts_with("@mixer/") { ("Mixer".to_string(), "TuneVertical") }
                else if page == speakers { ("Speakers".into(), "Speaker") } else if page == crate::mixer::PAGE { ("Mixer".into(), "TuneVertical") } else if page == "@effects" { ("Equalizer & effects".into(), "Equalizer") }
                else { (shown.get(&page).cloned().unwrap_or_else(|| self.page_name(&page)), "ViewDashboardOutline") };
            v.push(El { name: self.called(&id, &name), id, from: NEW_BLOCK, group, icon });
        }
        let controls: Vec<(String, String, String)> = self.catalog.controls.iter().filter(|c| !used.contains(c.0) && self.hub_has(&c.1.def)).map(|(id, c)| (id.clone(), c.name.clone(), c.page.clone())).collect();
        for (id, name, page) in controls { v.push(El { name: self.called(&id, &name), id, from: NEW_CONTROL, group: format!("Controls · {page}"), icon: "Tune" }); }
        // the Mixer's strips that were taken off, while they are there to put back
        for (list, all) in &self.edit.strips {
            let off = self.layout.lists.get(list).map_or(vec![], |l| l.off.clone());
            let row = if list.ends_with("recorded") { crate::mixer::RECORDED } else { crate::mixer::HEARD };
            for (id, name) in all.iter().filter(|x| off.contains(&x.0)) {
                v.push(El { name: self.called(id, name), id: id.clone(), from: NEW_STRIP, group: format!("Mixer · {row}"), icon: "TuneVertical" });
            }
        }
        // new sockets and headings: always there, as many as you like
        v.push(El { id: "heading:new".into(), name: "Heading".into(), from: NEW_SOCKET, group: "Sockets".into(), icon: "FormatTitle" });
        for (i, (name, _, out, kind, _)) in crate::ui::setup::COMMON.iter().enumerate() {
            let icon = match *kind { k if crate::jacks::is_digital(k) => "Square", "xlr" | "xlr4" | "mini-xlr" | "combo" => "Microphone", "post" | "clip" | "speakon" | "euro" => "SpeakerWireless", _ if *out => "AudioInputStereoMinijack", _ => "Microphone" };
            v.push(El { id: format!("new:{i}"), name: (*name).into(), from: NEW_SOCKET, group: "Sockets".into(), icon });
        }
        v
    }

    /// The panel on the right while editing: what can be added, grouped and searchable, to drag onto a page or add with +.
    pub fn elements(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        w::label(ui, "Elements", semi(17.0), p.text);
        w::caption(ui, &p, "Drag one onto the page, or press + to add it here. What you take off a page comes back to this list.");
        ui.add_space(6.0);
        ui.add(TextEdit::singleline(&mut self.edit.search).hint_text("Search").desired_width(ui.available_width()).margin(Margin::symmetric(10, 8)));
        ui.add_space(8.0);
        let q = self.edit.search.trim().to_lowercase();
        let all: Vec<El> = self.elements_list().into_iter().filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q) || e.group.to_lowercase().contains(&q)).collect();
        // the usual order of the pages first, then the device's own, the chip's, its controls and the sockets
        let rank = |g: &str| match g { "Speakers" => 0, "Recording" => 1, "Equalizer & effects" => 2, "Mixer" => 4, "Sockets" => 6, x if x.starts_with("Controls") => 5, _ => 3 };
        let mut groups: Vec<String> = all.iter().map(|e| e.group.clone()).collect();
        groups.dedup();
        groups.sort_by_key(|g| rank(g));
        groups.dedup();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if all.is_empty() { w::caption(ui, &p, if q.is_empty() { "Everything is on a page." } else { "Nothing found." }); }
            for g in groups {
                ui.add_space(8.0);
                w::overline(ui, &p, &g);
                ui.add_space(2.0);
                for e in all.iter().filter(|e| e.group == g) {
                    let (r, b) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click_and_drag());
                    let hot = b.hovered() || b.dragged();
                    ui.painter().rect(r, p.radius * 0.6, if hot { p.a.gamma_multiply(0.08) } else { p.card }, Stroke::new(1.0, if hot { p.a } else { p.text3.gamma_multiply(0.35) }), StrokeKind::Inside);
                    w::icon_at(ui.painter(), pos2(r.left() + 16.0, r.center().y), e.icon, 17.0, if hot { p.a } else { p.text2 });
                    let mut job = text::LayoutJob::simple_singleline(e.name.clone(), body(13.0), p.text);
                    job.wrap = text::TextWrapping::truncate_at_width(r.width() - 70.0);
                    let gl = ui.painter().layout_job(job);
                    ui.painter().galley(pos2(r.left() + 32.0, r.center().y - gl.size().y / 2.0), gl, p.text);
                    b.widget_info(|| WidgetInfo::labeled(Role::Button, true, &e.name));
                    if b.drag_started() { self.edit.drag = Some(Drag { id: e.id.clone(), from: e.from.into(), name: e.name.clone() }); }
                    let plus = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), Vec2::splat(25.0));
                    if small(ui, &p, plus, "Plus", &format!("Add {} to this page", e.name), b.id.with("+")) { self.add_here(e); }
                    b.on_hover_cursor(CursorIcon::Grab);
                    ui.add_space(3.0);
                }
            }
            ui.add_space(20.0);
        });
    }

    /// The + of an element: to the end of this page, a control into its first block that holds controls, a socket into its sockets.
    fn add_here(&mut self, e: &El) {
        let page = self.page.clone();
        match e.from {
            NEW_BLOCK => {
                if !self.side().0.into_iter().flat_map(|g| g.items).any(|i| i.0 == page) { self.toast("Open one of this device's pages first.", false); return; }
                let (key, own) = (format!("page/{page}"), self.catalog.of_page(&page));
                self.arrange(|l| l.put(&key, &own, &e.id, &At::End));
            }
            NEW_CONTROL => {
                let all: Vec<_> = self.places(&e.id, NEW_CONTROL).into_iter().filter(|x| x.2 == page).collect();
                let takes = |x: &str| x.strip_prefix("block/").is_some_and(|b| self.catalog.blocks.get(b).is_some_and(|b| !b.own.is_empty()));
                match all.iter().find(|x| takes(&x.0)).or(all.first()).cloned() {
                    Some((to, _, _)) => { let own = self.own_list(&to); self.bring(&to, &own, &e.id); }
                    None => self.toast("This page has no block for controls. Drag the control into a block instead.", false),
                }
            }
            NEW_STRIP => {
                let Some(list) = self.edit.strips.iter().find(|x| x.1.iter().any(|s| s.0 == e.id)).map(|x| x.0.clone()) else { return };
                let own = self.edit.own.get(&list).cloned().unwrap_or_default();
                self.arrange(|l| l.put(&list, &own, &e.id, &At::End));
            }
            _ => { let list = if page == crate::mixer::PAGE { SOCKETS_IN } else { SOCKETS }; self.new_socket(&e.id, list, &At::End); }
        }
    }

    /// A new heading, or a new socket in the device's hardware file, put into a sockets list.
    fn new_socket(&mut self, what: &str, list: &str, at: &At) {
        let own = self.edit.own.get(list).cloned().unwrap_or_default();
        if what == "heading:new" {
            let taken = |x: &String| self.layout.lists.get(list).is_some_and(|l| l.order.contains(x) || l.off.contains(x));
            let new = (1..).map(|n| format!("heading:my {n}")).find(|x| !taken(x)).unwrap();
            self.arrange(|l| l.put(list, &own, &new, at));
            self.change(&new, "New heading", "New heading", list);
            return;
        }
        let Some((name, color, out, kind, channel)) = what.strip_prefix("new:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| crate::ui::setup::COMMON.get(i)).copied() else { return };
        let Some(d) = self.dev.clone() else { return };
        let mut all = self.socket_defs(&d);
        let name = (1..).map(|n| if n == 1 { name.to_string() } else { format!("{name} {n}") }).find(|x| !all.iter().any(|s| s.name == *x)).unwrap();
        // the list says which way the sound goes, whatever the kind usually does
        let out = if list == SOCKETS_IN { false } else if list == SOCKETS { true } else { out };
        let digital = crate::jacks::is_digital(kind);
        all.push(crate::profile::SocketDef { name: name.clone(), color: color.into(), out, digital, kind: kind.into(), channel: channel.into(), ..Default::default() });
        self.arrange(|l| l.put(list, &own, &format!("socket:{name}"), at));
        self.set_sockets(all);
        self.toast(format!("{name} added to the device. The pencil on it changes it."), false);
    }

    // ================================================================ the layout as a file
    fn save_layout(&mut self) {
        let Some(d) = self.dev.clone() else { return };
        let device = d.profile.as_ref().filter(|p| !p.is_template()).map_or(d.key.clone(), |p| p.id.clone());
        let file = LayoutFile::new(&device, &d.title, &self.layout);
        let name = format!("{}.layout.json", crate::packs::clean(&d.title.replace(' ', "-"), "device"));
        self.spawn(move || rfd::FileDialog::new().set_title("Save the layout").set_file_name(name).add_filter("AudioDeck layout", &["json"]).save_file().map(|f| file.text().and_then(|t| std::fs::write(&f, t).map_err(|e| e.to_string()))), |a, r| match r {
            None => {}
            Some(Ok(())) => a.toast("Layout saved", false),
            Some(Err(e)) => a.toast(e, true),
        });
    }
    fn open_layout(&mut self) {
        let Some(key) = self.dev.as_ref().map(|d| d.key.clone()) else { return };
        self.spawn(|| rfd::FileDialog::new().set_title("Open a layout").add_filter("AudioDeck layout", &["json"]).pick_file().map(|f| std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| LayoutFile::read(&b))), move |a, r| match r {
            None => {}
            Some(Err(e)) => a.toast(e, true),
            Some(Ok(f)) => {
                // another device may have been picked while the window was open
                let Some(d) = a.dev.clone().filter(|d| d.key == key) else { return };
                let same = f.device == d.key || d.profile.as_ref().is_some_and(|p| p.id == f.device);
                let folded = a.layout.folded.clone();
                a.arrange(|l| *l = Layout { folded, ..f.layout });
                a.toast(if same { "Layout opened. Undo changes brings yours back.".to_string() } else { format!("This layout was made for {}. What {} doesn't have is left out.", f.title, d.title) }, false);
            }
        });
    }

    /// Above the page while editing.
    pub fn edit_bar(&mut self, ui: &mut Ui) {
        let p = self.pal.clone();
        let Some(d) = self.dev.clone() else { self.stop_edit(); return };
        Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.a)).corner_radius(p.radius).outer_margin(Margin { left: 44, right: 44, top: 16, bottom: 4 }).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width().min(1084.0));
            let (changed, usual) = (self.layout != self.edit.before, self.usual_layout());
            w::label(ui, &format!("Arranging {}", d.title), semi(15.0), p.text);
            w::caption(ui, &p, "Drag anything where you want it, also onto another page in the side panel. Pull a corner to change the size; the pencil has the name and the look. It is saved as you go, for this device.");
            ui.add_space(4.0);
            let mut hit = [false; 4];
            ui.horizontal_wrapped(|ui| {
                let all = [("Undo changes", "Undo", changed, ""), ("Original layout", "Restore", self.layout != usual, ""), ("Save layout…", "ContentSave", true, "A file with only how you arranged things. What the device can do is in its hardware file, under My devices."), ("Open layout…", "FolderZipOutline", true, "Use a layout file you saved or got from someone")];
                for (i, (text, icon, on, hint)) in all.into_iter().enumerate() {
                    let r = ui.add_enabled_ui(on, |ui| w::button(ui, &p, text, Some(icon), false)).inner;
                    hit[i] = r.clicked();
                    if !hint.is_empty() { r.on_hover_text(hint); }
                }
            });
            let [undo, reset, save, open] = hit;
            if save { self.save_layout(); }
            if open { self.open_layout(); }
            if undo { let b = self.edit.before.clone(); self.arrange(|l| *l = b); }
            if reset { let folded = self.layout.folded.clone(); self.arrange(|l| *l = Layout { folded, ..usual }); }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_control_can_be_arranged() {
        let d: PanelDef = serde_json::from_str(r#"{"title":"Out","sections":[
            {"style":"hero","title":"Main","controls":[{"type":"toggle","bind":"A"},{"type":"segmented","bind":"B"}]},
            {"title":"Main","controls":[{"type":"toggle","label":"C","bind":"C"},{"type":"toggle","label":"C again","bind":"C"},{"type":"text","text":"x"}]}]}"#).unwrap();
        let c = Catalog::build(&IndexMap::from([("out".to_string(), d)]));
        assert_eq!(c.of_page("out"), ["out/Main", "out/Main~2"]);
        assert_eq!(c.blocks["out/Main"].own, ["out/Main/B"]); // the main switch stays where it is
        assert_eq!(c.blocks["out/Main~2"].own, ["out/Main~2/C", "out/Main~2/C~2", "out/Main~2/#2"]);
        assert!(c.controls.iter().all(|(k, i)| *k == i.def.home && !i.name.is_empty()));
    }
}
