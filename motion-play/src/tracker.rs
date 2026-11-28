//! Finding a game's own process and waiting for it to close (playtime).
//!
//! Games started through a store (Steam, Riot, Galaxy...) or a launcher
//! aren't the process MotionPlay started, so after a launch the game's
//! install folder is watched for a process running from inside it. That
//! search checks every 2 seconds for at most a few minutes. Once found,
//! MotionPlay simply waits on the process handle: Windows wakes it when the
//! game closes, so it uses no CPU at all while you play.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};

/// How long to look for the game after launching it.
pub const SEARCH_FOR: Duration = Duration::from_secs(180);
/// After the game's process ends, how long to look for it coming back
/// (a launcher handing over to the game, or a game restarting itself).
const HANDOVER: Duration = Duration::from_secs(8);

/// Processes in a game's folder that aren't the game.
fn ignored(exe_name: &str) -> bool {
    const SKIP: [&str; 10] = ["crash", "unins", "report", "setup", "redist", "easyanticheat", "battleye", "beservice", "helper", "updater"];
    let n = exe_name.to_lowercase();
    SKIP.iter().any(|s| n.contains(s))
}

/// Every running process: (id, full exe path).
pub fn processes() -> Vec<(u32, PathBuf)> {
    let mut out = Vec::new();
    let me = unsafe { GetCurrentProcessId() };
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut entry).is_ok();
        while ok {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != me {
                if let Some(path) = image_path(pid) {
                    out.push((pid, path));
                }
            }
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn image_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// True if `path` is inside `dir` (ignoring case).
pub fn is_inside(path: &Path, dir: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase().replace('/', "\\");
    let mut d = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    if !d.ends_with('\\') {
        d.push('\\');
    }
    p.starts_with(&d)
}

/// A running process from inside `dir`, if any.
pub fn find_in(dir: &Path) -> Option<u32> {
    processes()
        .into_iter()
        .find(|(_, p)| is_inside(p, dir) && !ignored(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
        .map(|(pid, _)| pid)
}

/// Waits (using no CPU) until a process ends.
pub fn wait_for_exit(pid: u32) {
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => {
                let _ = WaitForSingleObject(h, u32::MAX) == WAIT_OBJECT_0;
                let _ = CloseHandle(h);
            }
            // Some protected games (anti-cheat) refuse even that: check now and then instead.
            Err(_) => {
                while processes().iter().any(|(p, _)| *p == pid) {
                    std::thread::sleep(Duration::from_secs(10));
                }
            }
        }
    }
}

/// Looks for the game in `dir` for up to `limit`; calls `found` once it's
/// running, then waits until it (and anything it hands over to) has closed.
/// Returns when it started and ended (seconds since 1970), if it ran.
pub fn watch_folder(dir: &Path, limit: Duration, found: impl FnOnce(i64)) -> Option<(i64, i64)> {
    let deadline = Instant::now() + limit;
    let mut pid = loop {
        if let Some(pid) = find_in(dir) {
            break pid;
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_secs(2));
    };
    let start = crate::paths::now_secs();
    found(start);
    loop {
        wait_for_exit(pid);
        // Did it hand over to another process in the same folder?
        let until = Instant::now() + HANDOVER;
        let mut next = None;
        while Instant::now() < until {
            if let Some(p) = find_in(dir) {
                next = Some(p);
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        match next {
            Some(p) => pid = p,
            None => return Some((start, crate::paths::now_secs() - HANDOVER.as_secs() as i64)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_processes() {
        assert!(is_inside(Path::new("C:\\Games\\Hades\\Hades.exe"), Path::new("c:/games/hades")));
        assert!(!is_inside(Path::new("C:\\Games\\Hades II\\x.exe"), Path::new("C:\\Games\\Hades")));
        assert!(ignored("UnityCrashHandler64.exe"));
        assert!(!ignored("Hades.exe"));
        // Something from Windows' folder is always running (e.g. explorer.exe or svchost.exe).
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        assert!(processes().iter().any(|(_, p)| is_inside(p, Path::new(&windir))));
        assert!(find_in(Path::new("C:\\Definitely\\Not\\A\\Folder")).is_none());
    }

    #[test]
    fn watching_a_folder() {
        // whoami runs from System32 and exits at once: the watch finds nothing
        // there that's "ours" for long, so it just checks the timing logic.
        let r = watch_folder(Path::new("C:\\Definitely\\Not\\A\\Folder"), Duration::from_millis(10), |_| {});
        assert!(r.is_none());
    }
}
