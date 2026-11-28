//! Reading text values from the Windows registry (where stores say where
//! they're installed).

use windows::core::HSTRING;
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};

#[derive(Clone, Copy)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

/// A text value, or None if the key or value doesn't exist.
pub fn get_string(hive: Hive, key: &str, value: &str) -> Option<String> {
    let root: HKEY = match hive {
        Hive::CurrentUser => HKEY_CURRENT_USER,
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
    };
    let key_h = HSTRING::from(key);
    let value_h = HSTRING::from(value);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    unsafe {
        // First ask how big it is, then read it.
        let mut size: u32 = 0;
        RegGetValueW(root, &key_h, &value_h, flags, None, None, Some(&mut size)).ok().ok()?;
        if size == 0 || size > 64 * 1024 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        RegGetValueW(root, &key_h, &value_h, flags, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)).ok().ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        (!s.trim().is_empty()).then_some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_value_every_pc_has() {
        let v = get_string(Hive::LocalMachine, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "ProductName");
        assert!(v.is_some_and(|s| s.contains("Windows")));
        assert!(get_string(Hive::CurrentUser, "Software\\Nope\\Nothing", "x").is_none());
    }
}
