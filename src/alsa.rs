//! ALSA mixer controls (Linux): everything the kernel driver lets a program change on a sound card.
//! libasound is loaded at run time, so nothing extra is needed to build AudioDeck.

use crate::session::Val;
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_void};
use std::sync::LazyLock;

type P = *mut c_void;
macro_rules! api { ($($name:ident($($t:ty),*) $(-> $r:ty)?;)*) => {
    #[allow(non_snake_case)]
    struct Api { $($name: unsafe extern "C" fn($($t),*) $(-> $r)?,)* _lib: Library }
    impl Api { unsafe fn load(l: Library) -> Result<Api, libloading::Error> { unsafe { Ok(Api { $($name: *l.get(concat!(stringify!($name), "\0").as_bytes())?,)* _lib: l }) } } }
} }
api! {
    snd_ctl_open(*mut P, *const c_char, c_int) -> c_int;
    snd_ctl_close(P) -> c_int;
    snd_ctl_elem_id_malloc(*mut P) -> c_int;
    snd_ctl_elem_id_free(P);
    snd_ctl_elem_id_set_interface(P, c_int);
    snd_ctl_elem_id_set_name(P, *const c_char);
    snd_ctl_elem_id_set_index(P, c_uint);
    snd_ctl_elem_info_malloc(*mut P) -> c_int;
    snd_ctl_elem_info_free(P);
    snd_ctl_elem_info_set_id(P, P);
    snd_ctl_elem_info(P, P) -> c_int;
    snd_ctl_elem_info_get_type(P) -> c_int;
    snd_ctl_elem_info_is_writable(P) -> c_int;
    snd_ctl_elem_info_is_readable(P) -> c_int;
    snd_ctl_elem_info_get_count(P) -> c_uint;
    snd_ctl_elem_info_get_min(P) -> c_long;
    snd_ctl_elem_info_get_max(P) -> c_long;
    snd_ctl_elem_info_get_items(P) -> c_uint;
    snd_ctl_elem_info_set_item(P, c_uint);
    snd_ctl_elem_info_get_item_name(P) -> *const c_char;
    snd_ctl_elem_value_malloc(*mut P) -> c_int;
    snd_ctl_elem_value_free(P);
    snd_ctl_elem_value_set_id(P, P);
    snd_ctl_elem_read(P, P) -> c_int;
    snd_ctl_elem_write(P, P) -> c_int;
    snd_ctl_elem_value_get_boolean(P, c_uint) -> c_int;
    snd_ctl_elem_value_get_integer(P, c_uint) -> c_long;
    snd_ctl_elem_value_get_enumerated(P, c_uint) -> c_uint;
    snd_ctl_elem_value_set_boolean(P, c_uint, c_long);
    snd_ctl_elem_value_set_integer(P, c_uint, c_long);
    snd_ctl_elem_value_set_enumerated(P, c_uint, c_uint);
    snd_ctl_elem_list_malloc(*mut P) -> c_int;
    snd_ctl_elem_list_free(P);
    snd_ctl_elem_list(P, P) -> c_int;
    snd_ctl_elem_list_get_count(P) -> c_uint;
    snd_ctl_elem_list_alloc_space(P, c_uint) -> c_int;
    snd_ctl_elem_list_free_space(P);
    snd_ctl_elem_list_get_name(P, c_uint) -> *const c_char;
    snd_ctl_elem_list_get_index(P, c_uint) -> c_uint;
    snd_ctl_elem_list_get_interface(P, c_uint) -> c_int;
    snd_ctl_convert_to_dB(P, P, c_long, *mut c_long) -> c_int;
}
static API: LazyLock<Result<Api, String>> = LazyLock::new(|| unsafe { Library::new("libasound.so.2").and_then(|l| Api::load(l)).map_err(|e| e.to_string()) });

const CARD: c_int = 0;
const MIXER: c_int = 2;
const BOOLEAN: c_int = 1;
const INTEGER: c_int = 2;
const ENUMERATED: c_int = 3;

pub struct Alsa { ctl: P, api: &'static Api }
unsafe impl Send for Alsa {}

#[derive(Debug, Clone)]
pub struct Control { pub name: String, pub index: u32, pub kind: &'static str, pub items: Vec<String>, pub value: Option<Val> }

struct Info { id: P, kind: c_int, count: u32, min: c_long, max: c_long, items: Vec<String>, writable: bool }

impl Alsa {
    pub fn open(card: u32) -> Result<Alsa, String> {
        let api = API.as_ref().map_err(|e| format!("libasound isn't available: {e}"))?;
        let name = CString::new(format!("hw:{card}")).unwrap();
        let mut ctl = std::ptr::null_mut();
        let r = unsafe { (api.snd_ctl_open)(&mut ctl, name.as_ptr(), 0) };
        if r < 0 { return Err(format!("Can't open sound card {card}: {}", std::io::Error::from_raw_os_error(-r))); }
        Ok(Alsa { ctl, api })
    }

