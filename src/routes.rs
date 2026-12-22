//! What the Mixer adds on Linux, beyond the card's own mixer: hearing an input through the speakers, and the
//! "AudioDeck mix" input, which records the apps you pick on top of whatever they play on.
//! Nothing here is kept by AudioDeck: each time, it reads what PipeWire has and adds or removes what differs.

use std::process::Stdio;

/// What should be running: inputs heard (PipeWire name, level 0–1.5), and the apps (node ids) in the mix.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Want { pub listen: Vec<(String, f32)>, pub mix: Vec<String> }

pub const MIX: &str = "audiodeck-mix";
const LISTEN: &str = "audiodeck-listen-";

pub struct Routes { tx: std::sync::mpsc::Sender<Want> }
impl Routes {
    pub fn start() -> Routes {
        let (tx, rx) = std::sync::mpsc::channel::<Want>();
        std::thread::Builder::new().name("routes".into()).spawn(move || {
            while let Ok(mut w) = rx.recv() {
                while let Ok(newer) = rx.try_recv() { w = newer; }
                sync(&w);
            }
        }).expect("thread");
        Routes { tx }
    }
    pub fn set(&self, w: Want) { let _ = self.tx.send(w); }
}

fn slug(s: &str) -> String { s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect() }
fn out(cmd: &str, args: &[&str]) -> String {
    crate::system::pipewire_tool(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}
fn run(cmd: &str, args: &[&str]) { let _ = crate::system::pipewire_tool(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(); }

fn sync(w: &Want) {
    // the modules AudioDeck loaded earlier, this run or before
    let modules: Vec<(String, String)> = out("pactl", &["list", "short", "modules"]).lines().filter_map(|l| { let mut p = l.split('\t'); let id = p.next()?.to_string(); let _ = p.next(); Some((id, p.next().unwrap_or("").to_string())) }).collect();
    // hearing inputs: one loopback each, to wherever sound plays by default
    let want: Vec<String> = w.listen.iter().map(|x| format!("{LISTEN}{}", slug(&x.0))).collect();
    for (id, args) in &modules {
        if let Some(name) = args.split("node.name=").nth(1).map(|x| x.split([' ', '\'', '"']).next().unwrap_or("")) && name.starts_with(LISTEN) && !want.iter().any(|x| x == name) { run("pactl", &["unload-module", id]); }
    }
    for (src, level) in &w.listen {
        let name = format!("{LISTEN}{}", slug(src));
        if !modules.iter().any(|m| m.1.contains(&format!("node.name={name} "))) && !modules.iter().any(|m| m.1.ends_with(&format!("node.name={name}"))) {
            run("pactl", &["load-module", "module-loopback", &format!("source={src}"), "source_dont_move=true", "latency_msec=40",
                &format!("sink_input_properties=node.name={name}"), &format!("source_output_properties=node.name={name}-in")]);
        }
        set_level(&name, *level);
    }
    // the mix: a virtual input that the picked apps play into, besides where they play
    let mix = modules.iter().find(|m| m.1.contains(&format!("sink_name={MIX} "))).map(|m| m.0.clone());
    if w.mix.is_empty() {
        if let Some(id) = mix { run("pactl", &["unload-module", &id]); }
        return;
    }
    if mix.is_none() {
        run("pactl", &["load-module", "module-null-sink", &format!("sink_name={MIX}"), "media.class=Audio/Source/Virtual", "sink_properties='device.description=\"AudioDeck mix\"'"]);
    }
    // start over with the links into it: the apps come and go, and only their ids say which is which
    for id in links_into(&out("pw-link", &["-l", "-I"])) { run("pw-link", &["-d", &id]); }
    for node in &w.mix { run("pw-link", &[node, MIX]); }
}

/// The ids of the links that end in the mix, from `pw-link -l -I`.
fn links_into(text: &str) -> Vec<String> {
    let mut v = vec![];
    let mut into = false;
    for l in text.lines() {
        let t = l.trim_start();
        if !t.contains("|<-") && !t.contains("|->") { into = t.split_once(' ').is_some_and(|x| x.1.trim_start().starts_with(&format!("{MIX}:"))); continue; }
        if into && t.contains("|<-") && let Some(id) = t.split_whitespace().next() { v.push(id.to_string()); }
    }
    v
}

/// The level of one heard input: the volume of its loopback's playback.
fn set_level(name: &str, level: f32) {
    let list = out("pactl", &["-f", "json", "list", "sink-inputs"]);
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&list) else { return };
    for a in items {
        if a["properties"]["node.name"].as_str() == Some(name) && let Some(i) = a["index"].as_u64() {
            run("pactl", &["set-sink-input-volume", &i.to_string(), &format!("{}%", (level * 100.0).round() as i32)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_into_the_mix() {
        let t = " 138 audiodeck-mix:input_FL\n 194   |<-  228 pw-play:output_FL\n 207 audiodeck-mix:input_FR\n 197   |<-  190 pw-play:output_FR\n 228 pw-play:output_FL\n 194   |->  138 audiodeck-mix:input_FL\n";
        assert_eq!(links_into(t), vec!["194", "197"]);
    }
}
