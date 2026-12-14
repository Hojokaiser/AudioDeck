//! Equalizer and clean-up effects for any card, also those without effects of their own.
//! Linux: a PipeWire filter placed in front of the card (WirePlumber "smart filter", so the card stays the
//! default device and keeps its own volume). Windows: Equalizer APO, if it is installed.

use crate::system::{Dir, Endpoint};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write;

pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Chain {
    pub on: bool,
    pub bands: [f32; 10],
    /// Extra bass and clarity in dB (0 = off).
    pub bass: f32,
    pub treble: f32,
    pub preamp: f32,
    /// Microphones: cut rumble below this frequency (0 = off).
    pub low_cut: f32,
    /// Microphones: silence anything below this level in dB (-90 = off).
    pub gate: f32,
}
impl Default for Chain { fn default() -> Self { Chain { on: false, bands: [0.0; 10], bass: 0.0, treble: 0.0, preamp: 0.0, low_cut: 0.0, gate: -90.0 } } }

impl Chain {
    /// Lower the signal by the largest boost, so effects can't distort.
    pub fn headroom(&self) -> f32 {
        let eq = self.bands.iter().copied().fold(0.0, f32::max);
        -(eq + self.bass.max(0.0).max(self.treble.max(0.0)))
    }
    fn gain(&self) -> f32 { self.preamp + self.headroom() }
}

/// Chains by endpoint (see `key`).
pub type Chains = BTreeMap<String, Chain>;

/// The speaker mode is the last part of a PipeWire name ("….analog-stereo"); effects belong to the card, so leave it out.
pub fn key(e: &Endpoint) -> String {
    let base = if e.id.starts_with("alsa_") { e.id.rsplit_once('.').map_or(&*e.id, |x| x.0) } else { &e.id };
    base.to_string()
}

pub const PRESETS: &[(&str, [f32; 10])] = &[
    ("Flat", [0.0; 10]),
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 3.0, 4.5, 5.5]),
    ("Loudness", [5.0, 4.0, 1.5, 0.0, -1.0, -1.0, 0.0, 1.5, 3.5, 4.0]),
    ("Rock", [4.5, 3.5, 2.0, 0.0, -1.0, -0.5, 1.0, 2.5, 3.5, 3.5]),
    ("Electronic", [5.0, 4.5, 2.0, 0.0, -2.0, 1.0, 0.0, 1.5, 4.0, 4.5]),
    ("Jazz", [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.0, 2.5, 3.0]),
    ("Classical", [3.0, 2.5, 1.5, 1.0, -0.5, -0.5, 0.0, 1.5, 2.5, 3.0]),
    ("Voices", [-3.0, -2.5, -1.0, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.5]),
    ("Footsteps", [-4.0, -3.0, -1.0, 0.0, 1.0, 3.0, 5.0, 5.5, 4.0, 1.0]),
    ("Late night", [-4.0, -3.0, -1.0, 0.5, 2.0, 2.5, 2.0, 1.0, 0.0, -1.0]),
];

fn slug(key: &str) -> String { key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect() }
fn lin(db: f32) -> f32 { 10f32.powf(db / 20.0) }

/// Filter controls by "node:Control" name.
fn controls(c: &Chain, dir: Dir) -> Vec<(String, f32)> {
    let mut v = vec![("pre:Mult".to_string(), lin(c.gain()))];
    if dir == Dir::In {
        v.push(("cut:Freq".into(), if c.low_cut > 0.0 { c.low_cut } else { 5.0 }));
        let open = if c.gate > -90.0 { lin(c.gate) } else { 0.0 };
        v.push(("gate:Open Threshold".into(), open));
        v.push(("gate:Close Threshold".into(), open * 0.7));
    }
    v.push(("bass:Gain".into(), c.bass));
    for (i, g) in c.bands.iter().enumerate() { v.push((format!("eq{i}:Gain"), *g)); }
    v.push(("treble:Gain".into(), c.treble));
    v
}

