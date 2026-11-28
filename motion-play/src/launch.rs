//! Starting games. Each launch runs on its own thread, so the window never
//! waits on Windows (a UAC prompt or a slow network drive can take seconds),
//! and reports back over a channel: started, failed, and later exited.
//!
//! Stage 1 knows a game has exited when the process it started ends. For
//! games started through a store's client (or a launcher that starts the real
//! game and quits), Stage 5's playtime tracker finds the real game process.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

use eframe::egui;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::providers::LaunchPlan;

/// Hides the console window of `cmd.exe` when running .bat/.cmd files.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Windows' "this program needs administrator rights" error.
const ERROR_ELEVATION_REQUIRED: i32 = 740;

pub enum LaunchEvent {
    /// The game started. `tracked`: MotionPlay can tell when it closes.
    Started { game_id: i64, tracked: bool },
    Failed { game_id: i64, why: String },
    Exited { game_id: i64 },
}

/// Starts a game in the background; events arrive on `tx`.
pub fn start(ctx: &egui::Context, tx: Sender<LaunchEvent>, game_id: i64, plan: LaunchPlan) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let send = |e: LaunchEvent| {
            let _ = tx.send(e);
            ctx.request_repaint();
        };
        match run(&plan) {
            Ok(Some(waiter)) => {
                send(LaunchEvent::Started { game_id, tracked: true });
                waiter.wait();
                send(LaunchEvent::Exited { game_id });
            }
            Ok(None) => send(LaunchEvent::Started { game_id, tracked: false }),
            Err(why) => send(LaunchEvent::Failed { game_id, why }),
        }
    });
}

/// Opens a link (a store's install/uninstall link, a web page) without
/// following what it starts. Runs on its own thread with COM set up; store
/// links return straight away, so waiting for the answer is fine.
pub fn open_detached(target: &str) -> Result<(), String> {
    let target = target.to_string();
    std::thread::spawn(move || {
        shell_execute(&target, "", None).map(|w| {
            if let Some(Waiter::Handle(h)) = w {
                unsafe {
                    let _ = CloseHandle(HANDLE(h as *mut _));
                }
            }
        })
    })
    .join()
    .unwrap_or_else(|_| Err("Couldn't open the link.".to_string()))
}

/// Starts a program with arguments and doesn't follow it (e.g. a store's uninstaller).
pub fn run_detached(path: &Path, args: &str) -> Result<(), String> {
    let mut cmd = Command::new(path);
    if !args.is_empty() {
        cmd.raw_arg(args);
    }
    if let Some(dir) = path.parent() {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| format!("Couldn't start {}: {e}", file_name(path)))
}

/// Something to wait on until the game closes.
enum Waiter {
    Child(std::process::Child),
    /// A process handle from ShellExecuteEx (kept as a number so it can cross threads).
    Handle(isize),
}

impl Waiter {
    fn wait(self) {
        match self {
            Waiter::Child(mut c) => {
                let _ = c.wait();
            }
            Waiter::Handle(h) => unsafe {
                let h = HANDLE(h as *mut _);
                WaitForSingleObject(h, INFINITE);
                let _ = CloseHandle(h);
            },
        }
    }
}

fn run(plan: &LaunchPlan) -> Result<Option<Waiter>, String> {
    match plan {
        LaunchPlan::Exe { path, args, cwd } => {
            let dir = start_dir(path, cwd.as_deref());
            let mut cmd = Command::new(path);
            if !args.is_empty() {
                // Passed exactly as typed, like a shortcut's "Target" box.
                cmd.raw_arg(args);
            }
            if let Some(d) = &dir {
                cmd.current_dir(d);
            }
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match cmd.spawn() {
                Ok(child) => Ok(Some(Waiter::Child(child))),
                // Games (and their launchers) that ask for administrator rights:
                // let Windows show the UAC prompt.
                Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
                    shell_execute(&path.to_string_lossy(), args, dir.as_deref())
                }
                Err(e) => Err(format!("Windows couldn't start {}: {e}", file_name(path))),
            }
        }
        LaunchPlan::Script { path, args, cwd } => {
            let dir = start_dir(path, cwd.as_deref());
            let mut cmd = Command::new("cmd.exe");
            // cmd's own quoting: /c ""C:\path with spaces\run.bat" args"
            cmd.raw_arg(format!("/d /c \"\"{}\" {}\"", path.display(), args));
            if let Some(d) = &dir {
                cmd.current_dir(d);
            }
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            cmd.spawn()
                .map(|c| Some(Waiter::Child(c)))
                .map_err(|e| format!("Windows couldn't run {}: {e}", file_name(path)))
        }
        LaunchPlan::Shell { target, args, cwd } => {
            let dir = cwd.clone().or_else(|| {
                let p = Path::new(target);
                (p.is_absolute() && p.exists()).then(|| p.parent().map(Path::to_path_buf)).flatten()
            });
            shell_execute(target, args, dir.as_deref())
        }
    }
}

