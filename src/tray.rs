//! The tray icon: `audiodeck --tray`, a small process apart from the window.
//! It is there unless it is switched off in Settings. It starts with the computer, without opening the window; a click on the icon opens AudioDeck.
//! Closing the window leaves the icon, and the tray process does nothing until it is clicked.
use std::{path::PathBuf, process::{Command, Stdio}};

/// Switched off. A file, so the tray process and the window see it even in different sandboxes.
fn off() -> PathBuf { crate::profile::data_dir().join("tray.off") }
/// Whether starting with the computer was last asked for ("1") or not, so the system is only asked when that changes.
fn login() -> PathBuf { crate::profile::data_dir().join("login") }
/// Everything of AudioDeck is to end, until it is opened again.
fn ending() -> PathBuf { crate::profile::data_dir().join("quit") }
pub fn quitting() -> bool { ending().exists() }
/// AudioDeck starts: an earlier "Quit" is over.
pub fn awake() { let _ = std::fs::remove_file(ending()); }
/// "Quit AudioDeck": the open window, the effects and the tray icon see the file and end by themselves.
fn quit() {
    let _ = std::fs::write(ending(), "");
    #[cfg(target_os = "linux")]
    crate::effects::rest();
}
fn lock_file() -> PathBuf { crate::profile::data_dir().join("tray.lock") }
pub fn on() -> bool { !off().exists() }

fn lock() -> Option<std::fs::File> {
    std::fs::create_dir_all(crate::profile::data_dir()).ok()?;
    let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(lock_file()).ok()?;
    f.try_lock().ok().map(|_| f)
}
fn running() -> bool { lock().is_none() }

/// Held by the open window, so a click on the icon doesn't open a second one.
pub fn window_lock() -> Option<std::fs::File> {
    std::fs::create_dir_all(crate::profile::data_dir()).ok()?;
    let f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(crate::profile::data_dir().join("window.lock")).ok()?;
    f.try_lock().ok().map(|_| f)
}

/// The Settings switch.
pub fn set(want: bool) {
    let _ = std::fs::create_dir_all(crate::profile::data_dir());
    if want { let _ = std::fs::remove_file(off()); } else { let _ = std::fs::write(off(), ""); }
    autostart();
    if want { start(); } // switched off: the tray process sees the file gone and ends
}

/// When the window opens: bring the icon back if it should be there.
pub fn ensure() {
    if on() && !running() { start(); }
    if std::fs::read_to_string(login()).ok().as_deref() != Some(if wanted() { "1" } else { "0" }) { autostart(); }
}
/// Whether AudioDeck has something to do from login on.
fn wanted() -> bool {
    #[cfg(target_os = "linux")]
    if crate::effects::flatpak() && crate::effects::wanted() { return true; }
    on()
}

fn start() {
    let Ok(exe) = crate::profile::program() else { return };
    let mut c = Command::new(exe);
    c.arg("--tray").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::setsid(); Ok(()) }); }
    let _ = crate::apart(c);
}

/// Opens the window, unless it is open already.
fn open_window() {
    if window_lock().is_none() { return; }
    let Ok(exe) = crate::profile::program() else { return };
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::setsid(); Ok(()) }); }
    let _ = crate::apart(c);
}

/// `audiodeck --tray`: shows the icon until the switch is turned off.
pub fn run() -> i32 {
    let Some(_lock) = lock() else { return 0 };
    if !on() { return 0; }
    #[cfg(target_os = "linux")]
    { linux::run() }
    #[cfg(windows)]
    { windows_tray::run() }
    #[cfg(not(any(target_os = "linux", windows)))]
    { 0 }
}

/// `audiodeck --background`, what the computer starts at login: the effects (if on) and the tray icon (if on).
pub fn background() -> i32 {
    awake();
    #[cfg(target_os = "linux")]
    if crate::effects::flatpak() && crate::effects::wanted() { // elsewhere systemd starts them
        if let Ok(exe) = crate::profile::program() {
            let mut c = Command::new(exe);
            c.arg("--effects").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            unsafe { std::os::unix::process::CommandExt::pre_exec(&mut c, || { libc::setsid(); Ok(()) }); }
            let _ = crate::apart(c);
        }
    }
    #[cfg(windows)]
    if !on() && windows_tray::started_at_login() { return 0; }
    if on() { run() } else { 0 }
}

