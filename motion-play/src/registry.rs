//! Reading the Windows registry (where stores say where they and their games
//! are installed), and Windows' list of installed programs.

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

#[derive(Clone, Copy, Debug)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

fn root(hive: Hive) -> HKEY {
    match hive {
        Hive::CurrentUser => HKEY_CURRENT_USER,
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
    }
}

/// A text value, or None if the key or value doesn't exist.
pub fn get_string(hive: Hive, key: &str, value: &str) -> Option<String> {
    let key_h = HSTRING::from(key);
    let value_h = HSTRING::from(value);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    unsafe {
        // First ask how big it is, then read it.
        let mut size: u32 = 0;
        RegGetValueW(root(hive), &key_h, &value_h, flags, None, None, Some(&mut size)).ok().ok()?;
        if size == 0 || size > 64 * 1024 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        RegGetValueW(root(hive), &key_h, &value_h, flags, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)).ok().ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        (!s.trim().is_empty()).then_some(s)
    }
}

/// The names of a key's sub-keys (empty if it doesn't exist).
pub fn subkeys(hive: Hive, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root(hive), &HSTRING::from(key), None, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            let r = RegEnumKeyExW(h, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None);
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
            i += 1;
        }
        let _ = RegCloseKey(h);
    }
    out
}

/// One program in Windows' "Installed apps" list.
#[derive(Clone, Debug, Default)]
pub struct InstalledProgram {
    /// The registry key's name (e.g. "Uplay Install 635").
    pub key: String,
    pub display_name: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub display_icon: String,
}

/// Every entry in Windows' installed-programs list (64-bit, 32-bit and per-user).
pub fn installed_programs() -> Vec<InstalledProgram> {
    let roots = [
        (Hive::LocalMachine, "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (Hive::LocalMachine, "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (Hive::CurrentUser, "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
    ];
    let mut out: Vec<InstalledProgram> = Vec::new();
    for (hive, base) in roots {
        for key in subkeys(hive, base) {
            let path = format!("{base}\\{key}");
            let get = |v: &str| get_string(hive, &path, v).unwrap_or_default();
            let p = InstalledProgram {
                display_name: get("DisplayName"),
                install_location: get("InstallLocation"),
                uninstall_string: get("UninstallString"),
                display_icon: get("DisplayIcon"),
                key,
            };
            if !p.display_name.is_empty() && !out.iter().any(|o| o.key == p.key) {
                out.push(p);
            }
        }
    }
    out
}

/// "C:\Games\x.exe,0" or "\"C:\Games\x.exe\"" → "C:\Games\x.exe".
pub fn icon_path(display_icon: &str) -> String {
    let s = display_icon.trim();
    let s = s.strip_prefix('"').map(|r| r.split('"').next().unwrap_or(r)).unwrap_or(s);
    match s.rsplit_once(',') {
        Some((p, idx)) if idx.trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) => p.trim().to_string(),
        _ => s.trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_every_pc_has() {
        let v = get_string(Hive::LocalMachine, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "ProductName");
        assert!(v.is_some_and(|s| s.contains("Windows")));
        assert!(get_string(Hive::CurrentUser, "Software\\Nope\\Nothing", "x").is_none());
        assert!(subkeys(Hive::LocalMachine, "SOFTWARE\\Microsoft").len() > 10);
        assert!(subkeys(Hive::LocalMachine, "SOFTWARE\\Nope\\Nothing").is_empty());
        assert!(!installed_programs().is_empty());
    }

    #[test]
    fn icon_paths() {
        assert_eq!(icon_path("C:\\Games\\x.exe,0"), "C:\\Games\\x.exe");
        assert_eq!(icon_path("\"C:\\Games\\a b.exe\",-101"), "C:\\Games\\a b.exe");
        assert_eq!(icon_path("C:\\Games\\x.exe"), "C:\\Games\\x.exe");
    }
}
