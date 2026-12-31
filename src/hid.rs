//! Raw HID access to a USB sound card's control interface.

use std::fs::{File, OpenOptions};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::Arc;
use std::time::Duration;

pub struct Hid {
    file: File,
    input: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    /// what `turn` locks; None only if Windows allows no file for it
    queue: Option<File>,
    #[cfg(windows)] reader: std::sync::Arc<File>,
}

impl Hid {
    pub fn open(address: &str) -> Result<Hid, String> {
        let open = || OpenOptions::new().read(true).write(true).open(address).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => "Permission needed. Open \"Device access\" to allow AudioDeck to control this device.".to_string(),
            _ => format!("Can't open the control interface: {e}"),
        });
        let file = open()?;
        // Windows serialises I/O on one handle, so a waiting read would block writes: use a second handle.
        let reader = Arc::new(open()?);
        // Linux locks the device itself, so it counts across sandboxes; Windows can only lock a real file
        #[cfg(unix)]
        let queue = open().ok();
        #[cfg(windows)]
        let queue = OpenOptions::new().create(true).write(true).truncate(false).open(std::env::temp_dir().join("audiodeck-device.lock")).ok();
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, input) = channel();
        let (r, s) = (reader.clone(), stop.clone());
        std::thread::Builder::new().name("hid read".into()).spawn(move || {
            let mut buf = [0u8; 1024];
            while !s.load(Ordering::Relaxed) {
                match read(&r, &mut buf) {
                    Some(0) => {}
                    Some(n) => if tx.send(report(&buf[..n])).is_err() { break },
                    None => break,
                }
            }
        }).map_err(|e| e.to_string())?;
        Ok(Hid { file, input, stop, queue, #[cfg(windows)] reader })
    }

    /// Waits until no other AudioDeck window talks to the device, and keeps them waiting until this is dropped.
    /// A Sound Blaster X7 asked by several at once stops answering until it is switched off and on.
    pub fn turn(&self) -> Turn<'_> { Turn::wait(self.queue.as_ref()) }

    /// `report[0]` is the report id (0 for devices without numbered reports).
    pub fn send(&self, report: &[u8]) -> Result<(), String> { send(&self.file, report).map_err(|e| {
        #[cfg(target_os = "linux")]
        if matches!(e.raw_os_error(), Some(libc::EPROTO | libc::ETIMEDOUT)) { return "The device stopped answering. Switch it off and on again.".into(); }
        format!("The device didn't accept the command: {e}")
    }) }

    /// Next input report, or None on timeout.
    pub fn recv(&self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        match self.input.recv_timeout(wait) {
            Ok(r) => Ok(Some(r)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err("The device was unplugged".into()),
        }
    }
    pub fn drain(&self) { while self.input.try_recv().is_ok() {} }
}

pub struct Turn<'a>(Option<&'a File>);
impl<'a> Turn<'a> { fn wait(f: Option<&'a File>) -> Turn<'a> { Turn(f.filter(|f| f.lock().is_ok())) } }
impl Drop for Turn<'_> { fn drop(&mut self) { if let Some(f) = self.0 { let _ = f.unlock(); } } }

impl Drop for Hid {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            unsafe { let _ = windows::Win32::System::IO::CancelIoEx(windows::Win32::Foundation::HANDLE(self.reader.as_raw_handle()), None); }
        }
    }
}

#[cfg(unix)]
fn read(f: &File, buf: &mut [u8]) -> Option<usize> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // wake up regularly to notice that the device was closed
    match unsafe { libc::poll(&mut p, 1, 250) } {
        0 => Some(0),
        n if n < 0 => Some(0),
        _ if p.revents & libc::POLLIN != 0 => { let mut f = f; f.read(buf).ok().filter(|n| *n > 0) }
        _ => None, // unplugged
    }
}
/// Linux leaves out the report id of unnumbered reports; add 0 so replies look the same as on Windows.
#[cfg(unix)]
fn report(b: &[u8]) -> Vec<u8> { [&[0], b].concat() }

#[cfg(unix)]
fn send(f: &File, report: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    // HIDIOCSOUTPUT (kernel 5.11+): SET_REPORT on the control endpoint, the same path as HidD_SetOutputReport
    let req = (3u64 << 30) | ((report.len() as u64) << 16) | ((b'H' as u64) << 8) | 0x0B;
    if unsafe { libc::ioctl(f.as_raw_fd(), req as _, report.as_ptr()) } >= 0 { return Ok(()); }
    let err = std::io::Error::last_os_error();
    if !matches!(err.raw_os_error(), Some(libc::ENOTTY | libc::EINVAL)) { return Err(err); }
    let mut w = f;
    w.write_all(report)
}

#[cfg(windows)]
fn read(f: &File, buf: &mut [u8]) -> Option<usize> { use std::io::Read; let mut f = f; f.read(buf).ok() }
#[cfg(windows)]
fn report(b: &[u8]) -> Vec<u8> { b.to_vec() }
#[cfg(windows)]
fn send(f: &File, report: &[u8]) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Devices::HumanInterfaceDevice::HidD_SetOutputReport, Foundation::HANDLE};
    let ok = unsafe { HidD_SetOutputReport(HANDLE(f.as_raw_handle()), report.as_ptr() as _, report.len() as u32) };
    if ok { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Every present HID interface path, e.g. \\?\hid#vid_041e&pid_323a&mi_04#...
#[cfg(windows)]
pub fn interfaces() -> Vec<String> {
    use windows::Win32::Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::HidD_GetHidGuid};
    use windows::core::PCWSTR;
    unsafe {
        let guid = HidD_GetHidGuid();
        let mut len = 0u32;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || len <= 1 { return vec![]; }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS { return vec![]; }
        buf.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_take_turns() {
        let path = std::env::temp_dir().join(format!("audiodeck-turn-{}", std::process::id()));
        let busy = Arc::new(AtomicBool::new(false));
        let all: Vec<_> = (0..6).map(|_| {
            let (path, busy) = (path.clone(), busy.clone());
            std::thread::spawn(move || {
                let f = OpenOptions::new().create(true).write(true).truncate(false).open(path).unwrap();
                for _ in 0..10 {
                    let _turn = Turn::wait(Some(&f));
                    assert!(!busy.swap(true, Ordering::SeqCst), "two at once");
                    std::thread::sleep(Duration::from_millis(1));
                    busy.store(false, Ordering::SeqCst);
                }
            })
        }).collect();
        for t in all { t.join().unwrap(); }
        let _ = std::fs::remove_file(path);
    }
}