#[cfg(windows)]
pub fn started_by_windows() -> bool { windows_tray::started_at_login() }

/// Starts AudioDeck at login when the tray icon or the effects need it, and not otherwise.
pub fn autostart() {
    #[cfg(target_os = "linux")]
    {
        let want = wanted();
        std::thread::spawn(move || match linux::login_start(want) { Ok(()) => told(want), Err(e) => eprintln!("start at login: {e}") });
    }
    #[cfg(windows)]
    { windows_tray::login_start(on()); told(on()); }
}
fn told(want: bool) { let _ = std::fs::create_dir_all(crate::profile::data_dir()); let _ = std::fs::write(login(), if want { "1" } else { "0" }); }

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::HashMap;
    use zbus::{blocking::{Connection, Proxy}, zvariant::{OwnedObjectPath, OwnedValue, Value}};

    pub fn login_start(on: bool) -> zbus::Result<()> {
        if !crate::effects::flatpak() {
            // outside a Flatpak: the desktop's own autostart folder
            let home = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).unwrap_or_default();
            let f = home.join("autostart/org.audiodeck.AudioDeck.desktop");
            if on {
                let exe = crate::profile::program().map(|p| p.display().to_string()).unwrap_or_else(|_| "audiodeck".into());
                let _ = std::fs::create_dir_all(f.parent().unwrap_or(&home));
                let _ = std::fs::write(&f, format!("[Desktop Entry]\nType=Application\nName=AudioDeck\nExec=\"{exe}\" --background\nIcon=org.audiodeck.AudioDeck\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"));
            } else { let _ = std::fs::remove_file(&f); }
            return Ok(());
        }
        let bus = Connection::session()?;
        let me = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let token = format!("audiodeckbg{}", on as u8);
        let request = Proxy::new(&bus, "org.freedesktop.portal.Desktop", format!("/org/freedesktop/portal/desktop/request/{me}/{token}"), "org.freedesktop.portal.Request")?;
        let mut answers = request.receive_signal("Response")?;
        let portal = Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Background")?;
        let options: HashMap<&str, Value> = [("handle_token", Value::from(token)), ("reason", Value::from("Keep AudioDeck's tray icon and sound effects on")), ("autostart", Value::from(on)),
            ("commandline", Value::from(vec!["audiodeck", "--background"]))].into();
        let _: OwnedObjectPath = portal.call("RequestBackground", &("", options))?;
        answers.next(); // the request is dropped if we leave before it is answered
        Ok(())
    }

    /// The icon as the tray wants it: width, height, and ARGB in network byte order.
    fn pixmaps() -> Vec<(i32, i32, Vec<u8>)> {
        let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon.png")) else { return vec![] };
        [22u32, 32, 48, 64].iter().map(|&s| {
            let small = image::imageops::resize(&img.to_rgba8(), s, s, image::imageops::FilterType::Lanczos3);
            (s as i32, s as i32, small.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect())
        }).collect()
    }

    struct Item { pixmaps: Vec<(i32, i32, Vec<u8>)> }
    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl Item {
        #[zbus(property)] fn category(&self) -> &str { "Hardware" }
        #[zbus(property)] fn id(&self) -> &str { "audiodeck" }
        #[zbus(property)] fn title(&self) -> &str { "AudioDeck" }
        #[zbus(property)] fn status(&self) -> &str { "Active" }
        #[zbus(property)] fn icon_name(&self) -> &str { "org.audiodeck.AudioDeck" }
        #[zbus(property)] fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> { self.pixmaps.clone() }
        #[zbus(property)] fn tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) { (String::new(), vec![], "AudioDeck".into(), String::new()) }
        #[zbus(property)] fn item_is_menu(&self) -> bool { false }
        #[zbus(property)] fn menu(&self) -> OwnedObjectPath { OwnedObjectPath::try_from("/MenuBar").unwrap() }
        fn activate(&self, _x: i32, _y: i32) { open_window(); }
        fn secondary_activate(&self, _x: i32, _y: i32) { open_window(); }
        fn context_menu(&self, _x: i32, _y: i32) {}
        fn scroll(&self, _delta: i32, _orientation: &str) {}
    }

    const OPEN: i32 = 1;
    const REMOVE: i32 = 3;
    const QUIT: i32 = 4;
    const ALL: [i32; 4] = [OPEN, 2, REMOVE, QUIT];
    type Props = HashMap<String, OwnedValue>;
    fn props(id: i32) -> Props {
        let mut m = Props::new();
        let mut put = |k: &str, v: Value| { if let Ok(v) = OwnedValue::try_from(v) { m.insert(k.into(), v); } };
        match id {
            0 => put("children-display", Value::from("submenu")),
            OPEN => put("label", Value::from("Open AudioDeck")),
            2 => put("type", Value::from("separator")),
            REMOVE => put("label", Value::from("Remove from the tray")),
            QUIT => put("label", Value::from("Quit AudioDeck")),
            _ => {}
        }
        m
    }
    struct Menu;
    #[zbus::interface(name = "com.canonical.dbusmenu")]
    impl Menu {
        #[zbus(property)] fn version(&self) -> u32 { 3 }
        #[zbus(property)] fn text_direction(&self) -> &str { "ltr" }
        #[zbus(property)] fn status(&self) -> &str { "normal" }
        #[zbus(property)] fn icon_theme_path(&self) -> Vec<String> { vec![] }
        fn get_layout(&self, parent: i32, _depth: i32, _names: Vec<String>) -> (u32, (i32, Props, Vec<OwnedValue>)) {
            let children = if parent == 0 {
                ALL.iter().filter_map(|&i| OwnedValue::try_from(Value::from((i, props(i), Vec::<Value>::new()))).ok()).collect()
            } else { vec![] };
            (1, (parent, props(parent), children))
        }
        fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Props)> {
            let ids = if ids.is_empty() { [0].into_iter().chain(ALL).collect() } else { ids };
            ids.into_iter().map(|i| (i, props(i))).collect()
        }
        fn get_property(&self, id: i32, name: &str) -> OwnedValue {
            props(id).remove(name).unwrap_or_else(|| OwnedValue::from(0i32))
        }
        fn event(&self, id: i32, event: &str, _data: Value<'_>, _time: u32) { if event == "clicked" { clicked(id); } }
        fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
            for (id, e, _, _) in &events { if e == "clicked" { clicked(*id); } }
            vec![]
        }
        fn about_to_show(&self, _id: i32) -> bool { false }
        fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) { (vec![], vec![]) }
    }
    fn clicked(id: i32) {
        match id {
            OPEN => open_window(),
            // the loop below sees it and ends
            REMOVE => { let _ = std::fs::write(off(), ""); autostart(); }
            QUIT => quit(),
            _ => {}
        }
    }

    pub fn run() -> i32 {
        let Ok(bus) = zbus::blocking::connection::Builder::session().and_then(|b| b.serve_at("/StatusNotifierItem", Item { pixmaps: pixmaps() })).and_then(|b| b.serve_at("/MenuBar", Menu)).and_then(|b| b.build()) else { return 1 };
        let register = |bus: &Connection| -> zbus::Result<()> {
            let name = bus.unique_name().map(|n| n.to_string()).unwrap_or_default();
            let watcher = Proxy::new(bus, "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.kde.StatusNotifierWatcher")?;
            watcher.call::<_, _, ()>("RegisterStatusNotifierItem", &(name,))
        };
        let _ = register(&bus);
        // the desktop's tray can restart (or come later): register again when it does
        let b = bus.clone();
        std::thread::spawn(move || {
            let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&b) else { return };
            let Ok(changes) = dbus.receive_name_owner_changed() else { return };
            for c in changes {
                if c.args().is_ok_and(|a| a.name() == "org.kde.StatusNotifierWatcher" && a.new_owner().is_some()) { let _ = register(&b); }
            }
        });
        // until it is switched off, or everything ends
        while on() && !quitting() { std::thread::sleep(std::time::Duration::from_secs(1)); }
        // starting at login may be changing just now
        let begin = std::time::Instant::now();
        while !on() && std::fs::read_to_string(login()).is_ok_and(|x| x != if wanted() { "1" } else { "0" }) && begin.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(100)); }
        0
    }
}

