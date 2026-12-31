use crate::capture::{compute_unified_dims, image_to_client_phys};
use crate::state::AppState;
use crate::window::{client_to_screen, validate_locked_window, WindowInfo};
use std::ffi::c_void;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSEINPUT, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
    VIRTUAL_KEY, VK_A, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10,
    VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_LEFT,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetCursorPos, GetForegroundWindow, GetLastActivePopup, GetSystemMetrics,
    GetWindowThreadProcessId, IsWindowVisible, SetCursorPos, SetForegroundWindow,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

const CF_UNICODETEXT: u32 = 13;
const WHEEL_DELTA: i32 = 120;

/// Four-layer control gate:
/// 1. Not emergency stopped
/// 2. allow_control == true (not read-only)
/// 3. Valid locked window (exists, visible, not minimized)
/// (Layer 4: coordinate bounds checked separately on every coordinate action)
pub fn check_control_gate(state: &AppState) -> Result<WindowInfo, String> {
    if state.is_emergency_stopped() {
        return Err("用户已触发急停，操作被拒绝（请先在 WxPilot 解除急停）".to_string());
    }
    if !state.is_control_allowed() {
        return Err("当前为只读模式，AI 操控已被拒绝（请在 WxPilot 顶部开启「允许 AI 操控」）".to_string());
    }
    let hwnd = state
        .locked_hwnd
        .read()
        .ok_or_else(|| "尚未锁定目标窗口，请先在 WxPilot 锁定小程序窗口".to_string())?;
    validate_locked_window(hwnd)
}

/// Validate image-space coordinates against the locked window and convert to physical client coords.
pub fn resolve_client_phys(
    win: &WindowInfo,
    img_x: f64,
    img_y: f64,
) -> Result<(i32, i32, u32, u32), String> {
    let phys_w = win.client_width as u32;
    let phys_h = win.client_height as u32;
    let (img_w, img_h, scale) = compute_unified_dims(phys_w, phys_h);
    let (px, py) = image_to_client_phys(img_x, img_y, img_w, img_h, phys_w, phys_h, scale)?;
    Ok((px, py, img_w, img_h))
}

/// Click or double-click at physical client coordinates inside the locked window.
/// Returns `true` if the target window confirmed foreground focus before clicking.
pub fn click_client_phys(
    win: &WindowInfo,
    phys_x: i32,
    phys_y: i32,
    double_click: bool,
    restore_cursor: bool,
) -> Result<bool, String> {
    if phys_x < 0 || phys_y < 0 || phys_x >= win.client_width || phys_y >= win.client_height {
        return Err(format!(
            "物理坐标 ({phys_x}, {phys_y}) 超出锁定窗口客户区 [0..{}, 0..{}]",
            win.client_width, win.client_height
        ));
    }

    let saved_cursor = if restore_cursor { get_cursor_pos() } else { None };
    let focused = bring_window_to_foreground(win.hwnd)?;

    let (sx, sy) = client_to_screen(win.hwnd, phys_x, phys_y)?;
    send_mouse_move_abs(sx, sy)?;
    thread::sleep(Duration::from_millis(25));

    send_mouse_click()?;
    if double_click {
        thread::sleep(Duration::from_millis(55));
        send_mouse_click()?;
    }

    if let Some((ox, oy)) = saved_cursor {
        thread::sleep(Duration::from_millis(45));
        unsafe {
            let _ = SetCursorPos(ox, oy);
        }
    }
    Ok(focused)
}

/// Scroll at physical client coordinates inside the locked window.
pub fn scroll_client_phys(
    win: &WindowInfo,
    phys_x: i32,
    phys_y: i32,
    direction: &str,
    steps: u32,
    restore_cursor: bool,
) -> Result<(), String> {
    if phys_x < 0 || phys_y < 0 || phys_x >= win.client_width || phys_y >= win.client_height {
        return Err("滚动坐标超出锁定窗口客户区边界".to_string());
    }

    let (flag, delta) = match direction.to_ascii_lowercase().as_str() {
        "up" => (MOUSEEVENTF_WHEEL, WHEEL_DELTA),
        "down" => (MOUSEEVENTF_WHEEL, -WHEEL_DELTA),
        "right" => (MOUSEEVENTF_HWHEEL, WHEEL_DELTA),
        "left" => (MOUSEEVENTF_HWHEEL, -WHEEL_DELTA),
        other => {
            return Err(format!(
                "不支持的滚动方向 \"{other}\"，仅支持 up / down / left / right"
            ))
        }
    };

    let count = steps.clamp(1, 20);
    let saved_cursor = if restore_cursor { get_cursor_pos() } else { None };
    bring_window_to_foreground(win.hwnd)?;

    let (sx, sy) = client_to_screen(win.hwnd, phys_x, phys_y)?;
    send_mouse_move_abs(sx, sy)?;
    thread::sleep(Duration::from_millis(20));

    for _ in 0..count {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: delta as u32,
                    dwFlags: flag,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        send_inputs(&[input])?;
        thread::sleep(Duration::from_millis(25));
    }

    if let Some((ox, oy)) = saved_cursor {
        thread::sleep(Duration::from_millis(40));
        unsafe {
            let _ = SetCursorPos(ox, oy);
        }
    }
    Ok(())
}

