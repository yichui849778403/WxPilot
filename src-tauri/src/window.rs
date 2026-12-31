use serde::{Deserialize, Serialize};
use std::path::Path;
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetClientRect, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
};

pub const MIN_WINDOW_DIM: i32 = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub process_name: String,
    pub title: String,
    pub class_name: String,
    pub client_width: i32,
    pub client_height: i32,
    pub window_width: i32,
    pub window_height: i32,
    pub dpi: u32,
    pub minimized: bool,
}

struct EnumContext {
    include_all: bool,
    self_pid: u32,
    results: Vec<WindowInfo>,
}

pub fn list_windows(include_all: bool) -> Vec<WindowInfo> {
    let mut ctx = EnumContext {
        include_all,
        self_pid: unsafe { GetCurrentProcessId() },
        results: Vec::new(),
    };

    unsafe {
        let _ = EnumWindows(
            Some(enum_window_proc),
            LPARAM((&mut ctx as *mut EnumContext) as isize),
        );
    }

    // Sort WeChatAppEx windows first, then by title
    ctx.results.sort_by(|a, b| {
        let a_wx = is_wechat_miniapp_process(&a.process_name);
        let b_wx = is_wechat_miniapp_process(&b.process_name);
        b_wx.cmp(&a_wx)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    ctx.results
}

pub fn is_wechat_miniapp_process(process_name: &str) -> bool {
    let lower = process_name.to_ascii_lowercase();
    lower == "wechatappex.exe" || lower == "wechatappex"
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumContext);

    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }

    // Skip cloaked UWP/Shell windows
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.self_pid {
        return BOOL(1);
    }

    let process_name = match get_process_name(pid) {
        Some(name) => name,
        None => return BOOL(1),
    };

    if !ctx.include_all && !is_wechat_miniapp_process(&process_name) {
        return BOOL(1);
    }

    let title = get_window_title(hwnd);
    if title.trim().is_empty() {
        return BOOL(1);
    }

    let minimized = IsIconic(hwnd).as_bool();
    let mut cr = RECT::default();
    let mut wr = RECT::default();
    if GetClientRect(hwnd, &mut cr).is_err() || GetWindowRect(hwnd, &mut wr).is_err() {
        return BOOL(1);
    }
    let client_width = cr.right - cr.left;
    let client_height = cr.bottom - cr.top;
    let window_width = wr.right - wr.left;
    let window_height = wr.bottom - wr.top;

    // Allow minimized WeChatAppEx windows to appear in picker with a minimized badge,
    // but require minimum dimensions when visible and unminimized
    if !minimized && (client_width < MIN_WINDOW_DIM || client_height < MIN_WINDOW_DIM) {
        return BOOL(1);
    }

    let class_name = get_class_name(hwnd);
    let dpi = get_window_dpi(hwnd);

    ctx.results.push(WindowInfo {
        hwnd: hwnd.0 as isize,
        pid,
        process_name,
        title,
        class_name,
        client_width,
        client_height,
        window_width,
        window_height,
        dpi,
        minimized,
    });

    BOOL(1)
}

/// Real-time validation before EVERY capture/input operation on the locked window.
pub fn validate_locked_window(hwnd_raw: isize) -> Result<WindowInfo, String> {
    if hwnd_raw == 0 {
        return Err("尚未锁定目标窗口，请在 WxPilot 顶部选择一个小程序窗口并点击锁定".to_string());
    }
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err("锁定的目标窗口已关闭或句柄失效，请刷新列表并重新锁定".to_string());
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return Err("锁定的目标窗口当前不可见，请将其显示后再操作".to_string());
        }
        if IsIconic(hwnd).as_bool() {
            return Err("锁定的目标窗口当前处于最小化状态，请先还原窗口后再操作".to_string());
        }

        let mut cr = RECT::default();
        let mut wr = RECT::default();
        GetClientRect(hwnd, &mut cr).map_err(|e| format!("读取目标窗口客户区尺寸失败: {e}"))?;
        GetWindowRect(hwnd, &mut wr).map_err(|e| format!("读取目标窗口外框尺寸失败: {e}"))?;

        let client_width = cr.right - cr.left;
        let client_height = cr.bottom - cr.top;
        if client_width <= 0 || client_height <= 0 {
            return Err("目标窗口客户区尺寸异常（宽或高为 0），无法操作".to_string());
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process_name = get_process_name(pid).unwrap_or_else(|| "unknown.exe".to_string());
        let title = get_window_title(hwnd);
        let class_name = get_class_name(hwnd);
        let dpi = get_window_dpi(hwnd);

        Ok(WindowInfo {
            hwnd: hwnd_raw,
            pid,
            process_name,
            title,
            class_name,
            client_width,
            client_height,
            window_width: wr.right - wr.left,
            window_height: wr.bottom - wr.top,
            dpi,
            minimized: false,
        })
    }
}

pub fn client_to_screen(hwnd_raw: isize, client_x: i32, client_y: i32) -> Result<(i32, i32), String> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let mut pt = POINT {
        x: client_x,
        y: client_y,
    };
    unsafe {
        if !ClientToScreen(hwnd, &mut pt).as_bool() {
            return Err("ClientToScreen 坐标转换失败".to_string());
        }
    }
    Ok((pt.x, pt.y))
}

pub fn get_window_rect(hwnd_raw: isize) -> Result<RECT, String> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let mut wr = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut wr).map_err(|e| format!("GetWindowRect 失败: {e}"))?;
    }
    Ok(wr)
}

fn get_window_dpi(hwnd: HWND) -> u32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        96
    } else {
        dpi
    }
}

fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let written = GetWindowTextW(hwnd, &mut buf);
        if written <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

fn get_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; 256];
        let written = GetClassNameW(hwnd, &mut buf);
        if written <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

fn get_process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        Path::new(&full)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wechat_process_filter_is_case_insensitive() {
        assert!(is_wechat_miniapp_process("WeChatAppEx.exe"));
        assert!(is_wechat_miniapp_process("wechatappex.exe"));
        assert!(is_wechat_miniapp_process("WeChatAppEx"));
        assert!(!is_wechat_miniapp_process("Weixin.exe"));
        assert!(!is_wechat_miniapp_process("chrome.exe"));
    }

    #[test]
    fn invalid_hwnd_rejected_cleanly() {
        assert!(validate_locked_window(0).is_err());
        assert!(validate_locked_window(-1234567).is_err());
    }
}