#[cfg(windows)]
mod windows_tray {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use windows::{core::{w, HSTRING, PCWSTR}, Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::{Shell::*, WindowsAndMessaging::*}}};
    const CALLBACK: u32 = WM_APP + 1;
    const OPEN: usize = 1;
    const REMOVE: usize = 2;
    const QUIT: usize = 3;
    const TIMER: usize = 7;

    fn packaged() -> bool { crate::profile::store_dir().is_some() }

    /// Started by Windows at login (the Store app's startup task), not by a click.
    pub fn started_at_login() -> bool {
        use windows::ApplicationModel::{Activation::ActivationKind, AppInstance};
        packaged() && AppInstance::GetActivatedEventArgs().ok().and_then(|a| a.Kind().ok()) == Some(ActivationKind::StartupTask)
    }

    pub fn login_start(on: bool) {
        if packaged() {
            // the Store app: the startup task in its manifest
            std::thread::spawn(move || {
                use windows::ApplicationModel::StartupTask;
                let Ok(task) = StartupTask::GetAsync(&HSTRING::from("AudioDeckTray")).and_then(|t| t.join()) else { return };
                if on { let _ = task.RequestEnableAsync().and_then(|t| t.join()); } else { let _ = task.Disable(); }
            });
            return;
        }
        // a portable app leaves nothing behind on the PC, so it doesn't start with it
        if crate::profile::portable_dir().is_some() { return; }
        // the user's Run key
        use windows::Win32::System::Registry::*;
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        unsafe {
            let mut h = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, key, None, KEY_SET_VALUE, &mut h).is_err() { return; }
            if on {
                let exe = crate::profile::program().map(|p| p.display().to_string()).unwrap_or_default();
                let v: Vec<u16> = format!("\"{exe}\" --background").encode_utf16().chain([0]).collect();
                let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
                let _ = RegSetValueExW(h, w!("AudioDeck"), None, REG_SZ, Some(bytes));
            } else { let _ = RegDeleteValueW(h, w!("AudioDeck")); }
            let _ = RegCloseKey(h);
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            CALLBACK => match (lp.0 as u32) & 0xffff {
                WM_LBUTTONUP => { open_window(); LRESULT(0) }
                WM_RBUTTONUP => unsafe {
                    let Ok(menu) = CreatePopupMenu() else { return LRESULT(0) };
                    let _ = AppendMenuW(menu, MF_STRING, OPEN, w!("Open AudioDeck"));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    let _ = AppendMenuW(menu, MF_STRING, REMOVE, w!("Remove from the tray"));
                    let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("Quit AudioDeck"));
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let pick = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None);
                    let _ = DestroyMenu(menu);
                    match pick.0 as usize {
                        OPEN => open_window(),
                        REMOVE => { let _ = std::fs::write(off(), ""); autostart(); let _ = DestroyWindow(hwnd); }
                        QUIT => { quit(); let _ = DestroyWindow(hwnd); }
                        _ => {}
                    }
                    LRESULT(0)
                },
                _ => LRESULT(0),
            },
            // switched off in Settings, or everything ends
            WM_TIMER => { if !on() || quitting() { unsafe { let _ = DestroyWindow(hwnd); } } else if !SHOWN.load(Relaxed) { show(hwnd); } LRESULT(0) }
            // the taskbar started, or started again: its icons are gone then
            _ if msg == TASKBAR.load(Relaxed) && msg != 0 => { show(hwnd); LRESULT(0) }
            WM_DESTROY => unsafe { PostQuitMessage(0); LRESULT(0) },
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    /// At login the taskbar may not be there yet: the timer then tries again.
    static SHOWN: AtomicBool = AtomicBool::new(false);
    static TASKBAR: AtomicU32 = AtomicU32::new(0);
    fn data(hwnd: HWND) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() } }
    fn show(hwnd: HWND) {
        unsafe {
            let Ok(inst) = GetModuleHandleW(None) else { return };
            let size = GetSystemMetrics(SM_CXSMICON);
            // shared: Windows loads it once and frees it itself
            let icon = LoadImageW(Some(inst.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default();
            let mut d = NOTIFYICONDATAW { uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: CALLBACK, hIcon: icon, ..data(hwnd) };
            for (i, c) in "AudioDeck".encode_utf16().enumerate() { d.szTip[i] = c; }
            SHOWN.store(Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool(), Relaxed);
        }
    }

    pub fn run() -> i32 {
        unsafe {
            let Ok(inst) = GetModuleHandleW(None) else { return 1 };
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("AudioDeckTray"), ..Default::default() };
            RegisterClassW(&class);
            let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("AudioDeckTray"), w!("AudioDeck"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(inst.into()), None) else { return 1 };
            // a hidden window of its own kind: message-only ones never hear of a new taskbar
            TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
            show(hwnd);
            SetTimer(Some(hwnd), TIMER, 2000, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
        }
        0
    }
}