/// The filter graph is written for one channel; PipeWire repeats it for every channel of the card, so 5.1 works too.
fn pipewire_module(e: &Endpoint, c: &Chain) -> String {
    let name = slug(&key(e));
    let ctl = controls(c, e.dir);
    let get = |k: &str| ctl.iter().find(|x| x.0 == k).map_or(0.0, |x| x.1);
    let mut nodes = vec![format!("{{ type = builtin name = pre label = linear control = {{ \"Mult\" = {:.6} \"Add\" = 0.0 }} }}", get("pre:Mult"))];
    if e.dir == Dir::In {
        nodes.push(format!("{{ type = builtin name = cut label = bq_highpass control = {{ \"Freq\" = {:.1} \"Q\" = 0.707 }} }}", get("cut:Freq")));
        nodes.push(format!("{{ type = builtin name = gate label = noisegate control = {{ \"Open Threshold\" = {:.6} \"Close Threshold\" = {:.6} \"Attack (s)\" = 0.005 \"Hold (s)\" = 0.15 \"Release (s)\" = 0.1 }} }}",
            get("gate:Open Threshold"), get("gate:Close Threshold")));
    }
    nodes.push(format!("{{ type = builtin name = bass label = bq_lowshelf control = {{ \"Freq\" = 110.0 \"Q\" = 0.707 \"Gain\" = {:.2} }} }}", c.bass));
    for (i, f) in BANDS.iter().enumerate() { nodes.push(format!("{{ type = builtin name = eq{i} label = bq_peaking control = {{ \"Freq\" = {f:.1} \"Q\" = 1.41 \"Gain\" = {:.2} }} }}", c.bands[i])); }
    nodes.push(format!("{{ type = builtin name = treble label = bq_highshelf control = {{ \"Freq\" = 6000.0 \"Q\" = 0.707 \"Gain\" = {:.2} }} }}", c.treble));
    let names: Vec<&str> = nodes.iter().filter_map(|n| n.split("name = ").nth(1)?.split(' ').next()).collect();
    let links: String = names.windows(2).map(|w| format!("          {{ output = \"{}:Out\" input = \"{}:In\" }}\n", w[0], w[1])).collect();
    let layout = if e.layout.trim().is_empty() { match e.channels.len() { 1 => "[ MONO ]".into(), _ => "[ FL FR ]".into() } } else { e.layout.clone() };
    let smart = format!("filter.smart = true filter.smart.name = \"audiodeck-{name}\" filter.smart.target = {{ node.name = \"{}\" }}", e.id);
    let label = e.name.replace(['"', '\\'], "");
    let (cap, play) = match e.dir {
        Dir::Out => (format!("node.name = \"effect_input.audiodeck-{name}\" media.class = Audio/Sink {smart}"), format!("node.name = \"effect_output.audiodeck-{name}\" node.passive = true")),
        Dir::In => (format!("node.name = \"effect_input.audiodeck-{name}\" node.passive = true"), format!("node.name = \"effect_output.audiodeck-{name}\" media.class = Audio/Source {smart}")),
    };
    format!("  {{ name = libpipewire-module-filter-chain\n    args = {{\n      node.description = \"AudioDeck · {label}\"\n      media.name = \"AudioDeck · {label}\"\n      filter.graph = {{\n        nodes = [\n          {}\n        ]\n        links = [\n{links}        ]\n      }}\n      audio.channels = {}\n      audio.position = {layout}\n      capture.props = {{ {cap} }}\n      playback.props = {{ {play} }}\n    }}\n  }}\n",
        nodes.join("\n          "), e.channels.len().max(1))
}

pub fn pipewire_config(active: &[(&Endpoint, &Chain)]) -> String {
    let mut s = String::from("# Written by AudioDeck: the equalizer and effects you switched on. Changes are overwritten.\n\
context.properties = { log.level = 0 }\n\
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }\n\
context.modules = [\n  { name = libpipewire-module-rt args = { nice.level = -11 } flags = [ ifexists nofail ] }\n  { name = libpipewire-module-protocol-native }\n  { name = libpipewire-module-client-node }\n  { name = libpipewire-module-adapter }\n");
    for (e, c) in active { s.push_str(&pipewire_module(e, c)); }
    s.push_str("]\n");
    s
}

