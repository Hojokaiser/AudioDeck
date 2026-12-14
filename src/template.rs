//! Byte templates used in device.json commands, e.g. "20 00 {id*2:u8} 20 {family:u8} {value:f32be}".
//! Hex bytes are literal, `??` is a wildcard (sent as 00), `{expr:format}` is a field. `expr` is an argument
//! name with an optional `*N`, `+N` or `-N`; `value` is the value written to, or captured from, the device.

use std::collections::HashMap;

pub type Args = HashMap<String, f64>;

#[derive(Debug, Clone)]
enum Token {
    Fixed(u8),
    Any,
    Field { name: String, op: char, operand: f64, fmt: String },
}

pub fn size(fmt: &str) -> usize {
    match fmt {
        "u8" | "i8" | "bit0" | "bit1" | "bit2" | "bit3" | "bit4" | "bit5" | "bit6" | "bit7" => 1,
        "u16le" | "u16be" | "i16le" | "i16be" => 2,
        "u32le" | "u32be" | "i32le" | "i32be" | "f32le" | "f32be" => 4,
        _ => 0,
    }
}

fn parse(template: &str) -> Result<Vec<Token>, String> {
    let mut tokens = vec![];
    let mut rest = template.trim_start();
    while let Some(c) = rest.chars().next() {
        if c == '{' {
            let end = rest.find('}').ok_or_else(|| format!("Unclosed '{{' in \"{template}\""))?;
            let body = &rest[1..end];
            let (expr, fmt) = body.split_once(':').ok_or_else(|| format!("Field \"{{{body}}}\" needs a format, e.g. {{value:u8}}"))?;
            let (expr, fmt) = (expr.trim(), fmt.trim().to_ascii_lowercase());
            if size(&fmt) == 0 {
                return Err(format!("Unknown format \"{fmt}\" in \"{template}\""));
            }
            let (name, op, operand) = match expr.find(['*', '+', '-']) {
                Some(k) if k > 0 => {
                    let n = expr[k + 1..].trim().parse().map_err(|_| format!("Bad number in \"{{{body}}}\""))?;
                    (expr[..k].trim(), expr.as_bytes()[k] as char, n)
                }
                _ => (expr, ' ', 0.0),
            };
            tokens.push(Token::Field { name: name.into(), op, operand, fmt });
            rest = rest[end + 1..].trim_start();
            continue;
        }
        let pair = rest.get(..2).ok_or_else(|| format!("Odd hex digit in \"{template}\""))?;
        tokens.push(if pair == "??" {
            Token::Any
        } else {
            Token::Fixed(u8::from_str_radix(pair, 16).map_err(|_| format!("\"{pair}\" isn't a hex byte in \"{template}\""))?)
        });
        rest = rest[2..].trim_start();
    }
    Ok(tokens)
}

/// Syntax check without arguments.
pub fn validate(template: &str) -> Result<(), String> {
    parse(template).map(|_| ())
}

pub fn field_names(template: &str) -> Vec<String> {
    parse(template).unwrap_or_default().into_iter().filter_map(|t| match t { Token::Field { name, .. } => Some(name), _ => None }).collect()
}

fn eval(name: &str, op: char, operand: f64, args: &Args) -> Result<f64, String> {
    let v = *args.get(name).ok_or_else(|| format!("Template argument \"{name}\" has no value"))?;
    Ok(match op { '*' => v * operand, '+' => v + operand, '-' => v - operand, _ => v })
}

fn write(fmt: &str, v: f64) -> Vec<u8> {
    let i = v as i64;
    match fmt {
        "u16le" | "i16le" => (i as u16).to_le_bytes().to_vec(),
        "u16be" | "i16be" => (i as u16).to_be_bytes().to_vec(),
        "u32le" | "i32le" => (i as u32).to_le_bytes().to_vec(),
        "u32be" | "i32be" => (i as u32).to_be_bytes().to_vec(),
        "f32le" => (v as f32).to_le_bytes().to_vec(),
        "f32be" => (v as f32).to_be_bytes().to_vec(),
        f if f.starts_with("bit") => vec![((i & 1) as u8) << (f.as_bytes()[3] - b'0')],
        _ => vec![i as u8],
    }
}

