//! One open device. All hardware I/O runs on its own thread, so the interface never waits for a sound card.

use crate::detect::Device;
use crate::hid::Hid;
use crate::profile::{Command, Profile, Transport, ValueDef, data_dir, load_json, save_json};
use crate::template::{self, Args};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Val { Bool(bool), Num(f64), Text(String) }

impl Val {
    pub fn on(&self) -> bool { match self { Val::Bool(b) => *b, Val::Num(n) => *n > 0.5, Val::Text(t) => matches!(t.as_str(), "true" | "on" | "1") } }
    pub fn num(&self) -> f64 { match self { Val::Bool(b) => *b as u8 as f64, Val::Num(n) => *n, Val::Text(t) => t.parse().unwrap_or(0.0) } }
    pub fn text(&self) -> String { match self { Val::Bool(b) => b.to_string(), Val::Num(n) => n.to_string(), Val::Text(t) => t.clone() } }
    pub fn same(&self, o: &Val) -> bool {
        match (self, o) {
            (Val::Text(a), Val::Text(b)) => a.eq_ignore_ascii_case(b),
            (Val::Text(_), _) | (_, Val::Text(_)) => false,
            _ => (self.num() - o.num()).abs() < 0.01,
        }
    }
}
impl std::fmt::Display for Val { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.text()) } }

pub fn to_raw(v: &ValueDef, value: &Val) -> Result<f64, String> {
    match (v.kind.as_str(), value) {
        ("bool", _) => Ok(value.on() as u8 as f64),
        ("enum", Val::Text(s)) => v.options.iter().flatten().find(|(k, _)| k.eq_ignore_ascii_case(s)).map(|(_, n)| *n).ok_or_else(|| format!("There's no choice \"{s}\"")),
        _ => Ok(value.num()),
    }
}

pub fn from_raw(v: &ValueDef, raw: f64) -> Val {
    match v.kind.as_str() {
        "bool" => Val::Bool(raw > 0.5),
        "enum" => {
            let near = |x: f64| (x - raw).abs() < 0.001;
            let label = v.options.iter().flatten().find(|(_, n)| near(**n)).map(|(k, _)| k.clone())
                .or_else(|| v.read_options.iter().flatten().find(|(k, _)| k.parse().is_ok_and(near)).map(|(_, l)| l.clone()));
            Val::Text(label.unwrap_or_else(|| raw.to_string()))
        }
        _ => Val::Num(raw),
    }
}

fn args(v: &ValueDef, value: Option<f64>) -> Args {
    let mut a: Args = v.args.iter().map(|(k, n)| (k.clone(), *n)).collect();
    if let Some(x) = value { a.insert("value".into(), x); }
    a
}

/// A vendor protocol spoken over HID, described by the profile's byte templates.
pub struct HidLink { pub hid: Hid, commands: IndexMap<String, Command>, def: Transport }

