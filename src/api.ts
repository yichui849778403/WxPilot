import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  AuditEntry,
  ClickMarker,
  RelayHealthReport,
  RuntimeStatus,
  SnapshotData,
  WindowInfo,
} from "./types";

export const api = {
  getStatus: () => invoke<RuntimeStatus>("cmd_get_status"),
  listWindows: (showAll?: boolean) =>
    invoke<WindowInfo[]>("cmd_list_windows", { showAll }),
  lockWindow: (hwnd: number) =>
    invoke<RuntimeStatus>("cmd_lock_window", { hwnd }),
  relockSameWindow: () => invoke<RuntimeStatus>("cmd_relock_same_window"),
  unlockWindow: () => invoke<RuntimeStatus>("cmd_unlock_window"),
  setAllowControl: (allow: boolean) =>
    invoke<RuntimeStatus>("cmd_set_allow_control", { allow }),
  triggerEmergency: () => invoke<RuntimeStatus>("cmd_trigger_emergency"),
  clearEmergency: () => invoke<RuntimeStatus>("cmd_clear_emergency"),
  startMcp: () => invoke<RuntimeStatus>("cmd_start_mcp"),
  stopMcp: () => invoke<RuntimeStatus>("cmd_stop_mcp"),
  manualSnapshot: () => invoke<SnapshotData>("cmd_manual_snapshot"),
  getLastSnapshot: () => invoke<SnapshotData | null>("cmd_get_last_snapshot"),
  getLastClick: () => invoke<ClickMarker | null>("cmd_get_last_click"),
  getAuditLog: () => invoke<AuditEntry[]>("cmd_get_audit_log"),
  clearAuditLog: () => invoke<void>("cmd_clear_audit_log"),
  checkRelay: () => invoke<RelayHealthReport>("cmd_check_relay"),
  getLanIps: () => invoke<string[]>("cmd_get_lan_ips"),
  generateToken: () => invoke<string>("cmd_generate_token"),
  updateConfig: (newConfig: AppConfig) =>
    invoke<RuntimeStatus>("cmd_update_config", { newConfig }),
};