pub fn read(fmt: &str, b: &[u8]) -> f64 {
    let two = || [b[0], b[1]];
    let four = || [b[0], b[1], b[2], b[3]];
    match fmt {
        "i8" => b[0] as i8 as f64,
        "u16le" => u16::from_le_bytes(two()) as f64,
        "u16be" => u16::from_be_bytes(two()) as f64,
        "i16le" => i16::from_le_bytes(two()) as f64,
        "i16be" => i16::from_be_bytes(two()) as f64,
        "u32le" => u32::from_le_bytes(four()) as f64,
        "u32be" => u32::from_be_bytes(four()) as f64,
        "i32le" => i32::from_le_bytes(four()) as f64,
        "i32be" => i32::from_be_bytes(four()) as f64,
        "f32le" => f32::from_le_bytes(four()) as f64,
        "f32be" => f32::from_be_bytes(four()) as f64,
        f if f.starts_with("bit") => ((b[0] >> (f.as_bytes()[3] - b'0')) & 1) as f64,
        _ => b[0] as f64,
    }
}

pub fn encode(template: &str, args: &Args) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    for t in parse(template)? {
        match t {
            Token::Fixed(b) => out.push(b),
            Token::Any => out.push(0),
            Token::Field { name, op, operand, fmt } => out.extend(write(&fmt, eval(&name, op, operand, args)?)),
        }
    }
    Ok(out)
}

/// Look for the template anywhere in `data` (or only at its start). Known arguments must match exactly.
/// `None` = no match, `Some(captured value)` = match.
pub fn find(template: &str, data: &[u8], args: &Args, at_start: bool) -> Option<Option<f64>> {
    let tokens = parse(template).ok()?;
    let len: usize = tokens.iter().map(|t| match t { Token::Field { fmt, .. } => size(fmt), _ => 1 }).sum();
    let last = data.len().checked_sub(len)?;
    'start: for start in 0..=if at_start { 0 } else { last } {
        let mut pos = start;
        let mut captured = None;
        for t in &tokens {
            match t {
                Token::Fixed(b) => {
                    if data[pos] != *b { continue 'start; }
                    pos += 1;
                }
                Token::Any => pos += 1,
                Token::Field { name, op, operand, fmt } => {
                    let slice = &data[pos..pos + size(fmt)];
                    if name == "value" {
                        captured = Some(read(fmt, slice));
                    } else if write(fmt, eval(name, *op, *operand, args).ok()?) != slice {
                        continue 'start;
                    }
                    pos += size(fmt);
                }
            }
        }
        return Some(captured);
    }
    None
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(a: &[(&str, f64)]) -> Args { a.iter().map(|(k, v)| (k.to_string(), *v)).collect() }

    #[test]
    fn encodes_x7_dsp_write() {
        let a = args(&[("id", 9.0), ("family", 150.0), ("value", 1.0)]);
        assert_eq!(hex(&encode("20 00 16 0A D5 02 08 {id*2:u8} 20 {family:u8} {value:f32be}", &a).unwrap()), "20 00 16 0A D5 02 08 12 20 96 3F 80 00 00");
    }
    #[test]
    fn encodes_output_mask_without_overflow() {
        assert_eq!(hex(&encode("23 4E {value:u32le}", &args(&[("value", 2147483648.0)])).unwrap()), "23 4E 00 00 00 80");
    }
    #[test]
    fn finds_reply_at_offset_and_reads_value() {
        let a = args(&[("id", 9.0), ("family", 150.0)]);
        let data = [0, 0x26, 1, 0, 0x96, 9, 0x3F, 0, 0, 0, 0, 0];
        assert_eq!(find("26 01 00 {family:u8} {id:u8} {value:f32be}", &data, &a, false), Some(Some(0.5)));
        assert_eq!(find("26 01 00 {family:u8} {id:u8} {value:f32be}", &data, &args(&[("id", 8.0), ("family", 150.0)]), false), None);
    }
    #[test]
    fn bits_and_wildcards() {
        assert_eq!(find("23 24 00 ?? ?? {value:bit0}", &[0x23, 0x24, 0, 7, 7, 1], &Args::new(), false), Some(Some(1.0)));
        assert_eq!(find("23 24 00 {value:bit1}", &[0x23, 0x24, 0, 1], &Args::new(), false), Some(Some(0.0)));
    }
    #[test]
    fn short_reports_never_panic() { assert_eq!(find("23 24 00 {value:u32le}", &[0x23], &Args::new(), false), None); }
    #[test]
    fn rejects_bad_templates() {
        for t in ["2", "{value}", "{value:u9}", "{value:u8", "ZZ", "é"] { assert!(validate(t).is_err(), "{t}"); }
    }
}