/// Equalizer APO commands. Devices are selected by their GUID.
pub fn apo_config(active: &[(&Endpoint, &Chain)]) -> String {
    let mut s = String::from("# Written by AudioDeck: the equalizer and effects you switched on. Changes are overwritten.\r\n");
    for (e, c) in active {
        let guid = e.id.rsplit_once('.').map_or(&*e.id, |x| x.1);
        let _ = write!(s, "\r\n# {}\r\nDevice: {guid}\r\nPreamp: {:.1} dB\r\n", e.name, c.gain());
        if e.dir == Dir::In && c.low_cut > 0.0 { let _ = write!(s, "Filter: ON HP Fc {:.0} Hz\r\n", c.low_cut); }
        if c.bass != 0.0 { let _ = write!(s, "Filter: ON LSC 12 dB Fc 110 Hz Gain {:.1} dB\r\n", c.bass); }
        for (f, g) in BANDS.iter().zip(c.bands) { if g != 0.0 { let _ = write!(s, "Filter: ON PK Fc {f:.0} Hz Gain {g:.1} dB Q 1.41\r\n"); } }
        if c.treble != 0.0 { let _ = write!(s, "Filter: ON HSC 12 dB Fc 6000 Hz Gain {:.1} dB\r\n", c.treble); }
    }
    s.push_str("\r\nDevice: all\r\n");
    s
}

#[derive(Debug, Clone, PartialEq)]
pub enum Support { Yes, No(String), NeedsApo }

