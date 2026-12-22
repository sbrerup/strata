//! What the versions before 2.0 kept in the registry.

use serde_json::Value;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
    RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::HSTRING;

const TEXTS: [&str; 4] = ["camera/mode", "lastDirectory", "saveFolder", "exportFolder"];
const NUMBERS: [&str; 3] = ["camera/mouseSensitivity", "camera/flightSpeed", "camera/fieldOfView"];
const FLAGS: [&str; 6] =
    ["placement/autoOrient", "placement/connect", "placement/pair", "sound", "reduceMotion", "agents"];
const LISTS: [&str; 2] = ["favorites", "hotbar"];
const PALETTES: &str = "hotbarPalettes";

fn read(key: &str) -> Option<(REG_VALUE_TYPE, Vec<u16>)> {
    let (folder, name) = key.rsplit_once('/').unwrap_or(("", key));
    let path = HSTRING::from(format!("Software\\Strata\\Strata\\{folder}").trim_end_matches('\\'));
    let name = HSTRING::from(name);
    let types = RRF_RT_REG_SZ | RRF_RT_REG_MULTI_SZ | RRF_RT_REG_DWORD | RRF_RT_REG_BINARY;
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    // SAFETY: the first call only asks for the size, the second gets a buffer of that size.
    unsafe {
        let ask =
            RegGetValueW(HKEY_CURRENT_USER, &path, &name, types, Some(&mut kind), None, Some(&mut bytes));
        if ask != ERROR_SUCCESS || bytes > 1 << 20 {
            return None;
        }
        let mut data = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        bytes = (data.len() * 2) as u32;
        let to = Some(data.as_mut_ptr().cast());
        let got = RegGetValueW(HKEY_CURRENT_USER, &path, &name, types, Some(&mut kind), to, Some(&mut bytes));
        if got != ERROR_SUCCESS {
            return None;
        }
        data.truncate((bytes as usize).div_ceil(2));
        Some((kind, data))
    }
}
fn texts(data: &[u16]) -> Vec<String> {
    let parts = data.split(|c| *c == 0).filter(|t| !t.is_empty());
    parts.map(String::from_utf16_lossy).collect()
}
fn number(key: &str) -> Option<i64> {
    match read(key)? {
        (REG_DWORD, d) if d.len() >= 2 => Some(i64::from(d[0]) | i64::from(d[1]) << 16),
        (REG_SZ, d) => texts(&d).first()?.parse().ok(),
        _ => None,
    }
}
/// Saved palettes: a map of names to lists of states, as Qt wrote the bytes of a value that
/// the registry has no type for. One character holds one byte.
fn palettes(data: &[u16]) -> Option<Value> {
    const START: &str = "@Variant(";
    const MAP: u32 = 8;
    const LIST: u32 = 11;
    fn number(from: &mut &[u8]) -> Option<u32> {
        Some(u32::from_be_bytes(*from.split_off(..4)?.first_chunk()?))
    }
    fn text(from: &mut &[u8]) -> Option<String> {
        let size = number(from)? as usize;
        let units: Vec<u16> =
            from.split_off(..size)?.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&units))
    }
    let bytes: Vec<u8> = data.iter().map(|c| *c as u8).collect();
    let mut from = bytes.strip_prefix(START.as_bytes())?;
    let mut all = serde_json::Map::new();
    if number(&mut from)? != MAP {
        return None;
    }
    for _ in 0..number(&mut from)? {
        let name = text(&mut from)?;
        if number(&mut from)? != LIST {
            return None;
        }
        let states: Option<Vec<String>> = (0..number(&mut from)?).map(|_| text(&mut from)).collect();
        all.insert(name, states?.into());
    }
    Some(all.into())
}
/// Every setting that is still there, under its new name.
pub fn old_settings() -> Vec<(String, Value)> {
    let text = |key: &str| match read(key)? {
        (REG_SZ, d) => texts(&d).into_iter().next().map(Value::from),
        _ => None,
    };
    let flag = |key: &str| match text(key).as_ref().and_then(Value::as_str) {
        Some("true") => Some(Value::from(true)),
        Some("false") => Some(Value::from(false)),
        _ => number(key).map(|n| Value::from(n != 0)),
    };
    let list = |key: &str| match read(key)? {
        // One entry is stored as plain text.
        (REG_MULTI_SZ | REG_SZ, d) => Some(Value::from(texts(&d))),
        _ => None,
    };
    let mut all = Vec::new();
    let mut keep = |key: &str, value: Option<Value>| all.extend(value.map(|v| (key.to_owned(), v)));
    TEXTS.iter().for_each(|k| keep(k, text(k)));
    NUMBERS.iter().for_each(|k| keep(k, number(k).map(Value::from)));
    FLAGS.iter().for_each(|k| keep(k, flag(k)));
    LISTS.iter().for_each(|k| keep(k, list(k)));
    keep(PALETTES, read(PALETTES).and_then(|(_, d)| palettes(&d)));
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_end_with_two_zeros() {
        let data: Vec<u16> = "a[x=1]\0bc\0\0".encode_utf16().collect();
        assert_eq!(super::texts(&data), ["a[x=1]", "bc"]);
        assert!(super::read("no such setting").is_none());
    }
    /// The bytes that Qt 6.12 writes for two palettes.
    #[test]
    fn palettes_of_the_old_version() {
        let written = "00000008000000020000000200420000000b000000010000000800640069007200740000000e005200e4 \
            0075006d0065002f00310000000b000000020000001e006d0069006e006500630072006100660074003a \
            00730074006f006e00650000002a006c0061006e007400650072006e005b00680061006e00670069006e \
            0067003d0074007200750065005d";
        let digits: Vec<u8> = written.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let bytes = digits.chunks(2).map(|c| u8::from_str_radix(str::from_utf8(c).unwrap(), 16).unwrap());
        let whole: Vec<u16> = b"@Variant(".iter().copied().chain(bytes).chain(*b")").map(u16::from).collect();
        let expected = serde_json::json!({
            "B": ["dirt"],
            "Räume/1": ["minecraft:stone", "lantern[hanging=true]"],
        });
        assert_eq!(super::palettes(&whole), Some(expected));
        assert!((0..whole.len() - 1).all(|n| super::palettes(&whole[..n]).is_none()), "cut short");
    }
}
