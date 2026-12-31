//! Who made AudioDeck: credit/credit.txt. Its first line is a seal (RSA-4096 with SHA-512) over all the rest, which only the
//! maker's private key can make; this program only has the public half. The web page and the coffee link come from there too.
use eframe::egui::{self, *};
use serde::Deserialize;
use std::sync::OnceLock;

// build.rs puts them there, empty if they are missing
const FILE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/credit.txt"));
const KEY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/credit.key"));

#[derive(Default, Deserialize)]
pub struct Credit {
    pub app: String, pub maker: String, pub words: Vec<String>,
    /// AudioDeck's web page; its sections are `coffee` and `get`.
    pub page: String,
    pub coffee: String,
    /// The QR code of the page's section `coffee`: one number per row, the highest bit on the left.
    pub qr: String,
}

static CREDIT: OnceLock<Option<Credit>> = OnceLock::new();
/// Whether the credit is as its maker sealed it. The app only starts with a true seal.
pub fn genuine() -> bool { CREDIT.get_or_init(|| read(FILE, KEY)).is_some() }
pub fn credit() -> &'static Credit { CREDIT.get_or_init(|| read(FILE, KEY)).as_ref().expect("a sealed credit") }

fn read(file: &[u8], key: &[u8]) -> Option<Credit> {
    let rest = file.strip_prefix(b"// ")?;
    let (seal, body) = (rest.get(..1024)?, rest.get(1024..)?.strip_prefix(b"\n")?);
    let (seal, key) = (unhex(seal)?, unhex(key.trim_ascii())?);
    if key.len() != 512 { return None; }
    ring::signature::RsaPublicKeyComponents { n: &key[..], e: &[1, 0, 1][..] }.verify(&ring::signature::RSA_PKCS1_2048_8192_SHA512, body, &seal).ok()?;
    serde_json::from_slice(body).ok()
}
fn unhex(s: &[u8]) -> Option<Vec<u8>> {
    s.chunks(2).map(|x| u8::from_str_radix(std::str::from_utf8(x).ok().filter(|x| x.len() == 2)?, 16).ok()).collect()
}

const TITLE: &str = "This copy was changed";
const WHY: &str = "The file that says who made this app is damaged or was changed, so the app does not start. Your settings are safe.";
const REAL: &str = "https://hojokaiser.github.io/AudioDeck/";

/// What a changed copy shows instead of the app.
pub fn changed(window: bool) -> i32 {
    eprintln!("{TITLE}. {WHY} The real AudioDeck is free, for everyone: {REAL}");
    if window {
        let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_app_id("org.audiodeck.AudioDeck").with_title(TITLE).with_inner_size([520.0, 250.0]).with_resizable(false), centered: true, ..Default::default() };
        let _ = eframe::run_native("AudioDeck", options, Box::new(|cc| { crate::ui::theme::install_fonts(&cc.egui_ctx); Ok(Box::new(Changed)) }));
    }
    1
}
struct Changed;
impl eframe::App for Changed {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        Frame::central_panel(ui.style()).inner_margin(28.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading(TITLE);
            ui.add_space(10.0);
            ui.label(WHY);
            ui.add_space(10.0);
            ui.label("The real AudioDeck is free, for everyone:");
            ui.hyperlink(REAL);
            ui.set_min_height(ui.available_height());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_sealed_credit_counts() {
        let c = read(FILE, KEY).expect("credit/credit.txt is not sealed");
        assert_eq!((c.app.as_str(), c.maker.as_str(), c.page.as_str()), ("AudioDeck", "Hojokaiser", REAL));
        assert_eq!(c.qr.split(' ').count(), 29);
        // one changed letter anywhere, in the seal or in the text
        for i in (0..FILE.len()).step_by(37).chain([FILE.len() - 3]) {
            let mut f = FILE.to_vec();
            f[i] ^= 1;
            assert!(read(&f, KEY).is_none(), "byte {i}");
        }
        assert!(read(b"", KEY).is_none() && read(FILE, b"").is_none() && read(&FILE[..FILE.len() - 1], KEY).is_none());
    }
}
