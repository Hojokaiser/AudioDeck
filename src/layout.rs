//! What the user arranged for one device: the order and names of the side panel, and what is on each page, where and how wide.
//!
//! Lists are named: "side" holds the groups, "side/<group>" their pages, "page/<page>" the blocks of a page, "block/<block>" the controls in it.
//! Only differences from the device's own order are kept, so parts that a newer profile adds still show up.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List { pub order: Vec<String>, #[serde(skip_serializing_if = "Vec::is_empty")] pub off: Vec<String> }

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub lists: BTreeMap<String, List>,
    /// "side/<group>", page, block or control → the user's name for it.
    pub names: BTreeMap<String, String>,
    /// "<page>|<block>" → sixths of the page's width.
    pub widths: BTreeMap<String, u8>,
    /// Block or control → its own look and size.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")] pub styles: BTreeMap<String, Style>,
    pub folded: Vec<String>,
}

/// How one thing is drawn, where it differs from what is around it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// "fader", "knob" or "slider".
    #[serde(skip_serializing_if = "Option::is_none")] pub look: Option<String>,
    /// Percent of the normal size.
    #[serde(skip_serializing_if = "Option::is_none")] pub size: Option<u16>,
}
impl Style {
    pub const LEAST: u16 = 60;
    pub const MOST: u16 = 200;
    pub fn scale(&self) -> Option<f32> { self.size.map(|s| s.clamp(Style::LEAST, Style::MOST) as f32 / 100.0) }
}

