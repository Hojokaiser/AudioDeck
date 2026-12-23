//! The version, and for Windows the icon and version in AudioDeck.exe.
use std::{env, fs, io::Write, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=VERSION");
    // year.month.day.hour.minute of the build, written by package.sh
    let v = fs::read_to_string("VERSION").expect("VERSION").trim().to_string();
    println!("cargo:rustc-env=AUDIODECK_VERSION={v}");
    // the fonts take half the space packed
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    for n in ["Inter-Regular.ttf", "Inter-SemiBold.ttf", "Inter-Bold.ttf", "mdi.ttf", "mdi.txt"] {
        let from = format!("assets/fonts/{n}");
        println!("cargo:rerun-if-changed={from}");
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
        let file = fs::read(&from).expect(&from);
        z.write_all(&if n.ends_with(".ttf") { without_names(&file) } else { file }).unwrap();
        fs::write(out.join(format!("{n}.z")), z.finish().unwrap()).unwrap();
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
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

/// A font without the names of its glyphs (table "post"), which only printing needs.
fn without_names(f: &[u8]) -> Vec<u8> {
    let u32_at = |at: usize| u32::from_be_bytes(f[at..at + 4].try_into().unwrap()) as usize;
    let tables = u16::from_be_bytes([f[4], f[5]]) as usize;
    let mut head = f[..12 + tables * 16].to_vec();
    let mut body = vec![];
    for t in (0..tables).map(|i| 12 + i * 16) {
        let (from, mut len) = (u32_at(t + 8), u32_at(t + 12));
        let mut data = f[from..from + len].to_vec();
        if &f[t..t + 4] == b"post" { data.truncate(32); data[..4].copy_from_slice(&0x0003_0000u32.to_be_bytes()); len = 32; }
        head[t + 8..t + 12].copy_from_slice(&((12 + tables * 16 + body.len()) as u32).to_be_bytes());
        head[t + 12..t + 16].copy_from_slice(&(len as u32).to_be_bytes());
        data.resize(len.next_multiple_of(4), 0);
        body.extend(data);
    }
    head.extend(body);
    head
}