impl HidLink {
    pub fn open(p: &Profile, address: &str) -> Result<HidLink, String> {
        Ok(HidLink { hid: Hid::open(address)?, commands: p.commands.clone(), def: p.transport().cloned().unwrap_or_default() })
    }
    fn report(&self, payload: &[u8]) -> Result<Vec<u8>, String> {
        if payload.len() > self.def.report_size { return Err(format!("Packet is {} bytes but reportSize is {}", payload.len(), self.def.report_size)); }
        let mut r = vec![0; self.def.report_size + 1];
        r[0] = self.def.report_id;
        r[1..=payload.len()].copy_from_slice(payload);
        Ok(r)
    }
    pub fn write(&self, v: &ValueDef, value: &Val) -> Result<(), String> {
        let cmd = v.set.as_ref().and_then(|c| self.commands.get(c)).ok_or("This setting can't be changed")?;
        let a = args(v, Some(to_raw(v, value)?));
        let _turn = self.hid.turn();
        for t in &cmd.send {
            self.hid.send(&self.report(&template::encode(t, &a)?)?)?;
            std::thread::sleep(Duration::from_millis(self.def.settle_ms));
        }
        self.hid.drain();
        Ok(())
    }
    /// Ok(None) = the device didn't answer. A missed reply is retried once with a longer wait, because the
    /// vendor's own app may be talking to the device at the same time.
    pub fn read(&self, v: &ValueDef) -> Result<Option<Val>, String> {
        let Some(cmd) = v.get.as_ref().and_then(|c| self.commands.get(c)) else { return Ok(None) };
        let Some(reply) = &cmd.reply else { return Ok(None) };
        let a = args(v, None);
        for wait in [1, 4] {
            let _turn = self.hid.turn();
            self.hid.drain();
            for t in &cmd.send { self.hid.send(&self.report(&template::encode(t, &a)?)?)?; }
            let end = Instant::now() + Duration::from_millis(self.def.timeout_ms * wait);
            while let Some(r) = self.hid.recv(end.saturating_duration_since(Instant::now()))? {
                if let Some(Some(raw)) = template::find(reply, &r, &a, false) { return Ok(Some(from_raw(v, raw))); }
            }
        }
        Ok(None)
    }
    /// What the device said by itself since the last look: a button on it was pressed, or something was plugged in.
    pub fn told(&self) -> Result<Vec<Vec<u8>>, String> {
        let mut all = vec![];
        while all.len() < 256 && let Some(r) = self.hid.recv(Duration::ZERO)? { all.push(r); }
        Ok(all)
    }
    /// The value in such a message, if it is about this setting.
    pub fn meant(&self, v: &ValueDef, r: &[u8]) -> Option<Val> {
        let reply = self.commands.get(v.get.as_ref()?)?.reply.as_ref()?;
        template::find(reply, r, &args(v, None), false).flatten().map(|raw| from_raw(v, raw))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status { Connecting, Ready, Preview, Problem(String) }

pub enum Event {
    Status(Status),
    Value(String, Val),
    /// Level in dB for a volume.
    Db(String, f64),
    /// Sockets and what is plugged in (only when something changed).
    Jacks(Vec<crate::jacks::Jack>),
    /// The card has no such control.
    Missing(String),
    Failed(String),
}

enum Cmd { ReadAll, Write(String, Val) }

pub struct Session { tx: Sender<Cmd>, pub events: Receiver<Event> }

impl Session {
    /// `values`: the profile's values plus the generated ones for the card's own mixer.
    pub fn open(device: &Device, values: IndexMap<String, ValueDef>, wake: impl Fn() + Send + 'static) -> Session {
        let (tx, rx) = channel();
        let (etx, events) = channel();
        let mut w = Worker { device: device.clone(), values, out: etx, wake: Box::new(wake), hid: None, #[cfg(target_os = "linux")] alsa: None, seen: HashMap::new(), kept: HashMap::new(), failed: None, jacks: None, told: HashMap::new() };
        std::thread::Builder::new().name("device".into()).spawn(move || w.run(rx)).expect("thread");
        let s = Session { tx, events };
        s.refresh();
        s
    }
    pub fn refresh(&self) { let _ = self.tx.send(Cmd::ReadAll); }
    pub fn write(&self, name: &str, v: Val) { let _ = self.tx.send(Cmd::Write(name.into(), v)); }
}

struct Worker {
    device: Device,
    values: IndexMap<String, ValueDef>,
    out: Sender<Event>,
    wake: Box<dyn Fn() + Send>,
    hid: Option<HidLink>,
    #[cfg(target_os = "linux")] alsa: Option<crate::alsa::Alsa>,
    seen: HashMap<String, Val>,
    /// Values the device can't report back: remembered on disk.
    kept: HashMap<String, Val>,
    failed: Option<String>,
    jacks: Option<Vec<crate::jacks::Jack>>,
    /// The device's own settings as last read.
    told: HashMap<String, Val>,
}

impl Worker {
    fn send(&self, e: Event) { let _ = self.out.send(e); (self.wake)(); }
    fn state_file(&self) -> std::path::PathBuf {
        let id: String = self.device.key.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        data_dir().join("state").join(id + ".json")
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        self.kept = load_json(&self.state_file()).unwrap_or_default();
        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(first) => {
                    // Dragging a slider queues many writes: keep only the newest per setting, in order
                    let mut writes: IndexMap<String, Val> = IndexMap::new();
                    let mut read = false;
                    for c in std::iter::once(first).chain(rx.try_iter()) {
                        match c { Cmd::ReadAll => read = true, Cmd::Write(n, v) => { writes.shift_remove(&n); writes.insert(n, v); } }
                    }
                    for (n, v) in writes { self.write(&n, v); }
                    if read { self.read_all(); }
                }
                // other programs change the mixer too: keep up (cheap, no hardware traffic)
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => { self.read_mixer(); self.listen(); }
                Err(_) => return,
            }
        }
    }

    fn open(&mut self) {
        self.failed = None;
        let Some(d) = (!self.device.preview).then_some(&self.device) else { return };
        if self.hid.is_none() && let (Some(p), Some(h)) = (&d.profile, &d.hid) && p.uses("hid") {
            match HidLink::open(p, &h.address) { Ok(l) => self.hid = Some(l), Err(e) => self.failed = Some(e) }
        }
        #[cfg(target_os = "linux")]
        if self.alsa.is_none() && let Some(card) = d.alsa_card {
            match crate::alsa::Alsa::open(card) { Ok(a) => self.alsa = Some(a), Err(e) => self.failed = self.failed.take().or(Some(e)) }
        }
    }

    fn read_all(&mut self) {
        if self.device.preview { self.send(Event::Status(Status::Preview)); return; }
        self.open();
        self.seen.clear();
        for (n, v) in &self.kept { self.send(Event::Value(n.clone(), v.clone())); }
        self.read_mixer();
        let (mut asked, mut got) = (0, 0);
        let names: Vec<_> = self.values.iter().filter(|(_, v)| v.get.is_some()).map(|(n, v)| (n.clone(), v.clone())).collect();
        for (n, v) in names {
            let Some(link) = &self.hid else { break };
            asked += 1;
            match link.read(&v) {
                Ok(Some(x)) => { got += 1; self.told.insert(n.clone(), x.clone()); self.send(Event::Value(n, x)); }
                // a silent device would otherwise block for a second per setting
                Ok(None) => if got == 0 && asked >= 3 { break },
                Err(e) => { self.failed = Some(e); self.hid = None; break; }
            }
        }
        let st = match &self.failed {
            Some(e) => Status::Problem(e.clone()),
            None if asked > 0 && got == 0 => Status::Problem("Connected, but the device isn't answering. Unplug it and plug it back in.".into()),
            None => Status::Ready,
        };
        self.send(Event::Status(st));
    }

    /// Follow changes made on the device itself. Costs nothing while it is silent. A press can change more than the device says, so then everything is read once.
    fn listen(&mut self) {
        let Some(link) = &self.hid else { return };
        let Ok(all) = link.told() else { return }; // unplugged: the device list notices
        let news = all.iter().any(|r| self.values.iter().any(|(n, v)| link.meant(v, r).is_some_and(|x| self.told.get(n).is_some_and(|old| !old.same(&x)))));
        if news { self.read_all(); }
    }

    #[cfg(not(target_os = "linux"))]
    fn read_mixer(&mut self) {}
    #[cfg(target_os = "linux")]
    fn read_mixer(&mut self) {
        let Some(a) = &self.alsa else { return };
        let mut news = vec![];
        if let Some(card) = self.device.alsa_card {
            let j = crate::jacks::of_card(a, card);
            if self.jacks.as_ref() != Some(&j) { news.push(Event::Jacks(j.clone())); self.jacks = Some(j); }
        }
        for (n, v) in &self.values {
            let Some(c) = &v.control else { continue };
            match a.read(c, v.index) {
                Some((x, db)) => if self.seen.get(n) != Some(&x) {
                    news.push(Event::Value(n.clone(), x.clone()));
                    if let Some(db) = db { news.push(Event::Db(n.clone(), db)); }
                    self.seen.insert(n.clone(), x);
                },
                None => if self.seen.insert(n.clone(), Val::Text("missing".into())).is_none() { news.push(Event::Missing(n.clone())); },
            }
        }
        if !news.is_empty() { for e in news { let _ = self.out.send(e); } (self.wake)(); }
    }

    fn write(&mut self, name: &str, value: Val) {
        let Some(v) = self.values.get(name).cloned() else { return };
        if v.remember { self.kept.insert(name.into(), value.clone()); let _ = save_json(&self.state_file(), &self.kept); }
        if self.device.preview { return; }
        if v.control.is_some() {
            #[cfg(target_os = "linux")]
            if let Some(a) = &self.alsa {
                let r = a.write(v.control.as_deref().unwrap(), v.index, &value);
                self.seen.remove(name); // report what the hardware made of it
                if let Err(e) = r { self.send(Event::Failed(e)); }
                self.read_mixer();
            }
            return;
        }
        if self.hid.is_none() { self.open(); }
        self.told.insert(name.into(), value.clone());
        let Some(link) = &self.hid else {
            if let Some(e) = self.failed.clone() { self.send(Event::Failed(e)); }
            return;
        };
        if let Err(e) = link.write(&v, &value) { self.hid = None; self.send(Event::Failed(e.clone())); self.send(Event::Status(Status::Problem(e))); }
    }
}

/// Values of a profile that make sense on this device.

#[cfg(test)]
mod tests {
    use super::*;
    fn output() -> ValueDef {
        serde_json::from_str(r#"{"type":"enum","options":{"Headphones":1,"Speakers":2147483648},"readOptions":{"2":"Speakers","4":"Speakers"}}"#).unwrap()
    }
    #[test]
    fn enum_reads_back_through_read_options() {
        assert_eq!(from_raw(&output(), 4.0), Val::Text("Speakers".into()));
        assert_eq!(from_raw(&output(), 1.0), Val::Text("Headphones".into()));
        assert_eq!(to_raw(&output(), &Val::Text("speakers".into())), Ok(2147483648.0));
        assert!(to_raw(&output(), &Val::Text("Moon".into())).is_err());
    }
}
