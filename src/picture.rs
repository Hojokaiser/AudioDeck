//! Opens a picture of any format. JPEG, PNG and WebP are read here; for the others (AVIF, HEIC, TIFF, GIF, SVG…) the
//! system's own decoders do the work, so they cost no space and get their updates from there.
use image::{DynamicImage, ImageDecoder, RgbaImage};
use std::path::Path;

/// Biggest side of a drawing, which has no size of its own.
const DRAWN: i32 = 1000;

/// What the file dialog offers first; "All files" shows the rest.
pub const ENDINGS: [&str; 44] = [
    "png", "jpg", "jpeg", "jfif", "webp", "avif", "heic", "heif", "gif", "svg", "tif", "tiff", "bmp", "ico", "jxl", "jp2", "tga", "psd", "ppm", "pgm", "qoi", "exr",
    "PNG", "JPG", "JPEG", "JFIF", "WEBP", "AVIF", "HEIC", "HEIF", "GIF", "SVG", "TIF", "TIFF", "BMP", "ICO", "JXL", "JP2", "TGA", "PSD", "PPM", "PGM", "QOI", "EXR",
];

/// Upright, the way the camera was held. Goes by what is in the file, not by its name.
pub fn open(from: &Path) -> Result<DynamicImage, String> {
    let bytes = std::fs::read(from).map_err(|e| e.to_string())?;
    if let Some(i) = own(&bytes) { return Ok(i); }
    by_system(from, &bytes).filter(|i| i.width() > 0 && i.height() > 0).map(DynamicImage::ImageRgba8).ok_or_else(|| match kind(&bytes) {
        Some(k) if cfg!(windows) => format!("Windows can't open {k} pictures yet. Install \"{}\" from the Microsoft Store, or save the picture as JPEG or PNG.", if k == "HEIC" { "HEVC Video Extensions" } else { "AV1 Video Extension" }),
        Some(k) => format!("This system has no decoder for {k} pictures. Save it as JPEG or PNG."),
        None => "This file can't be opened as a picture.".into(),
    })
}

fn kind(b: &[u8]) -> Option<&'static str> {
    match b.get(4..12)? { b"ftypavif" | b"ftypavis" => Some("AVIF"), k if k.starts_with(b"ftyphe") || k == b"ftypmif1" => Some("HEIC"), _ => None }
}
fn is_svg(b: &[u8]) -> bool { let head = &b[..b.len().min(2000)]; head.windows(4).any(|w| w == b"<svg") }

fn own(bytes: &[u8]) -> Option<DynamicImage> {
    let mut d = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).ok()?;
    img.apply_orientation(turn);
    Some(img)
}

#[cfg(target_os = "linux")]
fn by_system(from: &Path, bytes: &[u8]) -> Option<RgbaImage> { gdk_pixbuf(from, is_svg(bytes)).or_else(|| ffmpeg(from)) }

/// GNOME's picture library, part of the Flatpak runtime and of nearly every desktop.
#[cfg(target_os = "linux")]
fn gdk_pixbuf(from: &Path, drawing: bool) -> Option<RgbaImage> {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    type P = *mut c_void;
    let name = CString::new(from.as_os_str().as_bytes()).ok()?;
    // SAFETY: the signatures are those of gdk-pixbuf 2; every object is released once, and the pixels are copied before that.
    unsafe {
        let lib = libloading::Library::new("libgdk_pixbuf-2.0.so.0").ok()?;
        // it registers types that must stay for as long as the program runs
        let lib = std::mem::ManuallyDrop::new(lib);
        let get = |n: &str| lib.get::<unsafe extern "C" fn(P) -> c_int>(n.as_bytes()).ok();
        let unref = lib.get::<unsafe extern "C" fn(P)>(b"g_object_unref").ok()?;
        let raw = if drawing {
            lib.get::<unsafe extern "C" fn(*const c_char, c_int, c_int, P) -> P>(b"gdk_pixbuf_new_from_file_at_size").ok()?(name.as_ptr(), DRAWN, DRAWN, std::ptr::null_mut())
        } else {
            lib.get::<unsafe extern "C" fn(*const c_char, P) -> P>(b"gdk_pixbuf_new_from_file").ok()?(name.as_ptr(), std::ptr::null_mut())
        };
        if raw.is_null() { return None; }
        let p = lib.get::<unsafe extern "C" fn(P) -> P>(b"gdk_pixbuf_apply_embedded_orientation").ok()?(raw);
        unref(raw);
        if p.is_null() { return None; }
        let (w, h) = (get("gdk_pixbuf_get_width")?(p) as usize, get("gdk_pixbuf_get_height")?(p) as usize);
        let (row, n, bits) = (get("gdk_pixbuf_get_rowstride")?(p) as usize, get("gdk_pixbuf_get_n_channels")?(p) as usize, get("gdk_pixbuf_get_bits_per_sample")?(p));
        let px = lib.get::<unsafe extern "C" fn(P) -> *const u8>(b"gdk_pixbuf_read_pixels").ok()?(p);
        let mut out = Vec::with_capacity(w * h * 4);
        if !px.is_null() && bits == 8 && (n == 3 || n == 4) {
            for y in 0..h {
                for c in std::slice::from_raw_parts(px.add(y * row), w * n).chunks_exact(n) { out.extend([c[0], c[1], c[2], if n == 4 { c[3] } else { 255 }]); }
            }
        }
        unref(p);
        RgbaImage::from_raw(w as u32, h as u32, out)
    }
}

