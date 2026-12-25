//! The typeface and the icons.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

pub fn body(s: f32) -> FontId { FontId::new(s, FontFamily::Proportional) }
pub fn semi(s: f32) -> FontId { FontId::new(s, FontFamily::Name("semi".into())) }
pub fn bold(s: f32) -> FontId { FontId::new(s, FontFamily::Name("bold".into())) }
pub fn icon_font(s: f32) -> FontId { FontId::new(s, FontFamily::Name("mdi".into())) }

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    for (n, d) in [("inter", crate::packed!("Inter-Regular.ttf")), ("semi", crate::packed!("Inter-SemiBold.ttf")), ("bold", crate::packed!("Inter-Bold.ttf")), ("mdi", crate::packed!("mdi.ttf"))] {
        f.font_data.insert(n.into(), Arc::new(FontData::from_owned(d)));
    }
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (fam, n) in [(FontFamily::Proportional, "inter"), (FontFamily::Name("semi".into()), "semi"), (FontFamily::Name("bold".into()), "bold"), (FontFamily::Name("mdi".into()), "mdi")] {
        f.families.insert(fam, std::iter::once(n.to_string()).chain(fallback.iter().cloned()).collect());
    }
    ctx.set_fonts(f);
}