/// Stealth Unicode text input via clipboard backup -> Ctrl+V -> clipboard restore.
pub fn input_text_stealth(
    win: &WindowInfo,
    text: &str,
    clear_first: bool,
    press_enter: bool,
) -> Result<(), String> {
    bring_window_to_foreground(win.hwnd)?;

    let prev_clipboard = read_clipboard_text();
    write_clipboard_text(text)?;

    if clear_first {
        send_key_combo(VK_CONTROL, VK_A)?;
        thread::sleep(Duration::from_millis(25));
        send_vk_tap(VK_BACK)?;
        thread::sleep(Duration::from_millis(25));
    }

    send_key_combo(VK_CONTROL, VK_V)?;
    // Wait for Chromium / Mini Program input handler to consume clipboard
    thread::sleep(Duration::from_millis(120));

    if press_enter {
        send_vk_tap(VK_RETURN)?;
        thread::sleep(Duration::from_millis(35));
    }

    // Restore user's previous clipboard content cleanly
    match prev_clipboard {
        Some(orig) => {
            let _ = write_clipboard_text(&orig);
        }
        None => {
            let _ = clear_clipboard();
        }
    }

    Ok(())
}

/// Send a single named key to the locked window.
pub fn send_named_key(win: &WindowInfo, key_name: &str) -> Result<(), String> {
    let vk = parse_virtual_key(key_name)?;
    bring_window_to_foreground(win.hwnd)?;
    send_vk_tap(vk)
}

pub fn parse_virtual_key(key_name: &str) -> Result<VIRTUAL_KEY, String> {
    let trimmed = key_name.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "escape" | "esc" => Ok(VK_ESCAPE),
        "enter" | "return" => Ok(VK_RETURN),
        "backspace" | "back" => Ok(VK_BACK),
        "tab" => Ok(VK_TAB),
        "space" | " " => Ok(VK_SPACE),
        "delete" | "del" => Ok(VK_DELETE),
        "home" => Ok(VK_HOME),
        "end" => Ok(VK_END),
        "pageup" | "pgup" => Ok(VK_PRIOR),
        "pagedown" | "pgdn" => Ok(VK_NEXT),
        "up" | "arrowup" => Ok(VK_UP),
        "down" | "arrowdown" => Ok(VK_DOWN),
        "left" | "arrowleft" => Ok(VK_LEFT),
        "right" | "arrowright" => Ok(VK_RIGHT),
        "f1" => Ok(VK_F1),
        "f2" => Ok(VK_F2),
        "f3" => Ok(VK_F3),
        "f4" => Ok(VK_F4),
        "f5" => Ok(VK_F5),
        "f6" => Ok(VK_F6),
        "f7" => Ok(VK_F7),
        "f8" => Ok(VK_F8),
        "f9" => Ok(VK_F9),
        "f10" => Ok(VK_F10),
        "f11" => Ok(VK_F11),
        "f12" => Ok(VK_F12),
        single if single.len() == 1 => {
            let b = single.as_bytes()[0].to_ascii_uppercase();
            if b.is_ascii_alphanumeric() {
                Ok(VIRTUAL_KEY(b as u16))
            } else {
                Err(format!("不支持的按键名称 \"{key_name}\""))
            }
        }
        _ => Err(format!(
            "不支持的按键名称 \"{key_name}\"（支持 Escape/Enter/Backspace/Tab/Space/PageUp/PageDown/Home/End/Delete/Up/Down/Left/Right/F1-F12 或单个字母数字）"
        )),
    }
}

fn bring_window_to_foreground(hwnd_raw: isize) -> Result<bool, String> {
    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        // If the target window currently owns a visible modal/guide popup (e.g. native WeChat overlay),
        // focus the active popup instead of pulling focus away back to the parent window.
        let popup = GetLastActivePopup(hwnd);
        let target_hwnd = if !popup.is_invalid()
            && popup != hwnd
            && IsWindowVisible(popup).as_bool()
        {
            popup
        } else {
            hwnd
        };

        let cur_fg = GetForegroundWindow();
        if cur_fg == target_hwnd || cur_fg == hwnd {
            return Ok(true);
        }

        let _ = SetForegroundWindow(target_hwnd);
        let after_fg = GetForegroundWindow();
        if after_fg == target_hwnd || after_fg == hwnd {
            thread::sleep(Duration::from_millis(60));
            return Ok(true);
        }

        // Standard Win32 foreground handoff fallback (no process injection)
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached = if fg_tid != 0 && fg_tid != cur_tid {
            AttachThreadInput(cur_tid, fg_tid, true).as_bool()
        } else {
            false
        };

        let _ = BringWindowToTop(target_hwnd);
        let _ = SetForegroundWindow(target_hwnd);

        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }

        let fg_now = GetForegroundWindow();
        if fg_now != target_hwnd && fg_now != hwnd {
            // Brief Alt pulse releases Windows foreground lock in some desktop states
            let _ = send_vk_tap(VK_MENU);
            let _ = SetForegroundWindow(target_hwnd);
        }

        thread::sleep(Duration::from_millis(60));
        let final_fg = GetForegroundWindow();
        Ok(final_fg == target_hwnd || final_fg == hwnd)
    }
}

