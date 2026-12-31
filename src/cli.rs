//! Command line tools for profile authors and scripts.

use crate::detect::{self, Device};
use crate::profile::{self, Library};
use crate::session::{HidLink, Val};
use crate::{learn, packs, system, template};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const HELP: &str = "AudioDeck: one control panel for every sound card

  audiodeck                              open the window
  audiodeck --device <name> --page <id> --skin <id>
  audiodeck --scan                       list sound devices and the profile each one uses
  audiodeck --list [device]              every setting of a device with its current value
  audiodeck --get <name>…                read settings (add --device to choose the device)
  audiodeck --set <name>=<value>…        change settings
  audiodeck --verify                     read every setting, write it back unchanged, read again
  audiodeck --validate [folder]          check device profiles
  audiodeck --library                    list the shared profiles
  audiodeck --install <name or file.zip> download a shared profile, or install a file
  audiodeck --make-index <root> <out>    build zips and index.json from a profiles folder
  audiodeck --make-components <out>      add the updates for the equalizer, themes and other parts to it
  audiodeck --update                     get newer parts from the library
  audiodeck --check-capture <file> [id]  which profile setting each packet of a decoded recording belongs to
  audiodeck --learn <file.pcap> <vid> <pid> [from to]";

fn devices(lib: &Library) -> Vec<Device> {
    let cards = system::snapshot().map(|s| s.cards).unwrap_or_default();
    #[cfg(target_os = "linux")]
    { let mut v = detect::scan(lib); v.extend(detect::from_cards(&cards)); v }
    #[cfg(windows)]
    { detect::scan_from(lib, &cards) }
}

