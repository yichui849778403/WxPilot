import React, { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { OctagonAlert } from "lucide-react";
import { api } from "./api";
import type {
  AppConfig,
  AuditEntry,
  ClickMarker,
  RelayHealthReport,
  RuntimeStatus,
  SnapshotData,
  WindowInfo,
} from "./types";
import { TopBar } from "./components/TopBar";
import { SnapshotCanvas } from "./components/SnapshotCanvas";
import { AuditTimeline } from "./components/AuditTimeline";
import { McpConfigModal } from "./components/McpConfigModal";
import { SettingsModal } from "./components/SettingsModal";

const DEFAULT_STATUS: RuntimeStatus = {
  locked_hwnd: null,
  locked_window: null,
  locked_window_error: null,
  last_locked_title: null,
  allow_control: false,
  emergency_stopped: false,
  active_hotkey: "F9",
  mcp_running: false,
  mcp_bind_host: "127.0.0.1",
  mcp_port: 18084,
  mcp_auth_required: false,
  last_snapshot_at: null,
  config: {
    mcp_bind_host: "127.0.0.1",
    mcp_port: 18084,
    mcp_auth_token: "",
    relay_port: 8083,
    restore_cursor: true,
    show_all_windows: false,
    auto_start_mcp: false,
    theme: "system",
  },
};

export const App: React.FC = () => {
  const [status, setStatus] = useState<RuntimeStatus>(DEFAULT_STATUS);
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [selectedHwnd, setSelectedHwnd] = useState<number | null>(null);
  const [loadingWindows, setLoadingWindows] = useState(false);

  const [snapshot, setSnapshot] = useState<SnapshotData | null>(null);
  const [lastClick, setLastClick] = useState<ClickMarker | null>(null);
  const [auditEntries, setAuditEntries] = useState<AuditEntry[]>([]);
  const [selectedAudit, setSelectedAudit] = useState<AuditEntry | null>(null);
  const [capturing, setCapturing] = useState(false);

  const [relayHealth, setRelayHealth] = useState<RelayHealthReport | null>(null);
  const [checkingRelay, setCheckingRelay] = useState(false);

  const [mcpModalOpen, setMcpModalOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [lanIps, setLanIps] = useState<string[]>([]);
  const [toast, setToast] = useState<{ text: string; kind: "info" | "error" } | null>(null);

  // Resizable split pane (left percentage, default 52%)
  const [leftPct, setLeftPct] = useState(52);
  const splitContainerRef = useRef<HTMLDivElement>(null);
  const draggingRef = useRef(false);

  const showToast = useCallback((text: string, kind: "info" | "error" = "info") => {
    setToast({ text, kind });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 3200);
    return () => clearTimeout(t);
  }, [toast]);

  // Apply light/dark/system theme class on <html>
  useEffect(() => {
    const theme = status.config.theme;
    const root = document.documentElement;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");

    const apply = () => {
      const dark = theme === "dark" || (theme === "system" && mq.matches);
      root.classList.toggle("dark", dark);
    };
    apply();
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [status.config.theme]);

  const refreshWindows = useCallback(async (showAllOverride?: boolean) => {
    setLoadingWindows(true);
    try {
      const list = await api.listWindows(showAllOverride);
      setWindows(list);
      setSelectedHwnd((prev) => {
        if (prev && list.some((w) => w.hwnd === prev)) return prev;
        return list.length > 0 ? list[0].hwnd : null;
      });
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      setLoadingWindows(false);
    }
  }, [showToast]);

  const refreshRelay = useCallback(async () => {
    setCheckingRelay(true);
    try {
      const report = await api.checkRelay();
      setRelayHealth(report);
    } catch {
      // Ignore transient diagnostic errors
    } finally {
      setCheckingRelay(false);
    }
  }, []);

  const refreshLanIps = useCallback(async () => {
    try {
      const ips = await api.getLanIps();
      setLanIps(ips);
    } catch {
      // Non-fatal
    }
  }, []);

  // Initial load + Tauri realtime event subscriptions
  useEffect(() => {
    let mounted = true;
    (async () => {
      try {
        const [st, snap, click, log] = await Promise.all([
          api.getStatus(),
          api.getLastSnapshot(),
          api.getLastClick(),
          api.getAuditLog(),
        ]);
        if (!mounted) return;
        setStatus(st);
        if (st.locked_hwnd !== null) setSelectedHwnd(st.locked_hwnd);
        if (snap) setSnapshot(snap);
        if (click) setLastClick(click);
        setAuditEntries(log);
        await refreshWindows(st.config.show_all_windows);
        refreshRelay();
        refreshLanIps();
      } catch (err) {
        if (mounted) showToast(`初始化失败: ${String(err)}`, "error");
      }
    })();

    const unsubs: Array<Promise<() => void>> = [
      listen<RuntimeStatus>("wxpilot://state", (e) => {
        setStatus(e.payload);
        if (e.payload.locked_hwnd !== null) {
          setSelectedHwnd(e.payload.locked_hwnd);
        }
      }),
      listen<SnapshotData>("wxpilot://snapshot", (e) => {
        setSnapshot(e.payload);
      }),
      listen<ClickMarker>("wxpilot://click", (e) => {
        setLastClick(e.payload);
        setSelectedAudit(null);
      }),
      listen<AuditEntry>("wxpilot://audit", (e) => {
        setAuditEntries((prev) => [e.payload, ...prev].slice(0, 500));
      }),
      listen<AuditEntry>("wxpilot://emergency", (e) => {
        showToast(`已触发急停熔断（${e.payload.target}）`, "error");
      }),
    ];

    return () => {
      mounted = false;
      unsubs.forEach((p) => p.then((fn) => fn()));
    };
  }, [refreshLanIps, refreshRelay, refreshWindows, showToast]);

  // Split-pane drag listeners
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      if (!draggingRef.current || !splitContainerRef.current) return;
      const rect = splitContainerRef.current.getBoundingClientRect();
      if (rect.width <= 0) return;
      const pct = ((e.clientX - rect.left) / rect.width) * 100;
      setLeftPct(Math.max(30, Math.min(70, pct)));
    };
    const onUp = () => {
      draggingRef.current = false;
      document.body.style.cursor = "";
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, []);

  const handleToggleLock = async () => {
    try {
      if (status.locked_hwnd !== null) {
        const st = await api.unlockWindow();
        setStatus(st);
        setSnapshot(null);
        setLastClick(null);
        setSelectedAudit(null);
        showToast("已解锁目标窗口");
      } else if (selectedHwnd !== null) {
        const st = await api.lockWindow(selectedHwnd);
        setStatus(st);
        showToast(`已锁定：${st.locked_window?.title ?? "目标窗口"}`);
        // Auto-take initial snapshot for instant visual feedback
        setCapturing(true);
        try {
          const snap = await api.manualSnapshot();
          setSnapshot(snap);
        } catch {
          // Non-fatal if first snapshot fails
        } finally {
          setCapturing(false);
        }
      }
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const handleToggleMcp = async () => {
    try {
      if (status.mcp_running) {
        const st = await api.stopMcp();
        setStatus(st);
        showToast("MCP 服务已停止");
      } else {
        const st = await api.startMcp();
        setStatus(st);
        showToast(
          st.mcp_auth_required
            ? `MCP 已监听 ${st.mcp_bind_host}:${st.mcp_port}（局域网 Token 鉴权已启用）`
            : `MCP 服务已监听 ${st.mcp_bind_host}:${st.mcp_port}`
        );
      }
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const handleToggleControl = async () => {
    try {
      const next = !status.allow_control;
      const st = await api.setAllowControl(next);
      setStatus(st);
      showToast(next ? "已开启 AI 操控权限（可按急停随时熔断）" : "已切回只读模式");
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const handleTriggerEmergency = async () => {
    const st = await api.triggerEmergency();
    setStatus(st);
  };

  const handleClearEmergency = async () => {
    const st = await api.clearEmergency();
    setStatus(st);
    showToast("已解除急停状态（当前仍保持只读，需手动重新开启操控）");
  };

  const handleManualSnapshot = async () => {
    setCapturing(true);
    try {
      const snap = await api.manualSnapshot();
      setSnapshot(snap);
    } catch (err) {
      showToast(String(err), "error");
    } finally {
      setCapturing(false);
    }
  };

  const handleRelockSameWindow = async () => {
    try {
      const st = await api.relockSameWindow();
      setStatus(st);
      await refreshWindows(st.config.show_all_windows);
      showToast(`已重新锁定：${st.locked_window?.title ?? "目标窗口"}（当前只读）`);
      setCapturing(true);
      try {
        const snap = await api.manualSnapshot();
        setSnapshot(snap);
      } catch {
        // Non-fatal
      } finally {
        setCapturing(false);
      }
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const handleCycleTheme = async () => {
    const order = ["system", "light", "dark"] as const;
    const idx = order.indexOf(status.config.theme as (typeof order)[number]);
    const nextTheme = order[(idx + 1) % order.length];
    try {
      const st = await api.updateConfig({ ...status.config, theme: nextTheme });
      setStatus(st);
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const handleSaveConfig = async (next: AppConfig) => {
    try {
      const showAllChanged = next.show_all_windows !== status.config.show_all_windows;
      const relayPortChanged = next.relay_port !== status.config.relay_port;
      const listenChanged =
        next.mcp_bind_host !== status.config.mcp_bind_host ||
        next.mcp_port !== status.config.mcp_port;
      const st = await api.updateConfig(next);
      setStatus(st);
      if (st.mcp_running && listenChanged) {
        showToast("配置已保存，请重新开关顶部 MCP 使新监听地址/端口生效");
      } else {
        showToast("配置已保存");
      }
      if (showAllChanged) {
        refreshWindows(next.show_all_windows);
      }
      if (relayPortChanged) {
        refreshRelay();
      }
    } catch (err) {
      showToast(String(err), "error");
    }
  };

  const handleClearAudit = async () => {
    await api.clearAuditLog();
    setAuditEntries([]);
    setSelectedAudit(null);
  };

  // Highlight selected audit entry's click coordinate, or fall back to latest AI click
  const activeMarker: ClickMarker | null =
    selectedAudit && selectedAudit.x !== null && selectedAudit.y !== null
      ? {
          x: selectedAudit.x,
          y: selectedAudit.y,
          img_width: selectedAudit.img_width ?? snapshot?.img_width ?? 0,
          img_height: selectedAudit.img_height ?? snapshot?.img_height ?? 0,
          purpose: selectedAudit.purpose || selectedAudit.target,
          label: selectedAudit.target,
          timestamp: selectedAudit.timestamp,
        }
      : lastClick;

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
      <TopBar
        status={status}
        windows={windows}
        selectedHwnd={selectedHwnd}
        loadingWindows={loadingWindows}
        relayHealth={relayHealth}
        checkingRelay={checkingRelay}
        onSelectHwnd={setSelectedHwnd}
        onRefreshWindows={() => refreshWindows(status.config.show_all_windows)}
        onToggleLock={handleToggleLock}
        onToggleMcp={handleToggleMcp}
        onOpenMcpConfig={() => {
          void refreshLanIps();
          setMcpModalOpen(true);
        }}
        onToggleControl={handleToggleControl}
        onTriggerEmergency={handleTriggerEmergency}
        onClearEmergency={handleClearEmergency}
        onCheckRelay={refreshRelay}
        onCycleTheme={handleCycleTheme}
        onOpenSettings={() => {
          void refreshLanIps();
          setSettingsOpen(true);
        }}
      />

      {/* Prominent emergency strip when tripped */}
      {status.emergency_stopped && (
        <div className="flex shrink-0 items-center justify-between bg-rose-600 px-3 py-1.5 text-xs font-medium text-white">
          <div className="flex items-center gap-2">
            <OctagonAlert className="h-4 w-4 shrink-0" />
            <span>
              急停熔断已激活 — AI 操控已强制关闭，所有点击 / 输入 / 滚动 / 按键调用均会被拦截
            </span>
          </div>
          <button
            type="button"
            onClick={handleClearEmergency}
            className="inline-flex h-6 items-center rounded bg-white px-2.5 text-[11px] font-semibold text-rose-700 hover:bg-rose-50"
          >
            解除急停
          </button>
        </div>
      )}

      {/* Main split workspace */}
      <main
        ref={splitContainerRef}
        className="flex min-h-0 flex-1 overflow-hidden"
      >
        <div style={{ width: `${leftPct}%` }} className="h-full min-w-0">
          <SnapshotCanvas
            status={status}
            snapshot={snapshot}
            activeMarker={activeMarker}
            capturing={capturing}
            onManualSnapshot={handleManualSnapshot}
            onRelockSameWindow={handleRelockSameWindow}
          />
        </div>

        {/* Draggable splitter */}
        <div
          onPointerDown={() => {
            draggingRef.current = true;
            document.body.style.cursor = "col-resize";
          }}
          title="拖拽调整左右分栏比例"
          className="group relative w-1 shrink-0 cursor-col-resize bg-zinc-200 transition-colors hover:bg-violet-500/70 dark:bg-zinc-800 dark:hover:bg-violet-500/70"
        >
          <div className="absolute inset-y-0 -left-1 -right-1" />
        </div>

        <div style={{ width: `${100 - leftPct}%` }} className="h-full min-w-0">
          <AuditTimeline
            entries={auditEntries}
            selectedEntryId={selectedAudit?.id ?? null}
            onSelectEntry={setSelectedAudit}
            onClear={handleClearAudit}
          />
        </div>
      </main>

      {/* Modals */}
      <McpConfigModal
        open={mcpModalOpen}
        bindHost={status.mcp_bind_host}
        port={status.mcp_port}
        running={status.mcp_running}
        authRequired={status.mcp_auth_required}
        authToken={status.config.mcp_auth_token}
        lanIps={lanIps}
        configPendingRestart={
          status.mcp_running &&
          (status.mcp_bind_host !== status.config.mcp_bind_host ||
            status.mcp_port !== status.config.mcp_port)
        }
        onOpenSettings={() => {
          void refreshLanIps();
          setSettingsOpen(true);
        }}
        onClose={() => setMcpModalOpen(false)}
      />

      <SettingsModal
        open={settingsOpen}
        config={status.config}
        mcpRunning={status.mcp_running}
        lanIps={lanIps}
        onGenerateToken={() => api.generateToken()}
        onSave={handleSaveConfig}
        onClose={() => setSettingsOpen(false)}
      />

      {/* Lightweight toast */}
      {toast && (
        <div className="pointer-events-none fixed bottom-4 right-4 z-50">
          <div
            className={`rounded-lg border px-3 py-2 text-xs font-medium shadow-lg ${
              toast.kind === "error"
                ? "border-rose-500/40 bg-rose-600 text-white"
                : "border-zinc-200 bg-zinc-900 text-white dark:border-zinc-700 dark:bg-zinc-100 dark:text-zinc-900"
            }`}
          >
            {toast.text}
          </div>
        </div>
      )}
    </div>
  );
};

export default App;
