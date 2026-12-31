//! The sound outputs of speakers that AudioDeck itself sends to (Chromecast, Sonos, DLNA, AirPlay, groups): made by a small
//! PipeWire that lives exactly as long as the window. Without the window nothing would play what is sent to them, so they go too.

use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

pub const HEAD: &str = "context.properties = { log.level = 0 }\n\
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }\n\
context.modules = [\n  { name = libpipewire-module-rt args = { nice.level = -11 } flags = [ ifexists nofail ] }\n  { name = libpipewire-module-protocol-native }\n  { name = libpipewire-module-client-node }\n  { name = libpipewire-module-adapter }\n";

/// Where settings of such a PipeWire go: gone after a restart of the computer.
pub fn conf(name: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("audiodeck");
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!("{name}.conf")))
}

#[derive(Default)]
pub struct Outputs { tx: Option<Sender<String>>, keeper: Option<std::thread::JoinHandle<()>>, sent: String }
impl Outputs {
    /// `modules`: what should be there; nothing ends it. Cheap to call often.
    pub fn set(&mut self, modules: String) {
        if modules == self.sent { return; }
        if self.tx.is_none() {
            let (tx, rx) = channel();
            // the thread that starts the process has to stay: the system ends the process with it
            self.keeper = std::thread::Builder::new().name("outputs".into()).spawn(move || keep(rx)).ok();
            self.tx = Some(tx);
        }
        if let Some(tx) = &self.tx { let _ = tx.send(modules.clone()); }
        self.sent = modules;
    }
}
impl Drop for Outputs {
    fn drop(&mut self) { self.tx = None; if let Some(k) = self.keeper.take() { let _ = k.join(); } }
}

fn end(child: &mut Option<Child>) {
    let Some(mut c) = child.take() else { return };
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM); }
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(1) { if !matches!(c.try_wait(), Ok(None)) { return; } std::thread::sleep(Duration::from_millis(20)); }
    let _ = c.kill();
    let _ = c.wait();
}

fn keep(rx: Receiver<String>) {
    let (mut child, mut modules): (Option<Child>, String) = (None, String::new());
    let (mut born, mut checked, mut tries) = (Instant::now(), true, 0);
    loop {
        // with nothing to look after it only waits
        let next = if modules.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(Duration::from_secs(2)) };
        match next {
            Ok(m) => { modules = rx.try_iter().last().unwrap_or(m); tries = 0; end(&mut child); }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => { end(&mut child); return; }
        }
        // now and then one doesn't come up, and a fresh start brings it
        if !checked && born.elapsed() > Duration::from_secs(8) {
            checked = true;
            let nodes = crate::system::pipewire_tool("pw-cli").args(["ls", "Node"]).stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            if !nodes.is_empty() && !names(&modules).all(|n| nodes.contains(&format!("\"{n}\""))) && tries < 3 { tries += 1; end(&mut child); }
        }
        // it also ends when the sound server restarts: try again until that is back
        if child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) { child = None; }
        if child.is_none() && !modules.is_empty() { child = start(&modules); (born, checked) = (Instant::now(), false); }
    }
}
fn names(modules: &str) -> impl Iterator<Item = &str> { modules.split("node.name = \"").skip(1).filter_map(|x| x.split('"').next()).filter(|n| n.starts_with("wifi-stream.")) }

fn start(modules: &str) -> Option<Child> {
    let f = conf(&format!("outputs-{}", std::process::id())).ok()?;
    std::fs::write(&f, format!("{HEAD}{modules}]\n")).ok()?;
    let mut c = crate::system::pipewire();
    c.arg("-c").arg(&f).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
    let child = c.spawn().ok();
    // it has read its settings by then
    std::thread::sleep(Duration::from_millis(500));
    let _ = std::fs::remove_file(f);
    child
}

#[cfg(test)]
mod tests {
    /// The outputs are there while it lives, and nothing is left afterwards. Silent; needs PipeWire: `cargo test outputs -- --ignored`
    #[test]
    #[ignore]
    fn they_come_and_go() {
        let t = crate::net::Target { used: crate::net::Use::Output, kind: "chromecast".into(), name: "Pretend".into(), ip: "192.0.2.1".into(), ..Default::default() };
        let there = |want: bool| (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let o = std::process::Command::new("pactl").args(["list", "short", "sinks"]).output().unwrap();
            String::from_utf8_lossy(&o.stdout).contains(&t.node()) == want
        });
        let mut o = super::Outputs::default();
        o.set(crate::net::pipewire_modules(std::slice::from_ref(&t), false));
        assert!(there(true));
        o.set(String::new());
        assert!(there(false));
        o.set(crate::net::pipewire_modules(std::slice::from_ref(&t), false));
        assert!(there(true));
        drop(o);
        assert!(there(false));
    }
}