    fn names(&self, interface: c_int) -> Vec<(String, u32)> {
        let a = self.api;
        let mut names = vec![];
        unsafe {
            let mut list = std::ptr::null_mut();
            (a.snd_ctl_elem_list_malloc)(&mut list);
            if (a.snd_ctl_elem_list)(self.ctl, list) >= 0 {
                let n = (a.snd_ctl_elem_list_get_count)(list);
                if (a.snd_ctl_elem_list_alloc_space)(list, n) >= 0 {
                    if (a.snd_ctl_elem_list)(self.ctl, list) >= 0 {
                        for i in 0..(a.snd_ctl_elem_list_get_count)(list).min(n) {
                            if (a.snd_ctl_elem_list_get_interface)(list, i) == interface {
                                names.push((CStr::from_ptr((a.snd_ctl_elem_list_get_name)(list, i)).to_string_lossy().into_owned(), (a.snd_ctl_elem_list_get_index)(list, i)));
                            }
                        }
                    }
                    (a.snd_ctl_elem_list_free_space)(list);
                }
            }
            (a.snd_ctl_elem_list_free)(list);
        }
        names
    }

    /// Sockets with a sensor: driver name, number, plugged in.
    pub fn jacks(&self) -> Vec<(String, u32, bool)> {
        self.names(CARD).into_iter().filter(|n| n.0.ends_with(" Jack")).filter_map(|(n, i)| { let on = self.read_at(CARD, &n, i)?.0.on(); Some((n, i, on)) }).collect()
    }

    /// Every mixer control the driver lets us change.
    pub fn controls(&self) -> Vec<Control> {
        let a = self.api;
        self.names(MIXER).into_iter().filter_map(|(name, index)| {
            let i = self.info(MIXER, &name, index)?;
            unsafe { (a.snd_ctl_elem_id_free)(i.id) };
            let kind = match i.kind { BOOLEAN => "bool", INTEGER => "number", ENUMERATED => "enum", _ => return None };
            if !i.writable || i.count == 0 { return None; }
            let value = self.read(&name, index).map(|v| v.0);
            Some(Control { name, index, kind, items: i.items, value })
        }).collect()
    }

    /// The caller frees `id`.
    fn info(&self, interface: c_int, name: &str, index: u32) -> Option<Info> {
        let a = self.api;
        let cname = CString::new(name).ok()?;
        unsafe {
            let (mut id, mut info) = (std::ptr::null_mut(), std::ptr::null_mut());
            (a.snd_ctl_elem_id_malloc)(&mut id);
            (a.snd_ctl_elem_id_set_interface)(id, interface);
            (a.snd_ctl_elem_id_set_name)(id, cname.as_ptr());
            (a.snd_ctl_elem_id_set_index)(id, index);
            (a.snd_ctl_elem_info_malloc)(&mut info);
            (a.snd_ctl_elem_info_set_id)(info, id);
            if (a.snd_ctl_elem_info)(self.ctl, info) < 0 {
                (a.snd_ctl_elem_info_free)(info);
                (a.snd_ctl_elem_id_free)(id);
                return None;
            }
            let kind = (a.snd_ctl_elem_info_get_type)(info);
            // min/max are only defined for integer controls; libasound asserts on others
            let (min, max) = if kind == INTEGER { ((a.snd_ctl_elem_info_get_min)(info), (a.snd_ctl_elem_info_get_max)(info)) } else { (0, 0) };
            let count = (a.snd_ctl_elem_info_get_count)(info);
            let writable = (a.snd_ctl_elem_info_is_writable)(info) != 0 && (a.snd_ctl_elem_info_is_readable)(info) != 0;
            let mut items = vec![];
            if kind == ENUMERATED {
                for i in 0..(a.snd_ctl_elem_info_get_items)(info) {
                    (a.snd_ctl_elem_info_set_item)(info, i);
                    (a.snd_ctl_elem_info)(self.ctl, info);
                    items.push(CStr::from_ptr((a.snd_ctl_elem_info_get_item_name)(info)).to_string_lossy().into_owned());
                }
            }
            (a.snd_ctl_elem_info_free)(info);
            Some(Info { id, kind, count, min, max, items, writable })
        }
    }

