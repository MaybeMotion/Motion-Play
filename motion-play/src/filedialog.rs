//! Windows' own Open dialogs, each run on its own thread so the window keeps
//! drawing while one is open. The choice arrives over a channel (None if
//! the dialog was cancelled).

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    /// The file that starts a game: an .exe, script or shortcut.
    GameFile,
    /// A cover picture.
    Image,
    /// A start-in folder.
    Folder,
    /// A folder that holds games (Settings › Game folders).
    GameFolder,
}

pub fn open(owner_hwnd: isize, pick: Pick) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(run(owner_hwnd, pick));
    });
    rx
}

fn run(owner: isize, pick: Pick) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        match pick {
            Pick::GameFile => {
                let types = [
                    COMDLG_FILTERSPEC {
                        pszName: w!("Games and shortcuts (*.exe, *.lnk, *.url, *.bat, *.cmd)"),
                        pszSpec: w!("*.exe;*.lnk;*.url;*.bat;*.cmd"),
                    },
                    COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
                ];
                dialog.SetFileTypes(&types).ok()?;
                // Keep shortcuts as shortcuts (their own options and start-in folder still apply).
                dialog.SetOptions(options | FOS_NODEREFERENCELINKS | FOS_FORCEFILESYSTEM).ok()?;
                dialog.SetTitle(w!("Choose the game's .exe or shortcut")).ok()?;
            }
            Pick::Image => {
                let types = [
                    COMDLG_FILTERSPEC {
                        pszName: w!("Pictures (*.png, *.jpg, *.webp)"),
                        pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp"),
                    },
                    COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
                ];
                dialog.SetFileTypes(&types).ok()?;
                dialog.SetTitle(w!("Choose a cover picture (tall, like a game box, looks best)")).ok()?;
            }
            Pick::Folder => {
                dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
                dialog.SetTitle(w!("Choose the folder the game starts in")).ok()?;
            }
            Pick::GameFolder => {
                dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
                dialog.SetTitle(w!("Choose a folder of games (each game in a folder of its own)")).ok()?;
            }
        }
        let owner = (owner != 0).then(|| HWND(owner as *mut _));
        dialog.Show(owner).ok()?; // cancelled = error
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = PCWSTR(name.0).to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}
