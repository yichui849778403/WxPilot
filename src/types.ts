export interface AppConfig {
  mcp_bind_host: string;
  mcp_port: number;
  mcp_auth_token: string;
  relay_port: number;
  restore_cursor: boolean;
  show_all_windows: boolean;
  auto_start_mcp: boolean;
  theme: "system" | "light" | "dark" | string;
}

export interface WindowInfo {
  hwnd: number;
  pid: number;
  process_name: string;
  title: string;
  class_name: string;
  client_width: number;
  client_height: number;
  window_width: number;
  window_height: number;
  dpi: number;
  minimized: boolean;
}

export interface OcrItem {
  id: number;
  text: string;
  x: number;
  y: number;
  bbox: [number, number, number, number];
  norm: [number, number];
}

export interface SnapshotData {
  id: string;
  captured_at: string;
  window_hwnd: number;
  window_title: string;
  phys_width: number;
  phys_height: number;
  img_width: number;
  img_height: number;
  scale: number;
  dpi: number;
  capture_method: string;
  mime_type: string;
  image_base64: string;
  ocr_language: string | null;
  ocr_warning: string | null;
  ocr_items: OcrItem[];
  elapsed_ms: number;
}

export interface ClickMarker {
  x: number;
  y: number;
  img_width: number;
  img_height: number;
  purpose: string;
  label: string;
  timestamp: string;
}

export interface AuditEntry {
  id: string;
  timestamp: string;
  action: "SNAPSHOT" | "CLICK" | "INPUT" | "SCROLL" | "KEY" | "BLOCKED" | "EMERGENCY" | string;
  target: string;
  purpose: string;
  x: number | null;
  y: number | null;
  img_width: number | null;
  img_height: number | null;
  duration_ms: number;
  ok: boolean;
  detail: string | null;
}

export interface RuntimeStatus {
  locked_hwnd: number | null;
  locked_window: WindowInfo | null;
  locked_window_error: string | null;
  last_locked_title: string | null;
  allow_control: boolean;
  emergency_stopped: boolean;
  active_hotkey: string;
  mcp_running: boolean;
  mcp_bind_host: string;
  mcp_port: number;
  mcp_auth_required: boolean;
  last_snapshot_at: string | null;
  config: AppConfig;
}

export interface RelayHealthReport {
  relay_port: number;
  proxy_reachable: boolean;
  proxy_latency_ms: number | null;
  system_proxy_enabled: boolean;
  system_proxy_server: string;
  system_proxy_points_to_relay: boolean;
  relay_ca_installed: boolean;
  matched_ca_names: string[];
  overall_ready: boolean;
}
