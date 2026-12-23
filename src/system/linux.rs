//! PipeWire or PulseAudio, through `pactl` (both speak it) and `pw-metadata` for the PipeWire clock.

use super::*;
use serde_json::Value as Json;
use std::process::{Child, Command, Stdio};

pub const POLL: Duration = Duration::from_secs(20); // changes arrive as events; this only catches missed ones

pub struct Backend { events: Option<Child>, has_clock: bool }

/// A PipeWire tool that may change things. In a Flatpak only programs that call themselves a manager may,
/// so there it gets a configuration that says so.
pub fn pipewire_tool(name: &str) -> Command {
    const OWN: &str = "/app/pipewire";
    if !std::path::Path::new(OWN).exists() { return Command::new(name); }
    let mut c = Command::new(name);
    c.env("PIPEWIRE_CONFIG_DIR", format!("{OWN}/manager"));
    c
}
/// The PipeWire that runs the effects and network speakers. In a Flatpak: the runtime's, with the parts it lacks or has
/// only in an older version (the filters, AirPlay, VBAN) shipped with the app.
pub fn pipewire() -> Command {
    const OWN: &str = "/app/pipewire";
    if !std::path::Path::new(OWN).exists() { return Command::new("pipewire"); }
    let theirs = format!("/usr/lib/{}-linux-gnu", std::env::consts::ARCH);
    let mut c = Command::new(format!("{OWN}/bin/pipewire"));
    c.env("PIPEWIRE_MODULE_DIR", format!("{OWN}/lib/pipewire-0.3:{theirs}/pipewire-0.3")).env("SPA_PLUGIN_DIR", format!("{OWN}/lib/spa-0.2:{theirs}/spa-0.2"));
    c
}

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let o = if cmd.starts_with("pw-") { pipewire_tool(cmd) } else { Command::new(cmd) }.args(args).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).output()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { format!("The program \"{cmd}\" isn't installed (package pulseaudio-utils).") } else { format!("{cmd}: {e}") })?;
    if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into_owned()) } else {
        let e = String::from_utf8_lossy(&o.stderr).trim().trim_start_matches("Failure: ").to_string();
        Err(if e.is_empty() { format!("{cmd} failed") } else { e })
    }
}
fn pactl(args: &[&str]) -> Result<String, String> { run("pactl", args) }
fn list(what: &str) -> Result<Vec<Json>, String> {
    let t = pactl(&["-f", "json", "list", what])?;
    if t.trim().is_empty() { return Ok(vec![]); }
    serde_json::from_str(&t).map_err(|e| format!("pactl {what}: {e}"))
}
fn s(v: &Json) -> String { v.as_str().unwrap_or("").to_string() }
fn prop<'a>(v: &'a Json, k: &str) -> &'a str { v["properties"][k].as_str().unwrap_or("") }

pub fn channel_name(c: &str) -> String {
    match c {
        "front-left" => "Front left", "front-right" => "Front right", "front-center" => "Centre", "lfe" => "Subwoofer",
        "rear-left" => "Rear left", "rear-right" => "Rear right", "side-left" => "Side left", "side-right" => "Side right", "mono" => "Level",
        x => return x.replace('-', " "),
    }.into()
}

/// "Analog Surround 5.1 Output + Analog Stereo Input" → "Surround 5.1 (analog) + microphone or line in"
fn mode_name(d: &str) -> String {
    d.replace(" (IEC958/AC3)", " (optical, Dolby Digital)").replace(" (IEC958)", " (optical/coaxial)").replace(" + Analog Stereo Input", " + recording")
        .replace(" + Mono Input", " + microphone").replace(" Output", "").replace(" Duplex", " + recording").replace("Analog Surround", "Surround").replace("Analog Stereo", "Stereo")
}

fn channels(v: &Json) -> Vec<(String, f32)> {
    let map = s(&v["channel_map"]);
    let vol = &v["volume"];
    map.split(',').filter(|c| !c.is_empty()).map(|c| (channel_name(c), vol[c]["value"].as_f64().unwrap_or(65536.0) as f32 / 65536.0)).collect()
}

