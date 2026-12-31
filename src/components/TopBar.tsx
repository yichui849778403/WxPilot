import React, { useState, useRef, useEffect } from "react";
import {
  RefreshCw,
  Lock,
  Unlock,
  Copy,
  Shield,
  MousePointerClick,
  OctagonAlert,
  Sun,
  Moon,
  Monitor,
  Settings,
  CheckCircle2,
  XCircle,
  AlertTriangle,
  Radio,
} from "lucide-react";
import type { RelayHealthReport, RuntimeStatus, WindowInfo } from "../types";

interface TopBarProps {
  status: RuntimeStatus;
  windows: WindowInfo[];
  selectedHwnd: number | null;
  loadingWindows: boolean;
  relayHealth: RelayHealthReport | null;
  checkingRelay: boolean;
  onSelectHwnd: (hwnd: number | null) => void;
  onRefreshWindows: () => void;
  onToggleLock: () => void;
  onToggleMcp: () => void;
  onOpenMcpConfig: () => void;
  onToggleControl: () => void;
  onTriggerEmergency: () => void;
  onClearEmergency: () => void;
  onCheckRelay: () => void;
  onCycleTheme: () => void;
  onOpenSettings: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  status,
  windows,
  selectedHwnd,
  loadingWindows,
  relayHealth,
  checkingRelay,
  onSelectHwnd,
  onRefreshWindows,
  onToggleLock,
  onToggleMcp,
  onOpenMcpConfig,
  onToggleControl,
  onTriggerEmergency,
  onClearEmergency,
  onCheckRelay,
  onCycleTheme,
  onOpenSettings,
}) => {
  const [relayOpen, setRelayOpen] = useState(false);
  const relayRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (relayRef.current && !relayRef.current.contains(e.target as Node)) {
        setRelayOpen(false);
      }
    };
    if (relayOpen) {
      document.addEventListener("mousedown", onDocClick);
    }
    return () => document.removeEventListener("mousedown", onDocClick);
  }, [relayOpen]);

  const isLocked = status.locked_hwnd !== null;
  const theme = status.config.theme;

  const relayDotClass = !relayHealth
    ? "bg-zinc-400"
    : relayHealth.overall_ready
      ? "bg-emerald-500 shadow-[0_0_6px_rgba(16,185,129,0.75)]"
      : relayHealth.proxy_reachable || relayHealth.relay_ca_installed
        ? "bg-amber-500 shadow-[0_0_6px_rgba(245,158,11,0.7)]"
        : "bg-zinc-400 dark:bg-zinc-500";

  return (
    <header className="relative z-30 flex h-12 shrink-0 items-center justify-between gap-2 border-b border-zinc-200 bg-white px-3 dark:border-zinc-800 dark:bg-zinc-900">
      {/* Left: Window selector & Lock */}
      <div className="flex min-w-0 items-center gap-1.5">
        <div
          className="mr-1 flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-gradient-to-br from-emerald-500 to-violet-600 text-white shadow-xs"
          title="WxPilot — 微信小程序 MCP 操控台"
        >
          <svg
            viewBox="0 0 24 24"
            className="h-4 w-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <circle cx="12" cy="12" r="6" />
            <line x1="12" y1="2.5" x2="12" y2="6.2" />
            <line x1="12" y1="17.8" x2="12" y2="21.5" />
            <line x1="2.5" y1="12" x2="6.2" y2="12" />
            <line x1="17.8" y1="12" x2="21.5" y2="12" />
            <circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none" />
          </svg>
        </div>

        <select
          value={selectedHwnd ?? ""}
          disabled={isLocked}
          onChange={(e) => {
            const val = e.target.value;
            onSelectHwnd(val ? Number(val) : null);
          }}
          title={
            isLocked
              ? "已锁定目标窗口，解锁后可切换"
              : "选择目标小程序窗口（可在设置中切换显示全部窗口）"
          }
          className="h-8 max-w-[230px] min-w-[155px] truncate rounded-md border border-zinc-200 bg-zinc-50 px-2 text-xs text-zinc-800 outline-none transition focus:border-violet-500 disabled:cursor-not-allowed disabled:opacity-70 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-100"
        >
          {windows.length === 0 ? (
            <option value="">
              {status.config.show_all_windows
                ? "未发现可用窗口"
                : "未检测到小程序窗口"}
            </option>
          ) : (
            windows.map((w) => (
              <option key={w.hwnd} value={w.hwnd}>
                {w.title} ({w.client_width}×{w.client_height})
                {w.minimized ? " [最小化]" : ""}
                {status.config.show_all_windows ? ` · ${w.process_name}` : ""}
              </option>
            ))
          )}
        </select>

        <button
          type="button"
          onClick={onRefreshWindows}
          disabled={loadingWindows}
          title="刷新窗口列表"
          className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-zinc-200 bg-white text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900 disabled:opacity-50 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${loadingWindows ? "animate-spin" : ""}`} />
        </button>

        <button
          type="button"
          onClick={onToggleLock}
          disabled={!isLocked && selectedHwnd === null}
          className={`inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-45 ${
            isLocked
              ? "border border-emerald-500/40 bg-emerald-500/10 text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300"
              : "bg-zinc-900 text-white hover:bg-zinc-700 dark:bg-zinc-100 dark:text-zinc-900 dark:hover:bg-zinc-200"
          }`}
        >
          {isLocked ? (
            <>
              <Unlock className="h-3.5 w-3.5" />
              <span>解锁</span>
            </>
          ) : (
            <>
              <Lock className="h-3.5 w-3.5" />
              <span>锁定</span>
            </>
          )}
        </button>
      </div>

      {/* Center: MCP Capsule + Control Mode */}
      <div className="flex shrink-0 items-center gap-2">
        <div className="flex items-center overflow-hidden rounded-full border border-zinc-200 bg-zinc-50 dark:border-zinc-700 dark:bg-zinc-800/80">
          <button
            type="button"
            onClick={onToggleMcp}
            className={`inline-flex h-7 items-center gap-1.5 whitespace-nowrap px-3 text-xs font-medium transition ${
              status.mcp_running
                ? "bg-gradient-to-r from-emerald-500/15 to-violet-500/15 text-emerald-700 hover:from-emerald-500/25 hover:to-violet-500/25 dark:text-emerald-300"
                : "text-zinc-700 hover:bg-zinc-200/70 dark:text-zinc-200 dark:hover:bg-zinc-700"
            }`}
            title={
              status.mcp_running
                ? status.mcp_auth_required
                  ? `MCP 局域网监听中 (${status.mcp_bind_host}:${status.mcp_port}，已启用 Token 鉴权)，点击停止`
                  : `MCP 本地运行中 (${status.mcp_bind_host}:${status.mcp_port})，点击停止`
                : status.mcp_auth_required
                  ? `点击启动 MCP 服务（局域网监听 ${status.mcp_bind_host}:${status.mcp_port}，已启用 Token 鉴权）`
                  : `点击启动本地 MCP 服务（${status.mcp_bind_host}:${status.mcp_port}）`
            }
          >
            <span
              className={`h-2 w-2 rounded-full ${
                status.mcp_running
                  ? "bg-emerald-500 shadow-[0_0_6px_rgba(16,185,129,0.8)]"
                  : "bg-zinc-400"
              }`}
            />
            <span>{status.mcp_running ? "MCP 运行中" : "启动 MCP"}</span>
            <span className="font-mono text-[11px] opacity-75">
              {status.mcp_bind_host}:{status.mcp_port}
            </span>
            {status.mcp_auth_required && (
              <span className="rounded bg-amber-500/20 px-1 py-0.5 text-[10px] font-semibold leading-none text-amber-700 dark:text-amber-300">
                LAN
              </span>
            )}
          </button>

          <button
            type="button"
            onClick={onOpenMcpConfig}
            title="查看并一键复制 MCP 客户端配置（HTTP / SSE）"
            className="inline-flex h-7 items-center border-l border-zinc-200 px-2 text-zinc-500 transition hover:bg-zinc-200/70 hover:text-zinc-900 dark:border-zinc-700 dark:text-zinc-400 dark:hover:bg-zinc-700 dark:hover:text-zinc-100"
          >
            <Copy className="h-3.5 w-3.5" />
          </button>
        </div>

        <button
          type="button"
          onClick={onToggleControl}
          disabled={status.emergency_stopped}
          title={
            status.emergency_stopped
              ? "当前处于急停状态，请先解除急停"
              : status.allow_control
                ? "当前允许 AI 执行点击/输入/滚动/按键，点击切回只读"
                : "当前为只读模式（仅允许截图和 OCR），点击允许 AI 操控"
          }
          className={`inline-flex h-7 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-45 ${
            status.allow_control
              ? "border-violet-500/40 bg-violet-500/15 text-violet-700 hover:bg-violet-500/25 dark:text-violet-300"
              : "border-zinc-200 bg-zinc-50 text-zinc-600 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
          }`}
        >
          {status.allow_control ? (
            <>
              <MousePointerClick className="h-3.5 w-3.5" />
              <span>允许 AI 操控</span>
            </>
          ) : (
            <>
              <Shield className="h-3.5 w-3.5" />
              <span>只读模式</span>
            </>
          )}
        </button>
      </div>

      {/* Right: Emergency Stop, Relay Health, Theme, Settings */}
      <div className="flex shrink-0 items-center gap-1.5">
        {status.emergency_stopped ? (
          <button
            type="button"
            onClick={onClearEmergency}
            className="inline-flex h-8 items-center gap-1.5 rounded-md bg-rose-600 px-2.5 text-xs font-semibold text-white shadow-xs transition hover:bg-rose-700"
            title="当前已触发急停熔断，点击解除急停"
          >
            <OctagonAlert className="h-3.5 w-3.5" />
            <span>解除急停</span>
          </button>
        ) : (
          <button
            type="button"
            onClick={onTriggerEmergency}
            className="inline-flex h-8 items-center gap-1.5 rounded-md border border-rose-500/40 bg-rose-500/10 px-2.5 text-xs font-semibold text-rose-600 transition hover:bg-rose-600 hover:text-white dark:text-rose-400 dark:hover:bg-rose-600 dark:hover:text-white"
            title={`点击或按全局热键 ${status.active_hotkey} 立即熔断 AI 操控`}
          >
            <OctagonAlert className="h-3.5 w-3.5" />
            <span>急停 ({status.active_hotkey})</span>
          </button>
        )}

        {/* Relay Health Lamp + Popover */}
        <div className="relative" ref={relayRef}>
          <button
            type="button"
            onClick={() => {
              const next = !relayOpen;
              setRelayOpen(next);
              if (next) onCheckRelay();
            }}
            title="Relay 抓包联动体检（只读检测）"
            className="inline-flex h-8 items-center gap-1.5 rounded-md border border-zinc-200 bg-white px-2 text-xs text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200 dark:hover:bg-zinc-700"
          >
            <span className={`h-2 w-2 rounded-full ${relayDotClass}`} />
            <Radio className="h-3.5 w-3.5 opacity-70" />
          </button>

          {relayOpen && (
            <div className="absolute right-0 top-10 z-50 w-80 rounded-lg border border-zinc-200 bg-white p-3.5 shadow-xl dark:border-zinc-700 dark:bg-zinc-900">
              <div className="mb-2.5 flex items-center justify-between">
                <span className="text-xs font-semibold text-zinc-900 dark:text-zinc-100">
                  Relay 联动体检
                </span>
                <button
                  type="button"
                  onClick={onCheckRelay}
                  disabled={checkingRelay}
                  className="inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] text-zinc-600 hover:bg-zinc-100 dark:text-zinc-300 dark:hover:bg-zinc-800"
                >
                  <RefreshCw className={`h-3 w-3 ${checkingRelay ? "animate-spin" : ""}`} />
                  <span>刷新</span>
                </button>
              </div>

              {!relayHealth ? (
                <div className="py-4 text-center text-xs text-zinc-400">检测中…</div>
              ) : (
                <div className="space-y-2.5 text-xs">
                  <div className="flex items-start gap-2 rounded-md bg-zinc-50 p-2 dark:bg-zinc-800/70">
                    {relayHealth.proxy_reachable ? (
                      <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-500" />
                    ) : (
                      <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-zinc-400" />
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="font-medium text-zinc-800 dark:text-zinc-100">
                        代理端口 127.0.0.1:{relayHealth.relay_port}
                      </div>
                      <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                        {relayHealth.proxy_reachable
                          ? `在线可达 (${relayHealth.proxy_latency_ms ?? 0} ms)`
                          : "未检测到监听（如需联调抓包，请先启动 Relay）"}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-start gap-2 rounded-md bg-zinc-50 p-2 dark:bg-zinc-800/70">
                    {relayHealth.system_proxy_points_to_relay ? (
                      <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-500" />
                    ) : relayHealth.system_proxy_enabled ? (
                      <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-500" />
                    ) : (
                      <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-zinc-400" />
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="font-medium text-zinc-800 dark:text-zinc-100">
                        Windows 系统代理
                      </div>
                      <div className="mt-0.5 break-all font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                        {relayHealth.system_proxy_enabled
                          ? relayHealth.system_proxy_server || "(已开启，未填地址)"
                          : "未开启（若使用 Proxifier 仅代理 WeChatAppEx.exe 可忽略）"}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-start gap-2 rounded-md bg-zinc-50 p-2 dark:bg-zinc-800/70">
                    {relayHealth.relay_ca_installed ? (
                      <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-500" />
                    ) : (
                      <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-500" />
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="font-medium text-zinc-800 dark:text-zinc-100">
                        用户根证书库 (CurrentUser\Root)
                      </div>
                      <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                        {relayHealth.relay_ca_installed
                          ? `已信任：${relayHealth.matched_ca_names.join(", ")}`
                          : "未检测到含 Relay 字样的根证书"}
                      </div>
                    </div>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>

        <button
          type="button"
          onClick={onCycleTheme}
          title={
            theme === "light"
              ? "主题：浅色（点击切换深色）"
              : theme === "dark"
                ? "主题：深色（点击切换跟随系统）"
                : "主题：跟随系统（点击切换浅色）"
          }
          className="inline-flex h-8 w-8 items-center justify-center rounded-md border border-zinc-200 bg-white text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
        >
          {theme === "light" ? (
            <Sun className="h-3.5 w-3.5" />
          ) : theme === "dark" ? (
            <Moon className="h-3.5 w-3.5" />
          ) : (
            <Monitor className="h-3.5 w-3.5" />
          )}
        </button>

        <button
          type="button"
          onClick={onOpenSettings}
          title="设置"
          className="inline-flex h-8 w-8 items-center justify-center rounded-md border border-zinc-200 bg-white text-zinc-600 transition hover:bg-zinc-100 hover:text-zinc-900 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
        >
          <Settings className="h-3.5 w-3.5" />
        </button>
      </div>
    </header>
  );
};
