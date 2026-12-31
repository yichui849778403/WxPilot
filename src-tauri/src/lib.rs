pub mod capture;
pub mod config;
pub mod hotkey;
pub mod input;
pub mod mcp;
pub mod ocr;
pub mod relay_check;
pub mod state;
pub mod window;

use crate::config::{
    detect_lan_ips, generate_auth_token, parse_bind_ip, save_config, validate_auth_token, AppConfig,
};
use crate::hotkey::HotkeyGuard;
use crate::mcp::{start_mcp_server, stop_mcp_server, take_snapshot_sync};
use crate::relay_check::{check_relay_health, RelayHealthReport};
use crate::state::{AppState, AuditEntry, ClickMarker, RuntimeStatus, SnapshotData};
use crate::window::{list_windows, validate_locked_window, WindowInfo};
use std::sync::Arc;
use tauri::{Manager, State};

struct ManagedState {
    app: Arc<AppState>,
    _hotkey: HotkeyGuard,
}

#[tauri::command]
fn cmd_get_status(state: State<'_, ManagedState>) -> RuntimeStatus {
    state.app.runtime_status()
}

#[tauri::command]
fn cmd_list_windows(
    state: State<'_, ManagedState>,
    show_all: Option<bool>,
) -> Vec<WindowInfo> {
    let include_all = show_all.unwrap_or_else(|| state.app.config.read().show_all_windows);
    list_windows(include_all)
}

#[tauri::command]
fn cmd_lock_window(state: State<'_, ManagedState>, hwnd: isize) -> Result<RuntimeStatus, String> {
    let info = validate_locked_window(hwnd)?;
    *state.app.locked_hwnd.write() = Some(info.hwnd);
    *state.app.last_locked_title.write() = Some(info.title.clone());
    *state.app.last_locked_process.write() = Some(info.process_name.clone());
    *state.app.last_click.write() = None;
    state.app.emit_state();
    Ok(state.app.runtime_status())
}

/// Human-only GUI convenience action: re-discover and lock a reopened window with the same
/// title/process after the target Mini Program was closed and reopened.
/// Intentionally NOT exposed to MCP (preserves human-only target lock boundary) and keeps
/// allow_control in safe read-only mode until the user re-enables it.
#[tauri::command]
fn cmd_relock_same_window(state: State<'_, ManagedState>) -> Result<RuntimeStatus, String> {
    let include_all = state.app.config.read().show_all_windows;
    let prev_title = state.app.last_locked_title.read().clone();
    let prev_proc = state.app.last_locked_process.read().clone();

    let candidates = list_windows(include_all);
    let found = candidates
        .iter()
        .find(|w| {
            !w.minimized
                && prev_title.as_deref() == Some(w.title.as_str())
                && prev_proc
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(&w.process_name))
                    .unwrap_or(true)
        })
        .or_else(|| {
            candidates
                .iter()
                .find(|w| !w.minimized && prev_title.as_deref() == Some(w.title.as_str()))
        })
        .or_else(|| {
            if candidates.len() == 1 && !candidates[0].minimized {
                Some(&candidates[0])
            } else {
                None
            }
        })
        .cloned()
        .ok_or_else(|| {
            match prev_title {
                Some(t) => format!("未找到处于可见状态的「{t}」窗口，请确认小程序已打开且未最小化"),
                None => "未找到可重新锁定的可见小程序窗口".to_string(),
            }
        })?;

    let info = validate_locked_window(found.hwnd)?;
    *state.app.locked_hwnd.write() = Some(info.hwnd);
    *state.app.last_locked_title.write() = Some(info.title.clone());
    *state.app.last_locked_process.write() = Some(info.process_name.clone());
    *state.app.last_click.write() = None;
    state
        .app
        .allow_control
        .store(false, std::sync::atomic::Ordering::SeqCst);
    state.app.emit_state();
    Ok(state.app.runtime_status())
}

#[tauri::command]
fn cmd_unlock_window(state: State<'_, ManagedState>) -> RuntimeStatus {
    *state.app.locked_hwnd.write() = None;
    *state.app.last_snapshot.write() = None;
    *state.app.last_click.write() = None;
    state.app.allow_control.store(false, std::sync::atomic::Ordering::SeqCst);
    state.app.emit_state();
    state.app.runtime_status()
}

#[tauri::command]
fn cmd_set_allow_control(
    state: State<'_, ManagedState>,
    allow: bool,
) -> Result<RuntimeStatus, String> {
    state.app.set_allow_control(allow)?;
    Ok(state.app.runtime_status())
}

#[tauri::command]
fn cmd_trigger_emergency(state: State<'_, ManagedState>) -> RuntimeStatus {
    state.app.trigger_emergency_stop("界面急停按钮");
    state.app.runtime_status()
}

#[tauri::command]
fn cmd_clear_emergency(state: State<'_, ManagedState>) -> RuntimeStatus {
    state.app.clear_emergency_stop();
    state.app.runtime_status()
}