// ------------------------------------------------------------------ Linux
#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    const UNIT: &str = "audiodeck-effects.service";

    fn home(var: &str, fallback: &str) -> PathBuf {
        std::env::var_os(var).filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(fallback))
    }
    fn conf() -> PathBuf { home("XDG_CONFIG_HOME", ".config").join("audiodeck/effects.conf") }
    fn unit() -> PathBuf { home("XDG_CONFIG_HOME", ".config").join("systemd/user").join(UNIT) }
    pub fn flatpak() -> bool { std::path::Path::new("/.flatpak-info").exists() }
    fn ok(cmd: &str, args: &[&str]) -> bool { Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }
    fn which(p: &str) -> Option<PathBuf> { std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(p)).find(|f| f.is_file()) }

    pub fn support() -> Support {
        const NONE: &str = "Effects need PipeWire, the sound system of current Linux distributions. This computer uses something else.";
        if flatpak() { return if ok("pw-cli", &["info", "0"]) { Support::Yes } else { Support::No(NONE.into()) }; }
        if which("pipewire").is_none() || which("pw-cli").is_none() { return Support::No(NONE.into()); }
        if which("wireplumber").is_none() { return Support::No("Effects need WirePlumber 0.5 or newer.".into()); }
        Support::Yes
    }

    /// Start, change or stop the filter process. It is separate from the window, so effects stay on when AudioDeck is closed.
    pub fn apply(active: &[(&Endpoint, &Chain)]) -> Result<(), String> { if flatpak() { own::apply(active) } else { service(active) } }

    fn write(p: PathBuf, t: &str) -> Result<(), String> {
        let new = p.with_extension("new");
        std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&new, t)).and_then(|_| std::fs::rename(&new, &p)).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// Outside a Flatpak: a systemd user service.
    fn service(active: &[(&Endpoint, &Chain)]) -> Result<(), String> {
        if active.is_empty() {
            if !unit().exists() && !conf().exists() { return Ok(()); }
            ok("systemctl", &["--user", "disable", "--now", UNIT]);
            let _ = std::fs::remove_file(unit());
            let _ = std::fs::remove_file(conf());
            ok("systemctl", &["--user", "daemon-reload"]);
            return Ok(());
        }
        // already running with these settings (AudioDeck was reopened): don't interrupt the sound
        let text = pipewire_config(active);
        if std::fs::read_to_string(conf()).is_ok_and(|t| t == text) && ok("systemctl", &["--user", "is-active", "--quiet", UNIT]) { return Ok(()); }
        write(conf(), &text)?;
        let exe = which("pipewire").ok_or("PipeWire isn't installed")?;
        write(unit(), &format!("# Written by AudioDeck. Removed again when all effects are switched off.\n[Unit]\nDescription=AudioDeck sound effects\nAfter=pipewire.service wireplumber.service\nBindsTo=pipewire.service\n\n[Service]\nExecStart={} -c {}\nRestart=on-failure\nRestartSec=2\n\n[Install]\nWantedBy=pipewire.service\n", exe.display(), conf().display()))?;
        ok("systemctl", &["--user", "daemon-reload"]);
        ok("systemctl", &["--user", "enable", UNIT]);
        if !ok("systemctl", &["--user", "restart", UNIT]) { return Err("The effects couldn't be started (systemctl --user status audiodeck-effects).".into()); }
        Ok(())
    }

    /// In a Flatpak: `audiodeck --effects`, a helper in the sandbox that runs the PipeWire shipped with the app.
    /// The window and the helper can be in different sandboxes, so they talk through files in the app's own folder.
    pub mod own {
        use super::*;
        use std::time::{Duration, Instant};
        const PIPEWIRE: &str = "/app/pipewire";
        fn lock_file() -> PathBuf { conf().with_extension("lock") }
        /// Changes whenever the helper has to restart its filters.
        fn stamp() -> PathBuf { conf().with_extension("stamp") }
        fn lock() -> Option<std::fs::File> {
            std::fs::create_dir_all(conf().parent()?).ok()?;
            let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(lock_file()).ok()?;
            f.try_lock().ok().map(|_| f)
        }
        fn running() -> bool { lock().is_none() }

        pub fn apply(active: &[(&Endpoint, &Chain)]) -> Result<(), String> {
            if active.is_empty() {
                // the helper ends by itself when its settings are gone
                if std::fs::remove_file(conf()).is_ok() { login_start(false); }
                return Ok(());
            }
            let text = pipewire_config(active);
            let was_on = conf().exists();
            if running() && std::fs::read_to_string(conf()).is_ok_and(|t| t == text) { return Ok(()); }
            write(conf(), &text)?;
            write(stamp(), &format!("{:?}", std::time::SystemTime::now()))?;
            if !was_on { login_start(true); }
            let names: Vec<String> = active.iter().map(|(e, _)| format!("audiodeck-{}\"", slug(&key(e)))).collect();
            let (begin, mut started) = (Instant::now(), None::<Instant>);
            while begin.elapsed() < Duration::from_secs(8) {
                if !running() && started.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                    let mut c = Command::new(exe);
                    c.arg("--effects").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::setsid(); Ok(()) }); }
                    c.spawn().map_err(|e| format!("The effects couldn't be started: {e}"))?;
                    started = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(300));
                let nodes = Command::new("pw-cli").args(["ls", "Node"]).stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                if names.iter().all(|n| nodes.contains(n)) { return Ok(()); }
            }
            Err("The effects couldn't be started.".into())
        }

        /// `audiodeck --effects`
        pub fn helper() -> i32 {
            let Some(_lock) = lock() else { return 0 };
            while conf().exists() {
                let now = std::fs::read(stamp()).ok();
                let mut c = Command::new(format!("{PIPEWIRE}/bin/pipewire"));
                c.arg("-c").arg(conf()).env("LD_LIBRARY_PATH", format!("{PIPEWIRE}/lib")).stdin(Stdio::null());
                unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
                let Ok(mut child) = c.spawn() else { return 1 };
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    // it ends when the sound server restarts: try again until that is back
                    if !matches!(child.try_wait(), Ok(None)) { std::thread::sleep(Duration::from_secs(2)); break; }
                    if !conf().exists() || std::fs::read(stamp()).ok() != now {
                        unsafe { libc::kill(child.id() as i32, libc::SIGTERM); }
                        let _ = child.wait();
                        break;
                    }
                }
            }
            0
        }

        /// Asks the desktop to start the helper at login (or not any more). Without an answer the effects still work until the next restart.
        fn login_start(on: bool) {
            std::thread::spawn(move || if let Err(e) = ask(on) { eprintln!("start at login: {e}"); });
        }
        fn ask(on: bool) -> zbus::Result<()> {
            use zbus::{blocking::{Connection, Proxy}, zvariant::{OwnedObjectPath, Value}};
            let bus = Connection::session()?;
            let me = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
            let token = format!("audiodeck{}", on as u8);
            let request = Proxy::new(&bus, "org.freedesktop.portal.Desktop", format!("/org/freedesktop/portal/desktop/request/{me}/{token}"), "org.freedesktop.portal.Request")?;
            let mut answers = request.receive_signal("Response")?;
            let portal = Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Background")?;
            let options: std::collections::HashMap<&str, Value> = [("handle_token", Value::from(token)), ("reason", Value::from("Keep your equalizer and microphone effects on")), ("autostart", Value::from(on)),
                ("commandline", Value::from(vec!["audiodeck", "--effects"]))].into();
            let _: OwnedObjectPath = portal.call("RequestBackground", &("", options))?;
            answers.next(); // the request is dropped if we leave before it is answered
            Ok(())
        }
    }

    /// Change a running filter without interrupting the sound.
    pub fn tweak(e: &Endpoint, c: &Chain) -> Result<(), String> {
        let side = if e.dir == Dir::Out { "effect_input" } else { "effect_output" };
        let params: Vec<String> = controls(c, e.dir).iter().map(|(k, v)| format!("\"{k}\" {v:.6}")).collect();
        let node = format!("{side}.audiodeck-{}", slug(&key(e)));
        let o = crate::system::pipewire_tool("pw-cli").args(["set-param", &node, "Props", &format!("{{ params = [ {} ] }}", params.join(" "))]).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        if o.status.success() && ![&o.stderr, &o.stdout].iter().any(|t| String::from_utf8_lossy(t).to_lowercase().contains("error")) { Ok(()) } else { Err("The running effect couldn't be changed".into()) }
    }
    pub fn save(active: &[(&Endpoint, &Chain)]) { if !active.is_empty() { let _ = std::fs::write(conf(), pipewire_config(active)); } }
}

