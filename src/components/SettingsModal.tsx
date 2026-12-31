import React, { useEffect, useState } from "react";
import { X } from "lucide-react";
import type { AppConfig } from "../types";

interface SettingsModalProps {
  open: boolean;
  config: AppConfig;
  mcpRunning: boolean;
  onSave: (next: AppConfig) => void;
  onClose: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  open,
  config,
  mcpRunning,
  onSave,
  onClose,
}) => {
  const [mcpPort, setMcpPort] = useState(String(config.mcp_port));
  const [relayPort, setRelayPort] = useState(String(config.relay_port));
  const [restoreCursor, setRestoreCursor] = useState(config.restore_cursor);
  const [showAllWindows, setShowAllWindows] = useState(config.show_all_windows);
  const [autoStartMcp, setAutoStartMcp] = useState(config.auto_start_mcp);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setMcpPort(String(config.mcp_port));
      setRelayPort(String(config.relay_port));
      setRestoreCursor(config.restore_cursor);
      setShowAllWindows(config.show_all_windows);
      setAutoStartMcp(config.auto_start_mcp);
      setError(null);
    }
  }, [open, config]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    if (open) window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const mp = Number(mcpPort);
    const rp = Number(relayPort);
    if (!Number.isInteger(mp) || mp < 1024 || mp > 65535) {
      setError("MCP 端口需为 1024–65535 之间的整数");
      return;
    }
    if (!Number.isInteger(rp) || rp < 1 || rp > 65535) {
      setError("Relay 体检端口需为 1–65535 之间的整数");
      return;
    }
    onSave({
      ...config,
      mcp_port: mp,
      relay_port: rp,
      restore_cursor: restoreCursor,
      show_all_windows: showAllWindows,
      auto_start_mcp: autoStartMcp,
    });
    onClose();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-[1px]"
      onMouseDown={onClose}
    >
      <div
        className="w-full max-w-md rounded-xl border border-zinc-200 bg-white p-4 shadow-2xl dark:border-zinc-700 dark:bg-zinc-900"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
            设置
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="mt-3.5 space-y-3.5 text-xs">
          <div className="grid grid-cols-2 gap-3">
            <label className="block">
              <span className="text-zinc-600 dark:text-zinc-300">MCP 监听端口</span>
              <input
                type="number"
                value={mcpPort}
                onChange={(e) => setMcpPort(e.target.value)}
                min={1024}
                max={65535}
                className="mt-1 h-8 w-full rounded-md border border-zinc-200 bg-zinc-50 px-2.5 font-mono text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-100"
              />
            </label>

            <label className="block">
              <span className="text-zinc-600 dark:text-zinc-300">Relay 体检端口</span>
              <input
                type="number"
                value={relayPort}
                onChange={(e) => setRelayPort(e.target.value)}
                min={1}
                max={65535}
                className="mt-1 h-8 w-full rounded-md border border-zinc-200 bg-zinc-50 px-2.5 font-mono text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-100"
              />
            </label>
          </div>

          {mcpRunning && Number(mcpPort) !== config.mcp_port && (
            <p className="text-[11px] text-amber-600 dark:text-amber-400">
              MCP 服务正在运行，修改端口后需重新启动 MCP 开关才会生效。
            </p>
          )}

          <label className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border border-zinc-200 p-2.5 dark:border-zinc-800">
            <div>
              <div className="font-medium text-zinc-800 dark:text-zinc-100">
                启动时自动开启 MCP（保持只读）
              </div>
              <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                默认关闭（零后台监听）；开启后每次启动自动监听 127.0.0.1 端口，仍保持只读安全状态。
              </div>
            </div>
            <input
              type="checkbox"
              checked={autoStartMcp}
              onChange={(e) => setAutoStartMcp(e.target.checked)}
              className="mt-0.5 h-4 w-4 accent-violet-600"
            />
          </label>

          <label className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border border-zinc-200 p-2.5 dark:border-zinc-800">
            <div>
              <div className="font-medium text-zinc-800 dark:text-zinc-100">
                操作后归还鼠标光标
              </div>
              <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                AI 点击或滚动完成后自动将光标还原至原位置，减少桌面干扰。
              </div>
            </div>
            <input
              type="checkbox"
              checked={restoreCursor}
              onChange={(e) => setRestoreCursor(e.target.checked)}
              className="mt-0.5 h-4 w-4 accent-violet-600"
            />
          </label>

          <label className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border border-zinc-200 p-2.5 dark:border-zinc-800">
            <div>
              <div className="font-medium text-zinc-800 dark:text-zinc-100">
                显示全部桌面窗口（兜底）
              </div>
              <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                默认仅筛选 WeChatAppEx.exe 独立小程序窗口；开启后可锁定其他桌面应用窗口。
              </div>
            </div>
            <input
              type="checkbox"
              checked={showAllWindows}
              onChange={(e) => setShowAllWindows(e.target.checked)}
              className="mt-0.5 h-4 w-4 accent-violet-600"
            />
          </label>

          {error && <div className="text-rose-600 dark:text-rose-400">{error}</div>}

          <div className="flex items-center justify-between pt-1">
            <span className="text-[11px] text-zinc-400">
              仅持久化 %APPDATA%\WxPilot\config.json
            </span>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={onClose}
                className="inline-flex h-8 items-center rounded-md border border-zinc-200 px-3 text-xs text-zinc-600 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
              >
                取消
              </button>
              <button
                type="submit"
                className="inline-flex h-8 items-center rounded-md bg-zinc-900 px-3.5 text-xs font-medium text-white hover:bg-zinc-700 dark:bg-zinc-100 dark:text-zinc-900 dark:hover:bg-zinc-200"
              >
                保存
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
};
