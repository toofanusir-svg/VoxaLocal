use crate::system::foreground_window::restore_saved_foreground_window;
use std::thread;
use std::time::Duration;

/// Pastes text into the previously focused application window.
/// 1. Copies text to clipboard.
/// 2. Restores focus to the target window.
/// 3. Emits synthetic paste keystrokes (Ctrl+V on Windows/Linux, Cmd+V on macOS).
pub fn paste_text_to_active_app(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }

    set_clipboard_text(text)?;
    restore_saved_foreground_window();

    // Allow the OS window manager to complete the focus switch before sending keystrokes.
    thread::sleep(Duration::from_millis(80));

    send_paste_shortcut()?;

    Ok(())
}

// ── Clipboard ────────────────────────────────────────────────────────────────

fn set_clipboard_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
        };
        use windows_sys::Win32::System::Memory::{
            GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
        };

        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes_len = wide.len() * 2;

        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Err("Failed to open Windows clipboard".to_string());
            }
            EmptyClipboard();
            let h_mem = GlobalAlloc(GMEM_MOVEABLE, bytes_len);
            if h_mem.is_null() {
                CloseClipboard();
                return Err("Failed to allocate global memory for clipboard".to_string());
            }
            let p_mem = GlobalLock(h_mem);
            if p_mem.is_null() {
                CloseClipboard();
                return Err("Failed to lock clipboard memory".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, p_mem as *mut u8, bytes_len);
            GlobalUnlock(h_mem);
            const CF_UNICODETEXT: u32 = 13;
            SetClipboardData(CF_UNICODETEXT, h_mem);
            CloseClipboard();
        }

        log::info!("Clipboard: wrote {} UTF-16 code units (Windows)", wide.len());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        // pbcopy is available on every macOS installation.
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut child = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("pbcopy spawn failed: {e}"))?;

        if let Some(stdin) = child.stdin.as_mut() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| format!("pbcopy write failed: {e}"))?;
        }
        let status = child.wait().map_err(|e| format!("pbcopy wait failed: {e}"))?;
        if !status.success() {
            return Err("pbcopy exited with non-zero status".to_string());
        }
        log::info!("Clipboard: wrote {} bytes via pbcopy (macOS)", text.len());
        Ok(())
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // Linux: try wl-copy (Wayland) first, then xclip (X11), then xsel.
        set_clipboard_linux(text)
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn set_clipboard_linux(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    // Wayland
    if let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .spawn()
    {
        if let Some(stdin) = child.stdin.as_mut() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            log::info!("Clipboard: wrote via wl-copy (Wayland)");
            return Ok(());
        }
    }

    // X11 — xclip
    if let Ok(mut child) = Command::new("xclip")
        .args(["-selection", "clipboard"])
        .stdin(Stdio::piped())
        .spawn()
    {
        if let Some(stdin) = child.stdin.as_mut() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            log::info!("Clipboard: wrote via xclip (X11)");
            return Ok(());
        }
    }

    // X11 — xsel fallback
    if let Ok(mut child) = Command::new("xsel")
        .args(["--clipboard", "--input"])
        .stdin(Stdio::piped())
        .spawn()
    {
        if let Some(stdin) = child.stdin.as_mut() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().map(|s| s.success()).unwrap_or(false) {
            log::info!("Clipboard: wrote via xsel (X11)");
            return Ok(());
        }
    }

    Err("No clipboard tool found. Install wl-copy (Wayland) or xclip/xsel (X11).".to_string())
}

// ── Paste keystroke ──────────────────────────────────────────────────────────

fn send_paste_shortcut() -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
        };

        const VK_V: u16 = 0x56;

        unsafe {
            let mut inputs: [INPUT; 4] = std::mem::zeroed();

            inputs[0].r#type = INPUT_KEYBOARD;
            inputs[0].Anonymous.ki = KEYBDINPUT { wVk: VK_CONTROL, wScan: 0, dwFlags: 0, time: 0, dwExtraInfo: 0 };

            inputs[1].r#type = INPUT_KEYBOARD;
            inputs[1].Anonymous.ki = KEYBDINPUT { wVk: VK_V, wScan: 0, dwFlags: 0, time: 0, dwExtraInfo: 0 };

            inputs[2].r#type = INPUT_KEYBOARD;
            inputs[2].Anonymous.ki = KEYBDINPUT { wVk: VK_V, wScan: 0, dwFlags: KEYEVENTF_KEYUP, time: 0, dwExtraInfo: 0 };

            inputs[3].r#type = INPUT_KEYBOARD;
            inputs[3].Anonymous.ki = KEYBDINPUT { wVk: VK_CONTROL, wScan: 0, dwFlags: KEYEVENTF_KEYUP, time: 0, dwExtraInfo: 0 };

            let sent = SendInput(4, inputs.as_ptr() as *mut _, std::mem::size_of::<INPUT>() as i32);
            if sent != 4 {
                log::warn!("SendInput: sent {}/4 events", sent);
            } else {
                log::info!("Sent Ctrl+V to foreground window (Windows)");
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        // CGEventPost Cmd+V via osascript — no extra crates needed.
        let script = r#"tell application "System Events" to keystroke "v" using command down"#;
        let status = std::process::Command::new("osascript")
            .args(["-e", script])
            .status()
            .map_err(|e| format!("osascript failed: {e}"))?;
        if !status.success() {
            return Err("osascript Cmd+V returned non-zero".to_string());
        }
        log::info!("Sent Cmd+V via osascript (macOS)");
        Ok(())
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        // Linux: xdotool (X11) or wtype (Wayland)
        if std::process::Command::new("xdotool")
            .args(["key", "--clearmodifiers", "ctrl+v"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            log::info!("Sent Ctrl+V via xdotool (X11)");
            return Ok(());
        }

        if std::process::Command::new("wtype")
            .args(["-M", "ctrl", "-k", "v", "-m", "ctrl"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            log::info!("Sent Ctrl+V via wtype (Wayland)");
            return Ok(());
        }

        log::warn!("No keystroke tool found (xdotool/wtype). Text was copied to clipboard only.");
        Ok(())
    }
}
