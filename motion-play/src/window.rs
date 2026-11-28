//! Keeping MotionPlay out of the way while you play.
//!
//! When a game starts, MotionPlay minimises. Nothing draws while minimised,
//! so a few seconds later its memory (mostly the graphics driver's) is handed
//! back to Windows; it comes back by itself when the window is opened again.
//! Stage 6 adds hiding to the tray.

use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::IsIconic;

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Frees memory in 4 s, if the window is still minimised by then.
pub fn trim_memory_soon(hwnd: isize) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        let still_minimised = hwnd != 0 && unsafe { IsIconic(HWND(hwnd as *mut _)).as_bool() };
        if GENERATION.load(Ordering::SeqCst) == generation && still_minimised {
            unsafe {
                let _ = EmptyWorkingSet(GetCurrentProcess());
            }
        }
    });
}
