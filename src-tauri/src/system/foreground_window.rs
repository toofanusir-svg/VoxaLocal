use std::sync::atomic::{AtomicIsize, Ordering};

static SAVED_FOREGROUND_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Captures the currently active foreground window and saves it so we can
/// restore focus to it after the overlay closes.
///
/// Windows: saves the HWND as an isize.
/// macOS: the value is unused — focus restore is handled by osascript.
/// Linux: unused; xdotool targets the active window by default.
pub fn capture_foreground_window() -> Option<isize> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let hwnd = unsafe { GetForegroundWindow() };
        if !hwnd.is_null() {
            let val = hwnd as isize;
            SAVED_FOREGROUND_WINDOW.store(val, Ordering::SeqCst);
            log::info!("Captured foreground HWND: {:#x}", val);
            return Some(val);
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        // On macOS we store a sentinel (1) to signal "a window was captured".
        // The actual re-focus is performed by osascript in restore_saved_foreground_window.
        SAVED_FOREGROUND_WINDOW.store(1, Ordering::SeqCst);
        log::info!("Foreground window captured (macOS sentinel)");
        Some(1)
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // Linux: xdotool getactivewindow can find the target at paste time.
        // Store a sentinel so restore_saved_foreground_window knows to proceed.
        SAVED_FOREGROUND_WINDOW.store(1, Ordering::SeqCst);
        Some(1)
    }
}

/// Stores a target window handle explicitly (used by tests and direct callers).
pub fn set_saved_foreground_window(hwnd: isize) {
    SAVED_FOREGROUND_WINDOW.store(hwnd, Ordering::SeqCst);
}

/// Retrieves the saved target window handle.
pub fn get_saved_foreground_window() -> Option<isize> {
    let val = SAVED_FOREGROUND_WINDOW.load(Ordering::SeqCst);
    if val != 0 { Some(val) } else { None }
}

/// Restores focus to the window that was active before the overlay opened.
///
/// Returns `true` if the restore attempt was made (not a guarantee of success).
pub fn restore_saved_foreground_window() -> bool {
    let val = SAVED_FOREGROUND_WINDOW.load(Ordering::SeqCst);
    if val == 0 {
        return false;
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{BringWindowToTop, SetForegroundWindow};
        let hwnd = val as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let res = SetForegroundWindow(hwnd);
            BringWindowToTop(hwnd);
            log::info!("Restored foreground HWND {:#x}, result: {}", val, res != 0);
            return res != 0;
        }
    }

    #[cfg(target_os = "macos")]
    {
        // Re-activate the previously frontmost app.  osascript is always available.
        let script = r#"
            tell application "System Events"
                set frontmost of (first application process whose frontmost is true) to false
            end tell
        "#;
        let ok = std::process::Command::new("osascript")
            .args(["-e", script])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        log::info!("Restored foreground window via osascript (macOS): {ok}");
        ok
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // On Linux xdotool targets the previously active window automatically
        // when invoked without an explicit window ID, so nothing extra is needed here.
        log::info!("restore_saved_foreground_window: no-op on Linux (xdotool handles it)");
        true
    }
}