// ------------------------------------------------------------------ Windows
#[cfg(windows)]
mod imp {
    use super::*;
    use std::path::PathBuf;
    fn dir() -> Option<PathBuf> {
        ["ProgramFiles", "ProgramW6432"].iter().filter_map(std::env::var_os).map(|p| PathBuf::from(p).join("EqualizerAPO").join("config")).find(|p| p.is_dir())
    }
    pub fn support() -> Support { if dir().is_some() { Support::Yes } else { Support::NeedsApo } }
    pub fn apply(active: &[(&Endpoint, &Chain)]) -> Result<(), String> {
        if active.is_empty() && !dir().is_some_and(|d| d.join("audiodeck.txt").exists()) { return Ok(()); }
        let d = dir().ok_or("Equalizer APO isn't installed")?;
        let e = |e: std::io::Error| format!("Equalizer APO's settings can't be changed: {e}");
        std::fs::write(d.join("audiodeck.txt"), apo_config(active)).map_err(e)?;
        // the main config keeps whatever the user has; we only add one line
        let main = d.join("config.txt");
        let text = std::fs::read_to_string(&main).unwrap_or_default();
        if !text.lines().any(|l| l.trim().eq_ignore_ascii_case("Include: audiodeck.txt")) {
            let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\r\n" };
            std::fs::write(&main, format!("{text}{sep}Include: audiodeck.txt\r\n")).map_err(e)?;
        }
        Ok(())
    }
    // Equalizer APO notices the changed file by itself
    pub fn tweak(_: &Endpoint, _: &Chain) -> Result<(), String> { Err("reload".into()) }
    pub fn save(_: &[(&Endpoint, &Chain)]) {}
}

