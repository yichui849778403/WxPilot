use crate::state::AppState;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    VK_F9,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PostThreadMessageW, MSG, WM_HOTKEY, WM_QUIT,
};

const HOTKEY_ID: i32 = 0x5758; // "WX"

pub struct HotkeyGuard {
    thread_id: Arc<AtomicU32>,
}

impl HotkeyGuard {
    /// Start global emergency-stop hotkey listener thread.
    /// Registers `F9` first; falls back to `Ctrl+Shift+F9` if occupied.
    /// Never registers `Ctrl+Shift+Esc` (reserved by Windows Task Manager).
    pub fn start(state: Arc<AppState>) -> Self {
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_clone = thread_id.clone();

        thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            tid_clone.store(tid, Ordering::SeqCst);

            let registered_label = if RegisterHotKey(
                None,
                HOTKEY_ID,
                HOT_KEY_MODIFIERS(MOD_NOREPEAT.0),
                VK_F9.0 as u32,
            )
            .is_ok()
            {
                Some("F9")
            } else if RegisterHotKey(
                None,
                HOTKEY_ID,
                HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
                VK_F9.0 as u32,
            )
            .is_ok()
            {
                Some("Ctrl+Shift+F9")
            } else {
                None
            };

            match registered_label {
                Some(label) => {
                    *state.active_hotkey.write() = label.to_string();
                    state.emit_state();
                }
                None => {
                    *state.active_hotkey.write() = "注册失败（请用界面急停）".to_string();
                    state.emit_state();
                    return;
                }
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID {
                    let key_label = state.active_hotkey.read().clone();
                    state.trigger_emergency_stop(&format!("全局热键 {key_label}"));
                }
            }

            let _ = UnregisterHotKey(None, HOTKEY_ID);
        });

        Self { thread_id }
    }

    pub fn stop(&self) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for HotkeyGuard {
    fn drop(&mut self) {
        self.stop();
    }
}
