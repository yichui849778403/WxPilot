use crate::config::{is_loopback_host, load_config, AppConfig};
use crate::window::WindowInfo;
use chrono::Local;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;
use uuid::Uuid;

pub const MAX_AUDIT_ENTRIES: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordSpan {
    pub char_start: usize,
    pub char_end: usize,
    /// Bounding box in unified snapshot image pixel coordinates: [x, y, w, h]
    pub bbox: [i32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrItem {
    pub id: usize,
    pub text: String,
    /// Center X in unified snapshot image pixel coordinates
    pub x: i32,
    /// Center Y in unified snapshot image pixel coordinates
    pub y: i32,
    /// [x, y, width, height] in unified snapshot image pixel coordinates
    pub bbox: [i32; 4],
    /// [norm_x, norm_y] in 0..1000 normalized reference space
    pub norm: [i32; 2],
    /// Internal per-word spans used for accurate substring click targeting
    #[serde(skip)]
    pub word_spans: Vec<WordSpan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotData {
    pub id: String,
    pub captured_at: String,
    pub window_hwnd: isize,
    pub window_title: String,
    pub phys_width: u32,
    pub phys_height: u32,
    pub img_width: u32,
    pub img_height: u32,
    pub scale: f64,
    pub dpi: u32,
    pub capture_method: String,
    pub mime_type: String,
    pub image_base64: String,
    pub ocr_language: Option<String>,
    pub ocr_warning: Option<String>,
    pub ocr_items: Vec<OcrItem>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClickMarker {
    pub x: i32,
    pub y: i32,
    pub img_width: u32,
    pub img_height: u32,
    pub purpose: String,
    pub label: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: String,
    pub timestamp: String,
    pub action: String, // SNAPSHOT | CLICK | INPUT | SCROLL | KEY | BLOCKED | EMERGENCY | STATUS
    pub target: String,
    pub purpose: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub img_width: Option<u32>,
    pub img_height: Option<u32>,
    pub duration_ms: u64,
    pub ok: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeStatus {
    pub locked_hwnd: Option<isize>,
    pub locked_window: Option<WindowInfo>,
    pub locked_window_error: Option<String>,
    pub last_locked_title: Option<String>,
    pub allow_control: bool,
    pub emergency_stopped: bool,
    pub active_hotkey: String,
    pub mcp_running: bool,
    pub mcp_bind_host: String,
    pub mcp_port: u16,
    pub mcp_auth_required: bool,
    pub last_snapshot_at: Option<String>,
    pub config: AppConfig,
}

pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub locked_hwnd: RwLock<Option<isize>>,
    pub last_locked_title: RwLock<Option<String>>,
    pub last_locked_process: RwLock<Option<String>>,
    pub allow_control: AtomicBool,
    pub emergency_stopped: AtomicBool,
    pub active_hotkey: RwLock<String>,
    pub mcp_running: AtomicBool,
    pub mcp_active_bind: RwLock<Option<(String, u16, bool)>>,
    pub mcp_shutdown: Mutex<Option<oneshot::Sender<()>>>,
    pub last_snapshot: RwLock<Option<SnapshotData>>,
    pub last_click: RwLock<Option<ClickMarker>>,
    pub audit_log: RwLock<VecDeque<AuditEntry>>,
    pub app_handle: OnceLock<AppHandle>,
}

impl AppState {
    pub fn new() -> Self {
        Self::with_config(load_config())
    }

    pub fn with_config(cfg: AppConfig) -> Self {
        Self {
            config: RwLock::new(cfg),
            locked_hwnd: RwLock::new(None),
            last_locked_title: RwLock::new(None),
            last_locked_process: RwLock::new(None),
            allow_control: AtomicBool::new(false),
            emergency_stopped: AtomicBool::new(false),
            active_hotkey: RwLock::new("未注册".to_string()),
            mcp_running: AtomicBool::new(false),
            mcp_active_bind: RwLock::new(None),
            mcp_shutdown: Mutex::new(None),
            last_snapshot: RwLock::new(None),
            last_click: RwLock::new(None),
            audit_log: RwLock::new(VecDeque::with_capacity(MAX_AUDIT_ENTRIES)),
            app_handle: OnceLock::new(),
        }
    }

    pub fn set_app_handle(&self, handle: AppHandle) {
        let _ = self.app_handle.set(handle);
    }

    pub fn is_control_allowed(&self) -> bool {
        self.allow_control.load(Ordering::SeqCst)
    }

    pub fn is_emergency_stopped(&self) -> bool {
        self.emergency_stopped.load(Ordering::SeqCst)
    }

    pub fn trigger_emergency_stop(&self, source: &str) {
        self.emergency_stopped.store(true, Ordering::SeqCst);
        self.allow_control.store(false, Ordering::SeqCst);
        let entry = self.push_audit(
            "EMERGENCY",
            source.to_string(),
            "触发急停熔断，已强制切换为只读并拦截后续 AI 操控".to_string(),
            None,
            None,
            None,
            None,
            0,
            true,
            None,
        );
        self.emit_event("wxpilot://emergency", &entry);
        self.emit_state();
    }

    pub fn clear_emergency_stop(&self) {
        self.emergency_stopped.store(false, Ordering::SeqCst);
        self.emit_state();
    }

    pub fn set_allow_control(&self, allow: bool) -> Result<bool, String> {
        if allow && self.is_emergency_stopped() {
            return Err("当前处于急停熔断状态，请先解除急停再开启操控权限".to_string());
        }
        self.allow_control.store(allow, Ordering::SeqCst);
        self.emit_state();
        Ok(allow)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_audit(
        &self,
        action: &str,
        target: String,
        purpose: String,
        x: Option<i32>,
        y: Option<i32>,
        img_width: Option<u32>,
        img_height: Option<u32>,
        duration_ms: u64,
        ok: bool,
        detail: Option<String>,
    ) -> AuditEntry {
        let entry = AuditEntry {
            id: Uuid::new_v4().to_string(),
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            action: action.to_string(),
            target,
            purpose,
            x,
            y,
            img_width,
            img_height,
            duration_ms,
            ok,
            detail,
        };
        {
            let mut log = self.audit_log.write();
            log.push_front(entry.clone());
            while log.len() > MAX_AUDIT_ENTRIES {
                log.pop_back();
            }
        }
        self.emit_event("wxpilot://audit", &entry);
        entry
    }

    pub fn set_last_snapshot(&self, snap: SnapshotData) {
        self.emit_event("wxpilot://snapshot", &snap);
        *self.last_snapshot.write() = Some(snap);
        self.emit_state();
    }

    pub fn set_last_click(&self, marker: ClickMarker) {
        self.emit_event("wxpilot://click", &marker);
        *self.last_click.write() = Some(marker);
    }

    pub fn clear_audit(&self) {
        self.audit_log.write().clear();
    }

    pub fn runtime_status(&self) -> RuntimeStatus {
        let locked = *self.locked_hwnd.read();
        let (locked_window, locked_window_error) = match locked {
            Some(hwnd) => match crate::window::validate_locked_window(hwnd) {
                Ok(info) => (Some(info), None),
                Err(err) => (None, Some(err)),
            },
            None => (None, None),
        };
        let cfg = self.config.read().clone();
        let last_snapshot_at = self
            .last_snapshot
            .read()
            .as_ref()
            .map(|s| s.captured_at.clone());

        let mcp_running = self.mcp_running.load(Ordering::SeqCst);
        let (mcp_bind_host, mcp_port, mcp_auth_required) =
            if mcp_running {
                if let Some((h, p, auth)) = self.mcp_active_bind.read().clone() {
                    (h, p, auth)
                } else {
                    (
                        cfg.mcp_bind_host.clone(),
                        cfg.mcp_port,
                        !is_loopback_host(&cfg.mcp_bind_host),
                    )
                }
            } else {
                (
                    cfg.mcp_bind_host.clone(),
                    cfg.mcp_port,
                    !is_loopback_host(&cfg.mcp_bind_host),
                )
            };

        RuntimeStatus {
            locked_hwnd: locked,
            locked_window,
            locked_window_error,
            last_locked_title: self.last_locked_title.read().clone(),
            allow_control: self.is_control_allowed(),
            emergency_stopped: self.is_emergency_stopped(),
            active_hotkey: self.active_hotkey.read().clone(),
            mcp_running,
            mcp_bind_host,
            mcp_port,
            mcp_auth_required,
            last_snapshot_at,
            config: cfg,
        }
    }

    pub fn emit_state(&self) {
        let status = self.runtime_status();
        self.emit_event("wxpilot://state", &status);
    }

    pub fn emit_event<T: Serialize>(&self, name: &str, payload: &T) {
        if let Some(handle) = self.app_handle.get() {
            let _ = handle.emit(name, payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emergency_stop_disables_control_and_blocks_reenable() {
        let state = AppState::with_config(AppConfig::default());
        assert!(!state.is_control_allowed());
        assert!(!state.is_emergency_stopped());

        assert!(state.set_allow_control(true).unwrap());
        assert!(state.is_control_allowed());

        state.trigger_emergency_stop("F9");
        assert!(state.is_emergency_stopped());
        assert!(!state.is_control_allowed());
        assert!(state.set_allow_control(true).is_err());

        state.clear_emergency_stop();
        assert!(!state.is_emergency_stopped());
        assert!(state.set_allow_control(true).unwrap());
    }

    #[test]
    fn audit_ring_buffer_caps_at_500() {
        let state = AppState::with_config(AppConfig::default());
        for i in 0..520 {
            state.push_audit(
                "CLICK",
                format!("btn-{i}"),
                "test".to_string(),
                Some(10),
                Some(20),
                Some(400),
                Some(700),
                5,
                true,
                None,
            );
        }
        let log = state.audit_log.read();
        assert_eq!(log.len(), MAX_AUDIT_ENTRIES);
        assert_eq!(log.front().unwrap().target, "btn-519");
        assert_eq!(log.back().unwrap().target, "btn-20");
    }
}
