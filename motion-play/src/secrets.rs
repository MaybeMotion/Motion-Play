//! Keeps API keys out of plain sight: they're encrypted with Windows' DPAPI
//! for your Windows account before going into settings.toml, so the file is
//! useless if copied to another PC or account.

use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

const PREFIX: &str = "dpapi:";

/// Encrypts `plain` for this Windows account ("" stays "").
pub fn protect(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    let mut data = plain.as_bytes().to_vec();
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_mut_ptr() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output).is_err() {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
        format!("{PREFIX}{hex}")
    }
}

/// Decrypts what `protect` made. Anything else (e.g. a key typed straight
/// into settings.toml) is returned as it is.
pub fn unprotect(stored: &str) -> String {
    let Some(hex) = stored.strip_prefix(PREFIX) else { return stored.to_string() };
    let Some(mut bytes) = from_hex(hex) else { return String::new() };
    let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_mut_ptr() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output).is_err() {
            return String::new();
        }
        let plain = String::from_utf8_lossy(std::slice::from_raw_parts(output.pbData, output.cbData as usize)).into_owned();
        let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
        plain
    }
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// serde helpers: `#[serde(with = "crate::secrets::field")]` stores a field encrypted.
pub mod field {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &str, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::protect(value))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        Ok(super::unprotect(&String::deserialize(d)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let stored = protect("ABC123secret");
        assert!(stored.starts_with(PREFIX));
        assert!(!stored.contains("ABC123"));
        assert_eq!(unprotect(&stored), "ABC123secret");
        assert_eq!(protect(""), "");
        assert_eq!(unprotect("plain-key"), "plain-key");
        assert_eq!(unprotect("dpapi:zz"), "");
    }
}