/// A layout in a file of its own, apart from what the hardware can do.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutFile { pub format: String, pub version: u32, #[serde(default)] pub device: String, #[serde(default)] pub title: String, pub layout: Layout }
const FORMAT: &str = "audiodeck-layout";
impl LayoutFile {
    pub fn new(device: &str, title: &str, l: &Layout) -> LayoutFile { LayoutFile { format: FORMAT.into(), version: 1, device: device.into(), title: title.into(), layout: Layout { folded: vec![], ..l.clone() } } }
    pub fn text(&self) -> Result<String, String> { serde_json::to_string_pretty(self).map_err(|e| e.to_string()) }
    pub fn read(bytes: &[u8]) -> Result<LayoutFile, String> {
        if bytes.starts_with(b"PK") { return Err("This is a hardware file. Install it under My devices.".into()); }
        let f: LayoutFile = serde_json::from_slice(bytes).ok().filter(|f: &LayoutFile| f.format == FORMAT).ok_or("This isn't an AudioDeck layout file.")?;
        if f.version > 1 { return Err("This layout was made with a newer AudioDeck. Update AudioDeck to use it.".into()); }
        Ok(f)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum At { Before(String), After(String), End }

impl Layout {
    /// What is in a list now. New parts come after the one they follow in the device's own order.
    pub fn view(&self, list: &str, own: &[String]) -> Vec<String> {
        let Some(l) = self.lists.get(list) else { return own.to_vec() };
        let mut v = l.order.clone();
        for (i, d) in own.iter().enumerate() {
            if v.contains(d) || l.off.contains(d) { continue; }
            let at = own[..i].iter().rev().find_map(|b| v.iter().position(|x| x == b)).map_or(0, |x| x + 1);
            v.insert(at, d.clone());
        }
        v
    }
    pub fn put(&mut self, list: &str, own: &[String], id: &str, at: &At) {
        if matches!(at, At::Before(x) | At::After(x) if x == id) { return; }
        let mut v = self.view(list, own);
        v.retain(|x| x != id);
        let find = |x: &String| v.iter().position(|y| y == x);
        let n = match at { At::Before(x) => find(x), At::After(x) => find(x).map(|n| n + 1), At::End => None }.unwrap_or(v.len());
        v.insert(n, id.into());
        let l = self.lists.entry(list.into()).or_default();
        l.off.retain(|x| x != id);
        l.order = v;
    }
    pub fn take(&mut self, list: &str, own: &[String], id: &str) {
        let mut v = self.view(list, own);
        v.retain(|x| x != id);
        let l = self.lists.entry(list.into()).or_default();
        l.order = v;
        if own.iter().any(|x| x == id) && !l.off.iter().any(|x| x == id) { l.off.push(id.into()); }
    }
    pub fn style(&self, id: &str) -> Style { self.styles.get(id).cloned().unwrap_or_default() }
    pub fn set_style(&mut self, id: &str, s: Style) { if s == Style::default() { self.styles.remove(id); } else { self.styles.insert(id.into(), s); } }
    /// From one list to the end of another.
    pub fn hand_over(&mut self, from: (&str, &[String]), to: (&str, &[String]), id: &str) { if from.0 != to.0 { self.take(from.0, from.1, id); self.put(to.0, to.1, id, &At::End); } }
    pub fn name(&self, id: &str) -> Option<&str> { self.names.get(id).map(String::as_str) }
    pub fn width(&self, page: &str, block: &str) -> u8 { self.widths.get(&format!("{page}|{block}")).copied().filter(|w| (1..=6).contains(w)).unwrap_or(6) }
    pub fn set_width(&mut self, page: &str, block: &str, w: u8) { let k = format!("{page}|{block}"); if w == 6 { self.widths.remove(&k); } else { self.widths.insert(k, w); } }
}

/// Blocks next to each other until a row is full. `room` is how wide the page is, `gap` the space between blocks, `least` how narrow one may get.
pub fn rows(widths: &[u8], room: f32, gap: f32, least: f32) -> Vec<Vec<(usize, f32)>> {
    let mut out: Vec<Vec<(usize, f32)>> = vec![];
    let mut left = 0.0;
    for (i, w) in widths.iter().enumerate() {
        // widths include one gap, so that three thirds fill exactly a row
        let mut size = (room + gap) * *w as f32 / 6.0 - gap;
        if size < least { size = if (room - gap) / 2.0 >= least { (room - gap) / 2.0 } else { room }; }
        if out.is_empty() || size > left + 0.5 { out.push(vec![]); left = room; }
        out.last_mut().unwrap().push((i, size));
        left -= size + gap;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(x: &[&str]) -> Vec<String> { x.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn a_layout_file_is_only_a_layout() {
        let mut l = Layout { folded: v(&["Sound"]), ..Default::default() };
        l.set_style("a", Style { look: Some("knob".into()), size: Some(150) });
        l.set_style("b", Style::default());
        l.hand_over(("block/x", &v(&["a", "b"])), ("block/@effects/mic", &[]), "a");
        let f = LayoutFile::read(LayoutFile::new("Brand/Model", "Model", &l).text().unwrap().as_bytes()).unwrap();
        assert_eq!(f.device, "Brand/Model");
        assert!(f.layout.folded.is_empty() && f.layout.styles.len() == 1);
        assert_eq!(f.layout.style("a").scale(), Some(1.5));
        assert_eq!(f.layout.view("block/@effects/mic", &[]), v(&["a"]));
        assert_eq!(f.layout.view("block/x", &v(&["a", "b"])), v(&["b"]));
        assert!(LayoutFile::read(b"{\"title\":\"x\"}").is_err());
        assert!(LayoutFile::read(b"PK\x03\x04").unwrap_err().contains("hardware"));
        assert_eq!(Style { size: Some(9000), ..Default::default() }.scale(), Some(2.0));
    }
    #[test]
    fn moving_and_removing() {
        let own = v(&["a", "b", "c"]);
        let mut l = Layout::default();
        assert_eq!(l.view("x", &own), own);
        l.put("x", &own, "c", &At::Before("a".into()));
        assert_eq!(l.view("x", &own), v(&["c", "a", "b"]));
        l.put("x", &own, "c", &At::After("a".into()));
        assert_eq!(l.view("x", &own), v(&["a", "c", "b"]));
        l.put("x", &own, "c", &At::After("c".into()));
        l.take("x", &own, "a");
        assert_eq!(l.view("x", &own), v(&["c", "b"]));
        l.put("x", &own, "z", &At::End);
        assert_eq!(l.view("x", &own), v(&["c", "b", "z"]));
        l.put("x", &own, "a", &At::Before("z".into()));
        assert_eq!(l.view("x", &own), v(&["c", "b", "a", "z"]));
        // what isn't there any more needs no reminder
        l.take("x", &own, "z");
        assert!(l.lists["x"].off.is_empty());
    }
    #[test]
    fn new_parts_show_up_in_their_place() {
        let mut l = Layout::default();
        l.put("x", &v(&["a", "b"]), "b", &At::Before("a".into()));
        assert_eq!(l.view("x", &v(&["first", "a", "new", "b"])), v(&["first", "b", "a", "new"]));
    }
    #[test]
    fn blocks_fill_rows() {
        let r = |w: &[u8], room| rows(w, room, 16.0, 340.0).iter().map(|r| r.iter().map(|x| x.0).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(r(&[6, 3, 3, 6], 1000.0), [vec![0], vec![1, 2], vec![3]]);
        assert_eq!(r(&[2, 2, 2], 1120.0), [vec![0, 1, 2]]);
        assert_eq!(r(&[4, 2, 3], 1120.0), [vec![0, 1], vec![2]]);
        // a small window: thirds become halves, then everything is full width
        assert_eq!(r(&[2, 2, 2], 900.0), [vec![0, 1], vec![2]]);
        assert_eq!(r(&[3, 3], 600.0), [vec![0], vec![1]]);
        assert_eq!(rows(&[3], 600.0, 16.0, 340.0)[0][0].1, 600.0);
    }
}