/// The folder a game starts in: the one chosen, else the game's own folder
/// (many games can't find their files otherwise).
fn start_dir(path: &Path, chosen: Option<&Path>) -> Option<PathBuf> {
    chosen.map(Path::to_path_buf).or_else(|| path.parent().map(Path::to_path_buf))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// Opens anything the way Explorer would (shortcuts, links, store URIs, exes
/// that need UAC). Returns the process to wait on, when Windows gives one.
fn shell_execute(target: &str, args: &str, dir: Option<&Path>) -> Result<Option<Waiter>, String> {
    let file = HSTRING::from(target);
    let params = HSTRING::from(args);
    let dir_h = dir.map(|d| HSTRING::from(d.as_os_str()));
    unsafe {
        // The shell needs COM on the calling thread (each launch has its own thread).
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(params.as_ptr()) },
            lpDirectory: dir_h.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(shell_error(target, e.code().0));
        }
        if info.hProcess.is_invalid() {
            Ok(None)
        } else {
            Ok(Some(Waiter::Handle(info.hProcess.0 as isize)))
        }
    }
}

/// A readable message for ShellExecuteEx's errors.
fn shell_error(target: &str, hresult: i32) -> String {
    // Win32 errors come wrapped as 0x8007xxxx.
    let code = if (hresult as u32) & 0xFFFF_0000 == 0x8007_0000 { hresult & 0xFFFF } else { hresult };
    match code {
        2 | 3 => format!("Can't find {target}. It may have been moved or deleted."),
        5 => format!("Windows refused to open {target} (access denied)."),
        1155 => format!("Windows doesn't know how to open {target}. Is the app or store it belongs to installed?"),
        1223 => "The game wasn't started: the administrator prompt was cancelled.".to_string(),
        _ => format!("Windows couldn't open {target} (error {code:#x})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_messages() {
        assert!(shell_error("x", 0x8007_0002u32 as i32).starts_with("Can't find x"));
        assert!(shell_error("x", 0x8007_04C7u32 as i32).contains("cancelled"));
        assert!(shell_error("x", 0x8007_0483u32 as i32).contains("doesn't know how"));
    }

    #[test]
    fn launches_report_started_then_exited() {
        let ctx = egui::Context::default();
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        // whoami: a tiny console tool that exits straight away (no window from a test run).
        let plan = LaunchPlan::Exe { path: Path::new(&windir).join("System32\\whoami.exe"), args: "/?".into(), cwd: None };
        let (tx, rx) = std::sync::mpsc::channel();
        start(&ctx, tx, 7, plan);
        let wait = std::time::Duration::from_secs(10);
        assert!(matches!(rx.recv_timeout(wait), Ok(LaunchEvent::Started { game_id: 7, tracked: true })));
        assert!(matches!(rx.recv_timeout(wait), Ok(LaunchEvent::Exited { game_id: 7 })));

        let (tx, rx) = std::sync::mpsc::channel();
        start(&ctx, tx, 8, LaunchPlan::Exe { path: PathBuf::from("C:\\definitely\\not\\here.exe"), args: String::new(), cwd: None });
        assert!(matches!(rx.recv_timeout(wait), Ok(LaunchEvent::Failed { game_id: 8, .. })));
    }

    #[test]
    fn start_folder_defaults_to_the_games_folder() {
        let p = Path::new("C:\\Games\\Hades\\Hades.exe");
        assert_eq!(start_dir(p, None), Some(PathBuf::from("C:\\Games\\Hades")));
        assert_eq!(start_dir(p, Some(Path::new("D:\\x"))), Some(PathBuf::from("D:\\x")));
    }
}
