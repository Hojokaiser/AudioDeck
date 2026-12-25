//! Pictures of themes and devices.

use eframe::egui::{self, TextureHandle};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    /// A style's art without its colour, to be painted in any other.
    pub fn grey(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        let key = path.to_string_lossy();
        // read only once: this is asked for every time the window is drawn
        let file = if self.built_in.contains_key(&*key) { vec![] } else { std::fs::read(path).ok()? };
        self.built_in(ctx, &key, &file, |i| for p in i.pixels_mut() { let v = p.0[0].max(p.0[1]).max(p.0[2]); p.0 = [v, v, v, p.0[3]]; })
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
