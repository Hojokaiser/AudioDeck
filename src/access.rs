//! Permission to change a USB device's settings on Linux (a udev rule for the person at the computer).

use crate::detect::Detected;

/// Built here from the device's ids, never from text in a profile: profiles come from other people and this runs as administrator.
pub fn rule(d: &Detected) -> Option<String> {
    let id = |s: &Option<String>| s.as_ref().map(|s| s.to_lowercase()).filter(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let (v, p) = (id(&d.vid)?, id(&d.pid)?);
    Some(format!("SUBSYSTEM==\"hidraw\", ATTRS{{idVendor}}==\"{v}\", ATTRS{{idProduct}}==\"{p}\", TAG+=\"uaccess\""))
}
pub fn script(d: &Detected, sudo: bool) -> Option<String> {
    let r = rule(d)?;
    let s = if sudo { "sudo " } else { "" };
    let file = format!("/etc/udev/rules.d/70-audiodeck-{}-{}.rules", d.vid.as_ref()?.to_lowercase(), d.pid.as_ref()?.to_lowercase());
    Some(format!("echo '{r}' | {s}tee {file} >/dev/null && {s}udevadm control --reload-rules && {s}udevadm trigger --subsystem-match=hidraw --action=change"))
}
#[cfg(target_os = "linux")]
const CLOSED: &str = "You closed the password prompt.";
#[cfg(target_os = "linux")]
const NONE: &str = "Your system didn't show a password prompt.";
#[cfg(target_os = "linux")]
fn in_flatpak() -> bool { std::path::Path::new("/.flatpak-info").exists() }

/// Opens the system's own password prompt. An error means: show the manual steps.
#[cfg(target_os = "linux")]
pub fn grant(d: &Detected) -> Result<(), String> {
    let s = script(d, false).ok_or("unknown device")?;
    if in_flatpak() {
        through_systemd("allow a USB sound device", &s, None)?;
        // the command runs after the answer: give it a moment
        for _ in 0..25 { if allowed(d) { return Ok(()); } std::thread::sleep(std::time::Duration::from_millis(200)); }
        return Err("The permission was added, but the device doesn't answer yet. Unplug it and plug it back in.".into());
    }
    match std::process::Command::new("pkexec").args(["sh", "-c", &s]).stdin(std::process::Stdio::null()).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) if o.status.code() == Some(126) => Err(CLOSED.into()),
        _ => Err(NONE.into()),
    }
}

/// What goes over one USB bus, from the kernel's own monitor. Only an administrator may see that, so the system asks for the password.
/// The helper can only write into this pipe. It ends when the pipe is closed, and after half an hour in any case.
#[cfg(target_os = "linux")]
pub fn usb_traffic(bus: u8) -> Result<std::io::PipeReader, String> {
    use std::io::Read;
    let (mut read, write) = std::io::pipe().map_err(|e| e.to_string())?;
    let s = format!("modprobe usbmon && test -c /dev/usbmon{bus} && echo READY && exec timeout 1800 cat /dev/usbmon{bus}");
    let mut child = None;
    if in_flatpak() { through_systemd("watch a USB sound device", &s, Some(write.into()))?; } else {
        child = Some(std::process::Command::new("pkexec").args(["sh", "-c", &s]).stdin(std::process::Stdio::null()).stdout(write).spawn().map_err(|_| NONE)?);
    }
    let mut hello = [0; 6];
    let ok = read.read_exact(&mut hello).is_ok() && &hello == b"READY\n";
    if let Some(mut c) = child {
        if !ok { return Err(if c.wait().is_ok_and(|s| s.code() == Some(126)) { CLOSED.into() } else { "This Linux can't watch USB traffic: its kernel lacks the \"usbmon\" module.".into() }); }
        std::thread::spawn(move || c.wait());
    }
    if ok { Ok(read) } else { Err("This Linux can't watch USB traffic: its kernel lacks the \"usbmon\" module.".into()) }
}

/// A Flatpak can't start pkexec. It asks systemd to run the one command instead, and systemd asks for the password.
#[cfg(target_os = "linux")]
fn through_systemd(what: &str, script: &str, output: Option<std::os::fd::OwnedFd>) -> Result<(), String> {
    use zbus::{blocking::{Connection, Proxy}, proxy::MethodFlags, zvariant::{Fd, OwnedObjectPath, Value}};
    let call = || -> zbus::Result<()> {
        let bus = Connection::system()?;
        let systemd = Proxy::new(&bus, "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager")?;
        let run = vec![("/bin/sh", vec!["sh", "-c", script], false)];
        let mut unit: Vec<(&str, Value)> = vec![("Description", format!("AudioDeck: {what}").into()), ("Type", if output.is_some() { "exec" } else { "oneshot" }.into()), ("CollectMode", "inactive-or-failed".into()), ("ExecStart", Value::from(run))];
        if let Some(fd) = output { unit.push(("StandardOutputFileDescriptor", Value::Fd(Fd::from(fd)))); }
        let more: Vec<(&str, Vec<(&str, Value)>)> = vec![];
        let name = format!("audiodeck-{}-{}.service", what.split(' ').next().unwrap_or(""), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()));
        let _: Option<OwnedObjectPath> = systemd.call_with_flags("StartTransientUnit", MethodFlags::AllowInteractiveAuth.into(), &(name, "replace", unit, more))?;
        Ok(())
    };
    call().map_err(|e| match e {
        zbus::Error::MethodError(n, ..) if n.contains("AccessDenied") || n.contains("NotAuthorized") || n.contains("InteractiveAuthorizationRequired") => CLOSED.into(),
        e => { eprintln!("permission: {e}"); NONE.into() }
    })
}
/// Can we open the device for writing?
#[cfg(target_os = "linux")]
pub fn allowed(d: &Detected) -> bool { std::fs::OpenOptions::new().read(true).write(true).open(&d.address).is_ok() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_hex_ids_reach_the_shell() {
        let d = |v: &str| Detected { vid: Some(v.into()), pid: Some("323A".into()), ..Default::default() };
        assert!(script(&d("041E"), true).unwrap().contains("==\"041e\""));
        assert!(script(&d("'; rm"), true).is_none());
    }
}
