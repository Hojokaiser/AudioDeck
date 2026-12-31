#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code)] // Linux and Windows each use a different part of the shared modules

mod access;
#[cfg(target_os = "linux")]
mod alsa;
mod app;
mod cast;
mod cli;
mod components;
mod credit;
mod detect;
mod effects;
mod hid;
mod icons;
mod jacks;
mod layout;
mod learn;
mod mixer;
mod net;
#[cfg(target_os = "linux")]
mod outputs;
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

/// Starts a program that goes on by itself, and takes note when it ends: otherwise its entry stays in the system's list.
fn apart(mut c: std::process::Command) -> std::io::Result<()> { let mut p = c.spawn()?; std::thread::spawn(move || p.wait()); Ok(()) }

fn main() {
    // Large blocks (a picture being unpacked) go back to the system at once, instead of staying with the program.
    // SAFETY: sets one number of the C library
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024); }
    // A recording must never go over to another source when its own is missing or goes away: that could be the microphone.
    // SAFETY: nothing else runs yet
    #[cfg(target_os = "linux")]
    unsafe { std::env::set_var("PULSE_PROP", "node.dont-fallback=true node.dont-reconnect=true"); }
    // the one crypto library in here, for downloads and Chromecast alike
    #[allow(deprecated)] // as in cast: post-quantum key exchange is not needed here
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // a copy whose credit was changed says so and does nothing else; only started as a window it opens one
    if !credit::genuine() {
        console();
        std::process::exit(credit::changed(args.iter().all(|x| ["--device", "--page", "--skin", "--size"].contains(&x.as_str()) || !x.starts_with("--"))));
    }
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
    let lock = if a.screenshot.is_none() { tray::awake(); tray::ensure(); tray::window_lock() } else { None };
    // a second window leaves the network speakers to the first: they would get everything twice
    a.first = lock.is_some();
    if let Err(e) = window(a) {
        eprintln!("{e}");
        // The graphics card's driver doesn't work, as after an update without a restart: once more, drawn by the processor.
        #[cfg(target_os = "linux")]
        if std::env::var_os(PLAIN).is_none() {
            use std::os::unix::process::CommandExt;
            drop(lock);
            if let Ok(exe) = std::env::current_exe() {
                let e = std::process::Command::new(exe).args(std::env::args_os().skip(1)).env(PLAIN, "1").env("LIBGL_ALWAYS_SOFTWARE", "1").env("__GLX_VENDOR_LIBRARY_NAME", "mesa").exec();
                eprintln!("{e}");
            }
        }
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("AudioDeck").set_description(format!("The window couldn't be opened: {e}")).show();
        std::process::exit(1);
    }
}

/// Set when the window is drawn without the graphics card.
pub const PLAIN: &str = "AUDIODECK_PLAIN";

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
