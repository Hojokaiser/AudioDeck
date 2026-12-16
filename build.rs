//! The version, and for Windows the icon and version in AudioDeck.exe.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=VERSION");
    // year.month.day.hour.minute of the build, written by package.sh
    let v = fs::read_to_string("VERSION").expect("VERSION").trim().to_string();
    println!("cargo:rustc-env=AUDIODECK_VERSION={v}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icon.ico");
    // Windows wants up to four plain numbers: year, month and day, hour and minute
    let d: Vec<u32> = v.split('.').map(|x| x.parse().expect("VERSION")).collect();
    let n = format!("{},{},{},0", d[0], d[1] * 100 + d[2], d[3] * 100 + d[4]);
    let rc = out.join("app.rc");
    fs::write(&rc, format!("1 ICON \"{}\"\n1 VERSIONINFO\nFILEVERSION {n}\nPRODUCTVERSION {n}\nBEGIN\nBLOCK \"StringFileInfo\" BEGIN BLOCK \"040904b0\" BEGIN\nVALUE \"FileDescription\", \"AudioDeck\"\nVALUE \"ProductName\", \"AudioDeck\"\nVALUE \"FileVersion\", \"{v}\"\nVALUE \"ProductVersion\", \"{v}\"\nEND END\nBLOCK \"VarFileInfo\" BEGIN VALUE \"Translation\", 0x409, 1200 END\nEND\n",
        icon.display().to_string().replace('\\', "/"))).unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let res = out.join(if msvc { "app.res" } else { "app.o" });
    // MinGW has windres, Visual Studio rc.exe; without either the program just has no icon
    let tools: &[&str] = if msvc { &["rc", "llvm-rc"] } else { &["x86_64-w64-mingw32-windres", "windres", "llvm-windres"] };
    let made = tools.iter().any(|t| {
        let mut c = Command::new(t);
        if msvc { c.arg("/fo").arg(&res).arg(&rc); } else { c.arg("-O").arg("coff").arg(&rc).arg(&res); }
        c.status().is_ok_and(|s| s.success())
    });
    if made { println!("cargo:rustc-link-arg-bins={}", res.display()); } else { println!("cargo:warning=no resource compiler found: AudioDeck.exe gets no icon"); }
}