/// For the rare ones, such as BMP, JPEG 2000 or Photoshop files. It may only read this one file.
#[cfg(target_os = "linux")]
fn ffmpeg(from: &Path) -> Option<RgbaImage> {
    let mut at = std::ffi::OsString::from("file:");
    at.push(from);
    let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-protocol_whitelist", "file,pipe", "-i"]).arg(at)
        .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "pipe:1"]).output().ok()?;
    Some(image::load_from_memory(&o.stdout).ok()?.to_rgba8())
}

#[cfg(windows)]
fn by_system(from: &Path, bytes: &[u8]) -> Option<RgbaImage> { if is_svg(bytes) { drawing(bytes) } else { wic(from).ok() } }

/// Windows has no decoder for drawings.
#[cfg(windows)]
fn drawing(bytes: &[u8]) -> Option<RgbaImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let s = DRAWN as f32 / tree.size().width().max(tree.size().height());
    let (w, h) = ((tree.size().width() * s).ceil() as u32, (tree.size().height() * s).ceil() as u32);
    let mut px = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(s, s), &mut px.as_mut());
    RgbaImage::from_raw(w, h, px.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect())
}

/// The decoders of Windows, with those added from the Microsoft Store.
#[cfg(windows)]
fn wic(from: &Path) -> windows::core::Result<RgbaImage> {
    use windows::Win32::{Foundation::GENERIC_READ, Graphics::Imaging::*, System::Com::*};
    use windows::core::HSTRING;
    // SAFETY: plain COM calls; the buffer is as big as Windows is told.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = f.CreateDecoderFromFilename(&HSTRING::from(from), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        c.GetSize(&mut w, &mut h)?;
        let mut out = vec![0; w as usize * h as usize * 4];
        c.CopyPixels(std::ptr::null(), w * 4, &mut out)?;
        RgbaImage::from_raw(w, h, out).ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str, b: &[u8]) -> std::path::PathBuf { let f = std::env::temp_dir().join(format!("audiodeck-{}-{name}", std::process::id())); std::fs::write(&f, b).unwrap(); f }

    #[test]
    fn a_photo_held_sideways_is_turned_upright() {
        let mut j = vec![];
        DynamicImage::new_rgb8(40, 20).write_to(&mut std::io::Cursor::new(&mut j), image::ImageFormat::Jpeg).unwrap();
        // EXIF with orientation 6: turn it a quarter to the right
        let exif: &[u8] = b"\xFF\xE1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut b = j[..2].to_vec(); b.extend(exif); b.extend(&j[2..]);
        let f = file("side.jpg", &b);
        let img = open(&f).unwrap();
        std::fs::remove_file(f).ok();
        assert_eq!((img.width(), img.height()), (20, 40));
    }

    #[test]
    fn says_what_is_wrong_with_a_broken_one() {
        for (name, b, word) in [("photo.png", &b"\0\0\0\x20ftypavif\0\0\0\0"[..], "AVIF"), ("notes.jpg", b"hello", "can't be opened")] {
            let f = file(name, b);
            let e = open(&f).unwrap_err();
            std::fs::remove_file(f).ok();
            assert!(e.contains(word), "{e}");
        }
    }

    /// Every file in the folder AUDIODECK_PICTURES: the left side of each is red.
    #[test]
    #[ignore = "needs a folder of pictures"]
    fn opens_every_format() {
        let mut bad = 0;
        for f in std::fs::read_dir(std::env::var("AUDIODECK_PICTURES").unwrap()).unwrap().flatten().map(|f| f.path()) {
            match open(&f) {
                Ok(i) => { let i = i.to_rgba8(); let (w, h) = i.dimensions(); println!("{:12} {w}x{h} {:?} {:?}", f.file_name().unwrap().display(), i.get_pixel(w / 8, h / 2).0, i.get_pixel(w - 1, h / 2).0) }
                Err(e) => { bad += 1; println!("{:12} FAILED {e}", f.file_name().unwrap().display()) }
            }
        }
        assert_eq!(bad, 0);
    }
}