fn get_cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

fn send_mouse_move_abs(screen_x: i32, screen_y: i32) -> Result<(), String> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2);

        let norm_x = (((screen_x - vx) as f64 * 65535.0) / ((vw - 1) as f64)).round() as i32;
        let norm_y = (((screen_y - vy) as f64 * 65535.0) / ((vh - 1) as f64)).round() as i32;

        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: norm_x,
                    dy: norm_y,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        send_inputs(&[input])
    }
}

fn send_mouse_click() -> Result<(), String> {
    let down = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_LEFTDOWN,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let up = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_LEFTUP,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // Split down/up with a 25ms press duration so Chromium/Mini Program tap handlers reliably register
    send_inputs(&[down])?;
    thread::sleep(Duration::from_millis(25));
    send_inputs(&[up])
}

fn send_vk_tap(vk: VIRTUAL_KEY) -> Result<(), String> {
    let down = kb_input(vk, false);
    let up = kb_input(vk, true);
    send_inputs(&[down, up])
}

fn send_key_combo(modifier: VIRTUAL_KEY, key: VIRTUAL_KEY) -> Result<(), String> {
    let seq = [
        kb_input(modifier, false),
        kb_input(key, false),
        kb_input(key, true),
        kb_input(modifier, true),
    ];
    send_inputs(&seq)
}

fn kb_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(format!(
            "SendInput 发送不完整（期望 {}，实际 {}），可能目标窗口权限高于 WxPilot（UIPI）",
            inputs.len(),
            sent
        ));
    }
    Ok(())
}

fn open_clipboard_retry() -> Result<(), String> {
    for _ in 0..6 {
        if unsafe { OpenClipboard(None).is_ok() } {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(15));
    }
    Err("无法打开系统剪贴板（被其他程序占用）".to_string())
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return None;
        }
    }
    if open_clipboard_retry().is_err() {
        return None;
    }
    let result = unsafe {
        let Ok(handle) = GetClipboardData(CF_UNICODETEXT) else {
            let _ = CloseClipboard();
            return None;
        };
        let ptr = GlobalLock(HGLOBAL(handle.0)) as *const u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(HGLOBAL(handle.0));
        Some(text)
    };
    unsafe {
        let _ = CloseClipboard();
    }
    result
}

fn write_clipboard_text(text: &str) -> Result<(), String> {
    open_clipboard_retry()?;
    let res = unsafe {
        if EmptyClipboard().is_err() {
            return Err("清空剪贴板失败".to_string());
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let byte_len = wide.len() * std::mem::size_of::<u16>();

        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)
            .map_err(|e| format!("GlobalAlloc 失败: {e}"))?;
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            return Err("GlobalLock 失败".to_string());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);

        SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0)))
            .map_err(|e| format!("SetClipboardData 失败: {e}"))?;
        Ok(())
    };
    unsafe {
        let _ = CloseClipboard();
    }
    res
}

fn clear_clipboard() -> Result<(), String> {
    open_clipboard_retry()?;
    unsafe {
        let _ = EmptyClipboard();
        let _ = CloseClipboard();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn key_parser_handles_common_keys() {
        assert_eq!(parse_virtual_key("Escape").unwrap(), VK_ESCAPE);
        assert_eq!(parse_virtual_key("Enter").unwrap(), VK_RETURN);
        assert_eq!(parse_virtual_key("PageDown").unwrap(), VK_NEXT);
        assert_eq!(parse_virtual_key("a").unwrap(), VIRTUAL_KEY(b'A' as u16));
        assert!(parse_virtual_key("UnknownMegaKey").is_err());
    }

    #[test]
    fn control_gate_rejects_readonly_and_emergency() {
        let state = AppState::with_config(AppConfig::default());
        assert!(check_control_gate(&state).unwrap_err().contains("只读"));

        state.set_allow_control(true).unwrap();
        assert!(check_control_gate(&state).unwrap_err().contains("尚未锁定"));

        state.trigger_emergency_stop("test");
        assert!(check_control_gate(&state).unwrap_err().contains("急停"));
    }
}