/// Sockets by the sound server's reckoning: used when the driver itself has no plug sensors to offer.
fn ports(card: &Json) -> Vec<crate::jacks::Jack> {
    card["ports"].as_object().into_iter().flatten().map(|(id, p)| crate::jacks::Jack {
        name: s(&p["description"]), out: id.contains("output"), digital: id.contains("iec958") || id.contains("hdmi"),
        plugged: match p["availability"].as_str() { Some("available") => Some(true), Some("not available") => Some(false), _ => None }, ..Default::default()
    }).collect()
}

impl Backend {
    pub fn new(changed: impl Fn() + Send + 'static) -> Result<Backend, String> {
        pactl(&["info"])?;
        let mut watch = Command::new("pactl");
        watch.arg("subscribe").env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // It must never outlive AudioDeck, however AudioDeck ends: the sound server allows only a few dozen
        // connections, and forgotten ones would lock out every other program.
        unsafe { std::os::unix::process::CommandExt::pre_exec(&mut watch, || { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
        let mut child = watch.spawn().ok();
        if let Some(out) = child.as_mut().and_then(|c| c.stdout.take()) {
            std::thread::spawn(move || {
                use std::io::BufRead;
                for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    if !l.contains(" on client ") { changed(); } // our own pactl calls show up as clients
                }
            });
        }
        Ok(Backend { events: child, has_clock: run("pw-metadata", &["-n", "settings"]).is_ok() })
    }

    pub fn snapshot(&mut self) -> Result<State, String> {
        let info: Json = serde_json::from_str(&pactl(&["-f", "json", "info"])?).map_err(|e| e.to_string())?;
        let (def_out, def_in) = (s(&info["default_sink_name"]), s(&info["default_source_name"]));
        let mut st = State::default();
        for c in list("cards")? {
            let mut modes: Vec<_> = c["profiles"].as_object().into_iter().flatten().map(|(id, p)| (p["priority"].as_i64().unwrap_or(0), Choice {
                id: id.clone(), name: if id == "off" { "Off".into() } else { mode_name(p["description"].as_str().unwrap_or(id)) }, available: p["available"].as_bool().unwrap_or(true),
            })).collect();
            modes.sort_by_key(|m| std::cmp::Reverse(m.0));
            let name = [prop(&c, "device.description"), prop(&c, "alsa.card_name"), prop(&c, "device.name")].into_iter().find(|x| !x.is_empty()).unwrap_or("Sound card").to_string();
            st.cards.push(Card { id: s(&c["name"]), name, alsa: prop(&c, "alsa.card").parse().ok(), hardware: prop(&c, "device.bus_path").into(), bluetooth: prop(&c, "device.api").starts_with("bluez"), network: false,
                modes: modes.into_iter().map(|m| m.1).collect(), mode: s(&c["active_profile"]), jacks: ports(&c) });
        }
        let mut names = std::collections::HashMap::new(); // (dir, index) → name, for streams
        for (what, dir) in [("sinks", Dir::Out), ("sources", Dir::In)] {
            for e in list(what)? {
                let id = s(&e["name"]);
                names.insert((dir, e["index"].as_u64().unwrap_or(0)), id.clone());
                let monitor = dir == Dir::In && (e["monitor_source"].as_str().is_some_and(|m| !m.is_empty()) || prop(&e, "device.class") == "monitor" || id.ends_with(".monitor"));
                if monitor || id.contains("audiodeck") { continue; }
                // a Wi-Fi streaming device has no card: it is one of its own
                let net = prop(&e, "audiodeck.network").to_string();
                if !net.is_empty() {
                    let id = format!("net:{id}");
                    if !st.cards.iter().any(|c| c.id == id) { st.cards.push(Card { id, name: s(&e["description"]), network: true, ..Default::default() }); }
                }
                let card = if !net.is_empty() { format!("net:{id}") } else {
                    let alsa: Option<u32> = prop(&e, "alsa.card").parse().ok();
                    let bus = prop(&e, "api.bluez5.address");
                    st.cards.iter().find(|c| (alsa.is_some() && c.alsa == alsa) || (!bus.is_empty() && c.id.replace('_', ":").contains(bus))).map(|c| c.id.clone()).unwrap_or_default()
                };
                let ports = e["ports"].as_array().into_iter().flatten().map(|p| Choice { id: s(&p["name"]), name: s(&p["description"]), available: p["availability"].as_str() != Some("not available") }).collect();
                st.endpoints.push(Endpoint {
                    default: id == if dir == Dir::Out { &*def_out } else { &*def_in }, name: s(&e["description"]), card, dir, channels: channels(&e), muted: e["mute"].as_bool().unwrap_or(false),
                    ports, port: s(&e["active_port"]), formats: vec![], format: s(&e["sample_specification"]), controls: vec![], layout: prop(&e, "audio.position").into(), speakers: vec![], id,
                });
            }
        }
        for (what, dir, key) in [("sink-inputs", Dir::Out, "sink"), ("source-outputs", Dir::In, "source")] {
            for a in list(what)? {
                if prop(&a, "node.name").contains("audiodeck") || prop(&a, "media.name") == "Peak detect" { continue; }
                let app = [prop(&a, "application.name"), prop(&a, "node.description"), prop(&a, "application.process.binary"), prop(&a, "media.name"), "App"].into_iter().find(|x| !x.is_empty()).unwrap().to_string();
                // an app on an output with effects plays into them first
                let on = names.get(&(dir, a[key].as_u64().unwrap_or(u64::MAX))).cloned().unwrap_or_default();
                let on = st.endpoints.iter().find(|e| e.dir == dir && on.ends_with(&format!(".{}", crate::effects::tag(e)))).map_or(on, |e| e.id.clone());
                st.apps.push(App { id: a["index"].as_u64().unwrap_or(0).to_string(), name: app, dir, volume: channels(&a).iter().map(|c| c.1).fold(0.0, f32::max), muted: a["mute"].as_bool().unwrap_or(false),
                    endpoint: on, movable: true, node: prop(&a, "object.id").to_string() });
            }
        }
        if self.has_clock {
            let t = run("pw-metadata", &["-n", "settings"]).unwrap_or_default();
            let num = |k: &str| t.lines().find(|l| l.contains(&format!("key:'{k}'"))).and_then(|l| l.split("value:'").nth(1)).and_then(|x| x.split('\'').next()).and_then(|x| x.parse().ok()).unwrap_or(0);
            st.clock = Some(Clock { rate: num("clock.rate"), forced_rate: num("clock.force-rate"), quantum: num("clock.quantum"), forced_quantum: num("clock.force-quantum") });
        }
        Ok(st)
    }

    pub fn run(&mut self, a: &Action) -> Result<(), String> {
        let noun = |d: &Dir| if *d == Dir::Out { "sink" } else { "source" };
        let stream = |d: &Dir| if *d == Dir::Out { "sink-input" } else { "source-output" };
        let vol = |v: f32| format!("{}", (v.clamp(0.0, 1.5) * 65536.0).round() as u32);
        let on = |b: bool| if b { "1" } else { "0" };
        match a {
            Action::Volume { endpoint, dir, channels } => {
                let mut args = vec![format!("set-{}-volume", noun(dir)), endpoint.clone()];
                args.extend(channels.iter().map(|c| vol(*c)));
                pactl(&args.iter().map(String::as_str).collect::<Vec<_>>())?
            }
            Action::Mute { endpoint, dir, on: b } => pactl(&[&format!("set-{}-mute", noun(dir)), endpoint, on(*b)])?,
            Action::Default { endpoint, dir } => pactl(&[&format!("set-default-{}", noun(dir)), endpoint])?,
            Action::Mode { card, mode } => {
                // outputs and inputs get a new name in their new mode: keep them the default if they were
                let on_card = |e: &Json| prop(e, "device.name") == card && prop(e, "device.class") != "monitor";
                let mut was = vec![];
                for (what, noun) in [("sinks", "sink"), ("sources", "source")] {
                    let before = pactl(&[&format!("get-default-{noun}")])?.trim().to_string();
                    if list(what)?.iter().any(|e| on_card(e) && s(&e["name"]) == before) { was.push((what, noun)); }
                }
                pactl(&["set-card-profile", card, mode])?;
                // "output:analog-stereo+input:mono" → the part for one direction; Bluetooth modes aren't made of parts
                let part = |noun: &str| { let key = if noun == "sink" { "output:" } else { "input:" }; mode.split('+').find_map(|x| x.strip_prefix(key)) };
                was.retain(|x| part(x.1).is_some() || !mode.contains(':'));
                let new = |e: &Json, noun: &str| on_card(e) && part(noun).is_none_or(|x| prop(e, "device.profile.name") == x);
                for _ in 0..10 {
                    if was.is_empty() { break; }
                    std::thread::sleep(Duration::from_millis(100));
                    let mut left = vec![];
                    for (what, noun) in was {
                        match list(what)?.iter().find(|e| new(e, noun)) { Some(e) => { pactl(&[&format!("set-default-{noun}"), &s(&e["name"])])?; } None => left.push((what, noun)) }
                    }
                    was = left;
                }
                // a layout used for the first time can start with some speakers at zero
                for _ in 0..if part("sink").is_some() { 10 } else { 0 } {
                    let Some(e) = list("sinks")?.into_iter().find(|e| new(e, "sink")) else { std::thread::sleep(Duration::from_millis(100)); continue };
                    let c: Vec<f32> = channels(&e).iter().map(|c| c.1).collect();
                    let top = c.iter().copied().fold(0.0, f32::max);
                    if top > 0.0 && c.iter().any(|x| *x < 0.001) {
                        let mut args = vec!["set-sink-volume".to_string(), s(&e["name"])];
                        args.extend(c.iter().map(|x| vol(if *x < 0.001 { top } else { *x })));
                        let _ = pactl(&args.iter().map(String::as_str).collect::<Vec<_>>());
                    }
                    break;
                }
                String::new()
            }
            Action::Port { endpoint, dir, port } => pactl(&[&format!("set-{}-port", noun(dir)), endpoint, port])?,
            Action::AppVolume { app, dir, volume } => pactl(&[&format!("set-{}-volume", stream(dir)), app, &vol(*volume)])?,
            Action::AppMute { app, dir, on: b } => pactl(&[&format!("set-{}-mute", stream(dir)), app, on(*b)])?,
            Action::AppMove { app, dir, endpoint } => pactl(&[&format!("move-{}", stream(dir)), app, endpoint])?,
            Action::Rate(r) => run("pw-metadata", &["-n", "settings", "0", "clock.force-rate", &r.to_string()])?,
            Action::Quantum(q) => run("pw-metadata", &["-n", "settings", "0", "clock.force-quantum", &q.to_string()])?,
            Action::Format { .. } | Action::Driver { .. } | Action::Speakers { .. } => return Err("Not available on Linux".into()),
        };
        Ok(())
    }
}
impl Drop for Backend { fn drop(&mut self) { if let Some(c) = &mut self.events { let _ = c.kill(); let _ = c.wait(); } } }

/// "FL,FR,FC" or "[ FL FR ]" → "front-left,front-right,front-center"
fn channel_map(layout: &str) -> Option<String> {
    let v: Option<Vec<_>> = layout.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).map(|c| Some(match c {
        "MONO" => "mono", "FL" => "front-left", "FR" => "front-right", "FC" => "front-center", "LFE" => "lfe", "RL" => "rear-left", "RR" => "rear-right",
        "RC" => "rear-center", "SL" => "side-left", "SR" => "side-right", _ => return None,
    })).collect();
    v.filter(|v| !v.is_empty()).map(|v| v.join(","))
}

pub fn test_tone(e: &Endpoint, channel: usize, freq: f32) -> Result<(), String> {
    use std::io::Write;
    let n = e.channels.len().max(1);
    let mut args = vec!["--playback".to_string(), "--raw".into(), "--format=s16le".into(), "--rate=48000".into(), format!("--channels={n}"), format!("--device={}", e.id), "--client-name=AudioDeck".into(), "--stream-name=Speaker test".into()];
    if let Some(m) = channel_map(&e.layout).filter(|m| m.split(',').count() == n) { args.push(format!("--channel-map={m}")); }
    let mut data = Vec::new();
    for i in 0..(TONE_SECONDS * 48000.0) as usize {
        let v = (tone(i as f32 / 48000.0, freq) * 32767.0) as i16;
        for c in 0..n { data.extend(if c == channel { v } else { 0 }.to_le_bytes()); }
    }
    let mut child = Command::new("pacat").args(&args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("pacat: {e}"))?;
    child.stdin.take().unwrap().write_all(&data).map_err(|e| e.to_string())?;
    if child.wait().is_ok_and(|s| s.success()) { Ok(()) } else { Err("The test sound couldn't be played".into()) }
}
