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
/// Opens the system's own password prompt. An error means: show the manual steps.
#[cfg(target_os = "linux")]
pub fn grant(d: &Detected) -> Result<(), String> {
    const CLOSED: &str = "You closed the password prompt.";
    const NONE: &str = "Your system didn't show a password prompt.";
    let s = script(d, false).ok_or("unknown device")?;
    if std::path::Path::new("/.flatpak-info").exists() {
        return match through_systemd(&s) {
            Ok(()) => {
                // the command runs after the answer: give it a moment
                for _ in 0..25 { if allowed(d) { return Ok(()); } std::thread::sleep(std::time::Duration::from_millis(200)); }
                Err("The permission was added, but the device doesn't answer yet. Unplug it and plug it back in.".into())
            }
            Err(zbus::Error::MethodError(n, ..)) if n.contains("AccessDenied") || n.contains("NotAuthorized") || n.contains("InteractiveAuthorizationRequired") => Err(CLOSED.into()),
            Err(e) => { eprintln!("permission: {e}"); Err(NONE.into()) }
        };
    }
    match std::process::Command::new("pkexec").args(["sh", "-c", &s]).stdin(std::process::Stdio::null()).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) if o.status.code() == Some(126) => Err(CLOSED.into()),
        _ => Err(NONE.into()),
    }
}
/// A Flatpak can't start pkexec. It asks systemd to run the one command instead, and systemd asks for the password.
#[cfg(target_os = "linux")]
fn through_systemd(script: &str) -> zbus::Result<()> {
    use zbus::{blocking::{Connection, Proxy}, proxy::MethodFlags, zvariant::{OwnedObjectPath, Value}};
    let bus = Connection::system()?;
    let systemd = Proxy::new(&bus, "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager")?;
    let run = vec![("/bin/sh", vec!["sh", "-c", script], false)];
    let unit: Vec<(&str, Value)> = vec![("Description", "AudioDeck: allow a USB sound device".into()), ("Type", "oneshot".into()), ("CollectMode", "inactive-or-failed".into()), ("ExecStart", Value::from(run))];
    let more: Vec<(&str, Vec<(&str, Value)>)> = vec![];
    let _: Option<OwnedObjectPath> = systemd.call_with_flags("StartTransientUnit", MethodFlags::AllowInteractiveAuth.into(), &("audiodeck-device-access.service", "replace", unit, more))?;
    Ok(())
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