/// The settings of one device, from its profile and its driver.
struct Target { d: Device, defs: indexmap::IndexMap<String, profile::ValueDef>, hid: Option<HidLink>, #[cfg(target_os = "linux")] alsa: Option<crate::alsa::Alsa> }
impl Target {
    fn open(d: Device) -> Result<Target, String> {
        let p = d.profile.clone();
        let mut defs = p.as_ref().filter(|p| !p.is_template()).map(|p| p.values.clone()).unwrap_or_default();
        let hid = match (&p, &d.hid) { (Some(p), Some(h)) if p.uses("hid") => Some(HidLink::open(p, &h.address)?), _ => None };
        #[cfg(target_os = "linux")]
        {
            let alsa = d.alsa_card.and_then(|c| crate::alsa::Alsa::open(c).ok());
            for c in alsa.iter().flat_map(|a| a.controls()) {
                defs.insert(if c.index > 0 { format!("{}#{}", c.name, c.index) } else { c.name.clone() }, profile::ValueDef { kind: c.kind.into(), control: Some(c.name), index: c.index, ..Default::default() });
            }
            Ok(Target { d, defs, hid, alsa })
        }
        #[cfg(windows)]
        { let _ = &mut defs; Ok(Target { d, defs, hid }) }
    }
    fn read(&self, n: &str) -> Result<Option<Val>, String> {
        let v = &self.defs[n];
        #[cfg(target_os = "linux")]
        if let Some(c) = &v.control { return Ok(self.alsa.as_ref().and_then(|a| a.read(c, v.index)).map(|x| x.0)); }
        match &self.hid { Some(h) if v.get.is_some() => h.read(v), _ => Ok(None) }
    }
    fn write(&self, n: &str, x: &Val) -> Result<(), String> {
        let v = &self.defs[n];
        #[cfg(target_os = "linux")]
        if let Some(c) = &v.control { return self.alsa.as_ref().ok_or("no mixer")?.write(c, v.index, x); }
        self.hid.as_ref().ok_or("This setting can't be changed here")?.write(v, x)
    }
}

fn pick(lib: &Library, want: Option<&str>) -> Result<Target, String> {
    let list = devices(lib);
    let d = match want {
        Some(w) => list.into_iter().find(|d| d.key.eq_ignore_ascii_case(w) || d.title.to_lowercase().contains(&w.to_lowercase())).ok_or(format!("no device called \"{w}\" (see --scan)"))?,
        None => { let i = list.iter().position(|d| d.hid.is_some() && d.profile.is_some()).unwrap_or(0); list.into_iter().nth(i).ok_or("no sound device found")? }
    };
    println!("{}", d.title);
    Target::open(d)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    let lib = Library::load(profile::bundled_root());
    let dev = rest.iter().position(|a| *a == "--device").and_then(|i| rest.get(i + 1).copied());
    let names: Vec<&str> = { let mut v = rest.clone(); if let Some(i) = v.iter().position(|a| *a == "--device") { v.drain(i..(i + 2).min(v.len())); } v };
    let mut rc = 0;
    match args[0].as_str() {
        "--help" | "-h" => println!("{HELP}"),
        #[cfg(target_os = "linux")]
        "--effects" => return Ok(crate::effects::helper()),
        "--tray" => return Ok(crate::tray::run()),
        "--background" => return Ok(crate::tray::background()),
        "--version" => println!("AudioDeck {}", env!("AUDIODECK_VERSION")),
        "--scan" => { for d in devices(&lib) { println!("{:44} {:34} {}", d.title, d.key, d.profile.map_or("-".into(), |p| p.id.clone())); }
            // what the driver offers beside volume and mute, to see why something is or isn't in the Mixer
            for e in system::snapshot().map(|s| s.endpoints).unwrap_or_default() { for c in &e.controls { println!("    {}: {} [{}]{}", e.name, c.name, c.id, c.input.as_ref().map_or(String::new(), |i| format!(" plays {i} through"))); } }
        },
        "--list" => { let t = pick(&lib, dev.or(names.first().copied()))?; for n in t.defs.keys() { println!("{n:44} {}", t.read(n)?.map_or("-".into(), |v| v.text())); } }
        "--get" | "--set" => {
            let t = pick(&lib, dev)?;
            for a in names {
                let (n, v) = a.split_once('=').map_or((a, None), |x| (x.0, Some(x.1)));
                let Some(def) = t.defs.get(n) else { println!("error: no setting \"{n}\""); rc = 1; continue };
                if let Some(v) = v.filter(|_| args[0] == "--set") {
                    let x = match def.kind.as_str() { "bool" => Val::Bool(matches!(v, "1" | "true" | "on")), "enum" => Val::Text(v.into()), _ => Val::Num(v.parse().map_err(|_| format!("{v} isn't a number"))?) };
                    t.write(n, &x)?;
                    std::thread::sleep(Duration::from_millis(250));
                }
                println!("{n} = {}", t.read(n)?.map_or("(the device doesn't report it)".into(), |v| v.text()));
            }
        }
        "--verify" => {
            let t = pick(&lib, dev)?;
            let (mut ok, mut bad, mut skip) = (0, 0, 0);
            for n in t.defs.keys() {
                let Some(before) = t.read(n)? else { skip += 1; println!("skip  {n}"); continue };
                if let Err(e) = t.write(n, &before) { bad += 1; println!("FAIL  {n}: {e}"); continue; }
                std::thread::sleep(Duration::from_millis(60));
                let after = t.read(n)?;
                let same = after.as_ref().is_some_and(|a| a.same(&before));
                if same { ok += 1 } else { bad += 1 }
                println!("{}  {n}: {} -> {}", if same { "ok  " } else { "FAIL" }, before.text(), after.map_or("no reply".into(), |a| a.text()));
            }
            println!("\n{}: {ok} ok, {bad} failed, {skip} skipped", t.d.title);
            rc = (bad > 0) as i32;
        }
        "--validate" => {
            let (lib, under) = match rest.first() {
                None => (lib, PathBuf::new()),
                Some(f) => {
                    let full = Path::new(f).canonicalize().map_err(|e| format!("{f}: {e}"))?;
                    let root = full.ancestors().find(|a| a.file_name().is_some_and(|n| n == "devices")).and_then(Path::parent).map(Path::to_path_buf);
                    (root.map_or(lib, Library::only), full)
                }
            };
            for e in &lib.errors { println!("error: {e}"); rc = 1; }
            let list: Vec<_> = lib.profiles.iter().filter(|p| p.folder.canonicalize().is_ok_and(|f| f.starts_with(&under))).collect();
            if list.is_empty() { return Err("no device.json there".into()); }
            for p in list {
                let v = profile::validate(p, |i| crate::icons::glyph(i).is_some());
                let bad = v.iter().any(|x| x.starts_with("error"));
                println!("{}  {}", if bad { "FAIL" } else if v.is_empty() { "ok  " } else { "warn" }, p.id);
                for x in v { println!("      {x}"); }
                if bad { rc = 1; }
            }
        }
        "--library" => for x in packs::fetch_index(&packs::library())?.packs { println!("{:34} {:10} {}", x.id, x.version, x.title); },
        "--install" if !rest.is_empty() => {
            let id = if Path::new(rest[0]).is_file() { packs::install_zip(&std::fs::read(rest[0]).map_err(|e| e.to_string())?, None)? } else {
                let index = packs::fetch_index(&packs::library())?;
                packs::install(index.packs.iter().find(|x| x.id.eq_ignore_ascii_case(rest[0])).ok_or(format!("the library has no \"{}\" (see --library)", rest[0]))?, &packs::library())?
            };
            println!("Installed {id}");
        }
        "--make-index" if rest.len() >= 2 => { let i = packs::make_index(Path::new(rest[0]), Path::new(rest[1]), rest.get(2).map(|s| s.to_string()))?; println!("{} packs written to {}", i.packs.len(), rest[1]); }
        "--make-components" if !rest.is_empty() => for o in crate::components::make_packs(Path::new(rest[0]))? { println!("{:34} {}", o.id, o.version); },
        "--update" => {
            let v = crate::components::update(&packs::library(), None)?;
            println!("{}", if v.is_empty() { "Everything is up to date".into() } else { v.join("\n") });
            for c in &crate::components::ALL { let (v, new) = c.version(); println!("{:34} {v}{}", c.name, if new { " (updated)" } else { "" }); }
        }
        "--learn" if rest.len() >= 3 => {
            let b = std::fs::read(rest[0]).map_err(|e| e.to_string())?;
            let all = learn::read_pcap(&b, rest[1], rest[2])?;
            let t0 = if b.len() >= 32 { u32::from_le_bytes(b[24..28].try_into().unwrap()) as f64 } else { 0.0 };
            let at = |i: usize, d: f64| rest.get(i).and_then(|s| s.parse::<f64>().ok()).map_or(d, |s| t0 + s);
            let (from, to) = (at(3, f64::MIN), at(4, f64::MAX));
            let window: Vec<_> = all.iter().filter(|p| p.time >= from && p.time <= to).cloned().collect();
            println!("{} reports in the recording, {} in the window", all.len(), window.len());
            for l in learn::infer(&window, None) { match l.problem { Some(e) => { println!("Not learned: {e}"); rc = 1; } None => println!("{} ({} values)\n  {}", l.describe(), l.changes, l.send.join("\n  ")) } }
        }
        "--check-capture" if !rest.is_empty() => {
            let id = rest.get(1).copied().unwrap_or("Creative Labs/Sound Blaster X7");
            let p = lib.get(id).ok_or(format!("no profile {id}"))?;
            let unknown = check_capture(p, &std::fs::read_to_string(rest[0]).map_err(|e| e.to_string())?);
            println!("\n{unknown} packets not known to {id}");
        }
        x => { println!("Unknown or incomplete option {x}\n\n{HELP}"); rc = 2; }
    }
    Ok(rc)
}

/// Reads "PC->X7 ctrl RAW 23 23 …" lines (with "=== step" headers) and names the setting behind each packet.
fn check_capture(p: &profile::Profile, text: &str) -> usize {
    let identify = |d: &[u8]| -> Option<String> {
        for (n, v) in &p.values {
            let args: template::Args = v.args.iter().map(|(k, v)| (k.clone(), *v)).collect();
            for (cmd, verb) in [(&v.set, "set "), (&v.get, "read")] {
                for t in cmd.as_ref().and_then(|c| p.commands.get(c)).iter().flat_map(|c| &c.send) {
                    if verb == "set " && template::field_names(t).is_empty() { continue; }
                    if let Some(x) = template::find(t, d, &args, true) { return Some(format!("{verb} {n}{}", x.map_or(String::new(), |x| format!(" = {}", (x * 1000.0).round() / 1000.0)))); }
                }
            }
        }
        p.commands.iter().find(|(_, c)| c.send.iter().any(|t| template::field_names(t).is_empty() && template::find(t, d, &Default::default(), true).is_some())).map(|(n, _)| format!("part of {n}"))
    };
    let (mut unknown, mut last) = (0, String::new());
    for l in text.lines() {
        if l.starts_with("=== ") { println!("{l}"); last.clear(); continue; }
        let Some((_, r)) = l.split_once("PC->").and_then(|x| x.1.split_once("ctrl")) else { continue };
        let Some(d) = r.split_whitespace().filter(|t| !["RAW", "RA", "W"].contains(t)).flat_map(|t| (0..t.len() / 2).map(|i| t.get(i * 2..i * 2 + 2))).map(|b| b.and_then(|b| u8::from_str_radix(b, 16).ok())).collect::<Option<Vec<u8>>>() else { continue };
        if d.iter().all(|b| *b == 0) { continue; }
        let t = identify(&d).unwrap_or_else(|| { unknown += 1; format!("??   {}", template::hex(&d[..d.iter().rposition(|b| *b != 0).unwrap_or(0) + 1])) });
        if t != last { println!("    {t}"); last = t; }
    }
    unknown
}
