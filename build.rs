//! The version, and for Windows the icon and version in AudioDeck.exe.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=VERSION");
    // year.month.day.hour.minute of the build, written by package.sh
    let v = fs::read_to_string("VERSION").expect("VERSION").trim().to_string();
    println!("cargo:rustc-env=AUDIODECK_VERSION={v}");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    // who made it, sealed; without the file the program says that it was changed, see src/credit.rs
    println!("cargo:rerun-if-changed=credit");
    for n in ["credit.txt", "credit.key"] { fs::write(out.join(n), fs::read(format!("credit/{n}")).unwrap_or_default()).unwrap(); }
    // the fonts take half the space packed
    for n in ["Inter-Regular.ttf", "Inter-SemiBold.ttf", "Inter-Bold.ttf", "mdi.ttf", "mdi.txt"] {
        let from = format!("assets/fonts/{n}");
        println!("cargo:rerun-if-changed={from}");
        let file = fs::read(&from).expect(&from);
        let file = if n.ends_with(".ttf") { slim(&file) } else { file };
        let mut z = vec![];
        zopfli::compress(zopfli::Options::default(), zopfli::Format::Zlib, &file[..], &mut z).unwrap();
        fs::write(out.join(format!("{n}.z")), z).unwrap();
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

/// A font without what the app never uses: the names of its glyphs (table "post", only for printing), and the other
/// shapes of letters that only typesetting programs switch to (table "GSUB" and the glyphs no character leads to).
fn slim(f: &[u8]) -> Vec<u8> {
    let u16_at = |at: usize| u16::from_be_bytes([f[at], f[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_be_bytes(f[at..at + 4].try_into().unwrap()) as usize;
    let tables: Vec<usize> = (0..u16_at(4)).map(|i| 12 + i * 16).collect();
    let find = |name: &[u8]| tables.iter().find(|t| &f[**t..**t + 4] == name).map(|t| u32_at(t + 8)).expect("font table");
    let (cmap, glyf, loca, long, count) = (find(b"cmap"), find(b"glyf"), find(b"loca"), u16_at(find(b"head") + 50) == 1, u16_at(find(b"maxp") + 4));
    let place = |g: usize| if long { u32_at(loca + g * 4) } else { u16_at(loca + g * 2) * 2 };
    // the glyphs that characters lead to, and .notdef
    let mut used = vec![false; count];
    used[0] = true;
    for i in 0..u16_at(cmap + 2) {
        let s = cmap + u32_at(cmap + 4 + i * 8 + 4);
        match u16_at(s) {
            0 => for c in 0..256 { used[f[s + 6 + c] as usize] = true; },
            4 => {
                let n = u16_at(s + 6);
                for k in (0..n).step_by(2) {
                    let (end, start, delta, range) = (u16_at(s + 14 + k), u16_at(s + 16 + n + k), u16_at(s + 16 + 2 * n + k), s + 16 + 3 * n + k);
                    for c in start..=end.min(0xfffe) {
                        let g = if u16_at(range) == 0 { c } else { match u16_at(range + u16_at(range) + (c - start) * 2) { 0 => continue, g => g } };
                        if let Some(u) = used.get_mut((g + delta) & 0xffff) { *u = true; }
                    }
                }
            }
            12 => for k in 0..u32_at(s + 12) { let g = s + 16 + k * 12; for x in 0..=u32_at(g + 4) - u32_at(g) { used[u32_at(g + 8) + x] = true; } },
            x => panic!("cmap format {x}"),
        }
    }
    // the parts that other glyphs are put together from
    let mut look: Vec<usize> = (0..count).filter(|g| used[*g]).collect();
    while let Some(g) = look.pop() {
        if place(g) == place(g + 1) || u16_at(glyf + place(g)) < 0x8000 { continue; }
        let mut at = glyf + place(g) + 10;
        loop {
            let (flags, part) = (u16_at(at), u16_at(at + 2));
            if !used[part] { used[part] = true; look.push(part); }
            at += 4 + if flags & 1 != 0 { 4 } else { 2 } + if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
            if flags & 0x20 == 0 { break; }
        }
    }
    let (mut shapes, mut places) = (vec![], vec![]);
    for g in 0..=count {
        places.extend(if long { (shapes.len() as u32).to_be_bytes().to_vec() } else { ((shapes.len() / 2) as u16).to_be_bytes().to_vec() });
        if g < count && used[g] { shapes.extend(&f[glyf + place(g)..glyf + place(g + 1)]); shapes.resize(shapes.len().next_multiple_of(4), 0); }
    }
    let keep: Vec<usize> = tables.into_iter().filter(|t| &f[*t..*t + 4] != b"GSUB").collect();
    let start = 12 + keep.len() * 16;
    let power = 1usize << keep.len().ilog2();
    let mut head = f[..4].to_vec();
    for x in [keep.len(), power * 16, power.ilog2() as usize, (keep.len() - power) * 16] { head.extend((x as u16).to_be_bytes()); }
    let mut body = vec![];
    for t in keep {
        let mut data = match &f[t..t + 4] { b"glyf" => shapes.clone(), b"loca" => places.clone(), _ => f[u32_at(t + 8)..u32_at(t + 8) + u32_at(t + 12)].to_vec() };
        if &f[t..t + 4] == b"post" { data.truncate(32); data[..4].copy_from_slice(&0x0003_0000u32.to_be_bytes()); }
        head.extend(&f[t..t + 8]);
        head.extend(((start + body.len()) as u32).to_be_bytes());
        head.extend((data.len() as u32).to_be_bytes());
        data.resize(data.len().next_multiple_of(4), 0);
        body.extend(data);
    }
    head.extend(body);
    head
}