#[tauri::command]
async fn cmd_start_mcp(state: State<'_, ManagedState>) -> Result<RuntimeStatus, String> {
    start_mcp_server(state.app.clone()).await?;
    Ok(state.app.runtime_status())
}

#[tauri::command]
fn cmd_stop_mcp(state: State<'_, ManagedState>) -> RuntimeStatus {
    stop_mcp_server(&state.app);
    state.app.runtime_status()
}

#[tauri::command]
async fn cmd_manual_snapshot(state: State<'_, ManagedState>) -> Result<SnapshotData, String> {
    let app = state.app.clone();
    tokio::task::spawn_blocking(move || {
        let snap = take_snapshot_sync(&app, true, true)?;
        app.push_audit(
            "SNAPSHOT",
            format!(
                "{}×{} · {} 项文字",
                snap.img_width,
                snap.img_height,
                snap.ocr_items.len()
            ),
            "手动快照".to_string(),
            None,
            None,
            Some(snap.img_width),
            Some(snap.img_height),
            snap.elapsed_ms,
            true,
            snap.ocr_warning.clone(),
        );
        Ok(snap)
    })
    .await
    .map_err(|e| format!("手动快照任务异常: {e}"))?
}

#[tauri::command]
fn cmd_get_last_snapshot(state: State<'_, ManagedState>) -> Option<SnapshotData> {
    state.app.last_snapshot.read().clone()
}

#[tauri::command]
fn cmd_get_last_click(state: State<'_, ManagedState>) -> Option<ClickMarker> {
    state.app.last_click.read().clone()
}

#[tauri::command]
fn cmd_get_audit_log(state: State<'_, ManagedState>) -> Vec<AuditEntry> {
    state.app.audit_log.read().iter().cloned().collect()
}

#[tauri::command]
fn cmd_clear_audit_log(state: State<'_, ManagedState>) {
    state.app.clear_audit();
}

#[tauri::command]
async fn cmd_check_relay(state: State<'_, ManagedState>) -> Result<RelayHealthReport, String> {
    let port = state.app.config.read().relay_port;
    tokio::task::spawn_blocking(move || check_relay_health(port))
        .await
        .map_err(|e| format!("Relay 体检任务异常: {e}"))
}

#[tauri::command]
fn cmd_get_lan_ips() -> Vec<String> {
    detect_lan_ips()
}

#[tauri::command]
fn cmd_generate_token() -> String {
    generate_auth_token()
}

#[tauri::command]
fn cmd_update_config(
    state: State<'_, ManagedState>,
    mut new_config: AppConfig,
) -> Result<RuntimeStatus, String> {
    let bind_ip = parse_bind_ip(&new_config.mcp_bind_host)?;
    new_config.mcp_bind_host = bind_ip.to_string();
    new_config.mcp_auth_token = new_config.mcp_auth_token.trim().to_string();

    if new_config.mcp_port < 1024 {
        return Err("MCP 端口建议设置在 1024–65535 之间".to_string());
    }
    if new_config.relay_port == 0 {
        return Err("Relay 端口不能为 0".to_string());
    }
    if !bind_ip.is_loopback() {
        if new_config.mcp_auth_token.is_empty() {
            new_config.mcp_auth_token = generate_auth_token();
        } else {
            validate_auth_token(&new_config.mcp_auth_token)?;
        }
    } else if !new_config.mcp_auth_token.is_empty() {
        validate_auth_token(&new_config.mcp_auth_token)?;
    }

    save_config(&new_config)?;
    *state.app.config.write() = new_config;
    state.app.emit_state();
    Ok(state.app.runtime_status())
}

pub fn run() {
    let app_state = Arc::new(AppState::new());
    let hotkey = HotkeyGuard::start(app_state.clone());

    let managed = ManagedState {
        app: app_state.clone(),
        _hotkey: hotkey,
    };

    tauri::Builder::default()
        .manage(managed)
        .setup(move |app| {
            let handle = app.handle().clone();
            let state = app.state::<ManagedState>();
            state.app.set_app_handle(handle);
            if state.app.config.read().auto_start_mcp {
                let app_for_mcp = state.app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = start_mcp_server(app_for_mcp).await;
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                let state = window.state::<ManagedState>();
                stop_mcp_server(&state.app);
            }
        })
        .invoke_handler(tauri::generate_handler![
            cmd_get_status,
            cmd_list_windows,
            cmd_lock_window,
            cmd_relock_same_window,
            cmd_unlock_window,
            cmd_set_allow_control,
            cmd_trigger_emergency,
            cmd_clear_emergency,
            cmd_start_mcp,
            cmd_stop_mcp,
            cmd_manual_snapshot,
            cmd_get_last_snapshot,
            cmd_get_last_click,
            cmd_get_audit_log,
            cmd_clear_audit_log,
            cmd_check_relay,
            cmd_get_lan_ips,
            cmd_generate_token,
            cmd_update_config,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WxPilot");
}
