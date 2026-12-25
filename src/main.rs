#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)] // Linux and Windows each use a different part of the shared modules

mod access;
#[cfg(target_os = "linux")]
mod alsa;
mod app;
mod cast;
mod cli;
mod components;
mod detect;
mod effects;
mod hid;
mod icons;
mod jacks;
mod layout;
mod learn;
mod mixer;
mod net;
mod picture;
#[cfg(target_os = "linux")]
mod routes;
mod session;
mod speakers;
mod system;
mod tray;
mod ui;

use components::profiles::{packs, profile, template};
use session::Val;

fn main() {
    // the one crypto library in here, for downloads and Chromecast alike
    #[allow(deprecated)] // as in cast: post-quantum key exchange is not needed here
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut a = app::Args::default();
    let mut it = args.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--device" => a.device = it.next().cloned(),
            "--skin" => a.skin = it.next().cloned(),
            "--page" => a.page = it.next().cloned(),
            "--size" => a.size = it.next().and_then(|s| s.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])),
            "--screenshot" => a.screenshot = it.next().map(Into::into),
            // shown on screen only, never written to the device
            "--preview" => a.preview = it.next().map(String::as_str).unwrap_or("").split(',').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().parse().map_or_else(|_| Val::Text(v.trim().into()), Val::Num))).collect(),
            _ => {
                console();
                let i = args.iter().position(|y| y == x).unwrap();
                let mut rest = args[i..].to_vec();
                if let Some(d) = &a.device { rest.extend(["--device".into(), d.clone()]); }
                std::process::exit(cli::run(&rest).unwrap_or_else(|e| { println!("error: {e}"); 2 }));
            }
        }
    }
    // the Store app's startup task starts AudioDeck without arguments: then only the tray icon
    #[cfg(windows)]
    if crate::tray::started_by_windows() { std::process::exit(crate::tray::background()); }
    let _window = if a.screenshot.is_none() { tray::ensure(); tray::window_lock() } else { None };
    if let Err(e) = window(a) {
        eprintln!("{e}");
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("AudioDeck").set_description(format!("The window couldn't be opened: {e}")).show();
        std::process::exit(1);
    }
}

fn window(args: app::Args) -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_app_id("org.audiodeck.AudioDeck").with_title("AudioDeck").with_icon(icon).with_inner_size(args.size.unwrap_or([1280.0, 880.0])).with_min_inner_size([900.0, 600.0]),
        centered: true, ..Default::default()
    };
    eframe::run_native("AudioDeck", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, args)))))
}

/// A windowed program has no console of its own: use the one it was started from.
fn console() {
    #[cfg(windows)]
    unsafe { let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS); }
}

/// The newest glibc has a new version of this one function, and using it would lock out every Linux from before 2026.
/// Ours goes through the double-precision one, which all of them have.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[unsafe(no_mangle)]
pub extern "C" fn atan2f(y: f32, x: f32) -> f32 { f64::atan2(y as f64, x as f64) as f32 }