pub use imp::support;
#[cfg(target_os = "linux")]
pub use imp::own::helper;

/// Applies effects on a background thread.
pub struct Effects { tx: std::sync::mpsc::Sender<(Vec<Endpoint>, Chains)>, pub errors: std::sync::mpsc::Receiver<String> }

impl Effects {
    pub fn start(wake: impl Fn() + Send + 'static) -> Effects {
        let (tx, rx) = std::sync::mpsc::channel::<(Vec<Endpoint>, Chains)>();
        let (etx, errors) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("effects".into()).spawn(move || {
            let mut running: Option<Vec<(Endpoint, Chain)>> = None;
            while let Ok(mut job) = rx.recv() {
                while let Ok(newer) = rx.try_recv() { job = newer; }
                let (eps, chains) = job;
                let want: Vec<(Endpoint, Chain)> = eps.into_iter().filter_map(|e| { let c = chains.get(&key(&e)).filter(|c| c.on)?.clone(); Some((e, c)) }).collect();
                let refs: Vec<_> = want.iter().map(|(e, c)| (e, c)).collect();
                // same cards in the same layout: only adjust the running filters
                let same = running.as_ref().is_some_and(|r| r.len() == want.len() && !r.is_empty() && r.iter().zip(&want).all(|(a, b)| a.0.id == b.0.id && a.0.layout == b.0.layout));
                let mut done = false;
                if same {
                    let old = running.as_ref().unwrap();
                    done = old.iter().zip(&want).filter(|(a, b)| a.1 != b.1).all(|(_, b)| imp::tweak(&b.0, &b.1).is_ok());
                    if done { imp::save(&refs); }
                }
                if !done && let Err(e) = imp::apply(&refs) { let _ = etx.send(e); wake(); }
                running = Some(want);
            }
        }).expect("thread");
        Effects { tx, errors }
    }
    pub fn set(&self, endpoints: Vec<Endpoint>, chains: Chains) { let _ = self.tx.send((endpoints, chains)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ep(dir: Dir) -> Endpoint {
        Endpoint { id: "{0.0.0.00000000}.{abc}".into(), name: "Speakers".into(), card: String::new(), dir, channels: vec![("L".into(), 1.0), ("R".into(), 1.0)], muted: false, default: true,
            ports: vec![], port: String::new(), formats: vec![], format: String::new(), controls: vec![], layout: "[ FL, FR ]".into(), speakers: vec![] }
    }
    #[test]
    fn boosts_never_clip() {
        let mut c = Chain::default();
        c.bands[0] = 6.0;
        c.bass = 4.0;
        assert_eq!(c.headroom(), -10.0);
        c.bands = [-6.0; 10];
        c.bass = 0.0;
        assert_eq!(c.headroom(), 0.0);
    }
    #[test]
    fn apo_text() {
        let mut c = Chain { on: true, ..Default::default() };
        c.bands[5] = 3.0;
        let t = apo_config(&[(&ep(Dir::Out), &c)]);
        assert!(t.contains("Device: {abc}\r\nPreamp: -3.0 dB\r\nFilter: ON PK Fc 1000 Hz Gain 3.0 dB Q 1.41\r\n"), "{t}");
    }
    #[test]
    fn effects_follow_the_card_not_the_mode() {
        let mut a = ep(Dir::Out);
        a.id = "alsa_output.usb-X-00.analog-stereo".into();
        assert_eq!(key(&a), "alsa_output.usb-X-00");
    }
    #[test]
    fn config_links_every_node_once() {
        let t = pipewire_config(&[(&ep(Dir::In), &Chain { on: true, ..Default::default() })]);
        assert_eq!(t.matches("output = \"").count(), 14); // 15 nodes
        assert_eq!(t.matches('{').count(), t.matches('}').count());
    }
}