    /// Value (numbers as 0–100 %) and, for volumes, the level in dB.
    pub fn read(&self, name: &str, index: u32) -> Option<(Val, Option<f64>)> { self.read_at(MIXER, name, index) }
    fn read_at(&self, interface: c_int, name: &str, index: u32) -> Option<(Val, Option<f64>)> {
        let a = self.api;
        let i = self.info(interface, name, index)?;
        unsafe {
            let mut val = std::ptr::null_mut();
            (a.snd_ctl_elem_value_malloc)(&mut val);
            (a.snd_ctl_elem_value_set_id)(val, i.id);
            let r = if (a.snd_ctl_elem_read)(self.ctl, val) < 0 { None } else {
                match i.kind {
                    BOOLEAN => Some((Val::Bool((0..i.count).any(|c| (a.snd_ctl_elem_value_get_boolean)(val, c) != 0)), None)),
                    INTEGER => {
                        let raw = (0..i.count).map(|c| (a.snd_ctl_elem_value_get_integer)(val, c)).max().unwrap_or(i.min);
                        let mut db: c_long = 0;
                        let db = ((a.snd_ctl_convert_to_dB)(self.ctl, i.id, raw, &mut db) >= 0).then_some(db as f64 / 100.0);
                        let pct = if i.max > i.min { 100.0 * (raw - i.min) as f64 / (i.max - i.min) as f64 } else { 0.0 };
                        Some((Val::Num((pct * 10.0).round() / 10.0), db))
                    }
                    ENUMERATED => i.items.get((a.snd_ctl_elem_value_get_enumerated)(val, 0) as usize).map(|s| (Val::Text(s.clone()), None)),
                    _ => None,
                }
            };
            (a.snd_ctl_elem_value_free)(val);
            (a.snd_ctl_elem_id_free)(i.id);
            r
        }
    }

    pub fn write(&self, name: &str, index: u32, v: &Val) -> Result<(), String> {
        let a = self.api;
        let i = self.info(MIXER, name, index).ok_or_else(|| format!("This card has no \"{name}\" control"))?;
        unsafe {
            let mut val = std::ptr::null_mut();
            (a.snd_ctl_elem_value_malloc)(&mut val);
            (a.snd_ctl_elem_value_set_id)(val, i.id);
            (a.snd_ctl_elem_read)(self.ctl, val);
            let mut res = Ok(());
            match i.kind {
                BOOLEAN => for c in 0..i.count { (a.snd_ctl_elem_value_set_boolean)(val, c, v.on() as c_long); },
                INTEGER => {
                    let old: Vec<_> = (0..i.count).map(|c| (a.snd_ctl_elem_value_get_integer)(val, c)).collect();
                    for (c, raw) in scale_channels(&old, i.min, i.max, v.num()).into_iter().enumerate() { (a.snd_ctl_elem_value_set_integer)(val, c as c_uint, raw); }
                }
                ENUMERATED => match i.items.iter().position(|s| s.eq_ignore_ascii_case(&v.text())) {
                    Some(n) => for c in 0..i.count { (a.snd_ctl_elem_value_set_enumerated)(val, c, n as c_uint); },
                    None => res = Err(format!("\"{name}\" has no choice \"{}\"", v.text())),
                },
                _ => res = Err(format!("\"{name}\" can't be changed")),
            }
            if res.is_ok() {
                let r = (a.snd_ctl_elem_write)(self.ctl, val);
                if r < 0 { res = Err(format!("\"{name}\": {}", std::io::Error::from_raw_os_error(-r))); }
            }
            (a.snd_ctl_elem_value_free)(val);
            (a.snd_ctl_elem_id_free)(i.id);
            res
        }
    }
}
impl Drop for Alsa { fn drop(&mut self) { unsafe { (self.api.snd_ctl_close)(self.ctl) }; } }

/// New raw levels for a percentage: the loudest channel gets it and the others keep their distance (left/right balance).
fn scale_channels(old: &[c_long], min: c_long, max: c_long, pct: f64) -> Vec<c_long> {
    let target = min + (pct.clamp(0.0, 100.0) / 100.0 * (max - min) as f64).round() as c_long;
    let loudest = old.iter().copied().max().unwrap_or(min);
    old.iter().map(|v| if loudest > min { (target + v - loudest).clamp(min, max) } else { target }).collect()
}

#[cfg(test)]
mod tests {
    use super::scale_channels;
    #[test]
    fn keeps_balance() {
        assert_eq!(scale_channels(&[64, 54], 0, 64, 50.0), [32, 22]);
        assert_eq!(scale_channels(&[0, 0], 0, 64, 100.0), [64, 64]);
        assert_eq!(scale_channels(&[64, 10], 0, 64, 0.0), [0, 0]);
    }
}
