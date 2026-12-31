import React, { useEffect, useState } from "react";
import { X, RefreshCw, Copy, Check, ShieldAlert } from "lucide-react";
import type { AppConfig } from "../types";

interface SettingsModalProps {
  open: boolean;
  config: AppConfig;
  mcpRunning: boolean;
  lanIps: string[];
  onGenerateToken: () => Promise<string>;
  onSave: (next: AppConfig) => void;
  onClose: () => void;
}

type BindMode = "local" | "lan" | "custom";

function detectMode(host: string): BindMode {
  const h = host.trim();
  if (h === "127.0.0.1" || h === "::1") return "local";
  if (h === "0.0.0.0" || h === "::") return "lan";
  return "custom";
}

function isLoopbackString(host: string): boolean {
  const h = host.trim();
  return h === "127.0.0.1" || h === "::1" || h.startsWith("127.");
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  open,
  config,
  mcpRunning,
  lanIps,
  onGenerateToken,
  onSave,
  onClose,
}) => {
  const [bindMode, setBindMode] = useState<BindMode>(() => detectMode(config.mcp_bind_host));
  const [customHost, setCustomHost] = useState(
    detectMode(config.mcp_bind_host) === "custom"
      ? config.mcp_bind_host
      : lanIps[0] ?? ""
  );
  const [authToken, setAuthToken] = useState(config.mcp_auth_token);
  const [copiedToken, setCopiedToken] = useState(false);
  const [mcpPort, setMcpPort] = useState(String(config.mcp_port));
  const [relayPort, setRelayPort] = useState(String(config.relay_port));
  const [restoreCursor, setRestoreCursor] = useState(config.restore_cursor);
  const [showAllWindows, setShowAllWindows] = useState(config.show_all_windows);
  const [autoStartMcp, setAutoStartMcp] = useState(config.auto_start_mcp);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      const m = detectMode(config.mcp_bind_host);
      setBindMode(m);
      setCustomHost(m === "custom" ? config.mcp_bind_host : lanIps[0] ?? "");
      setAuthToken(config.mcp_auth_token);
      setCopiedToken(false);
      setMcpPort(String(config.mcp_port));
      setRelayPort(String(config.relay_port));
      setRestoreCursor(config.restore_cursor);
      setShowAllWindows(config.show_all_windows);
      setAutoStartMcp(config.auto_start_mcp);
      setError(null);
    }
  }, [open, config, lanIps]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    if (open) window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const effectiveBindHost =
    bindMode === "local"
      ? "127.0.0.1"
      : bindMode === "lan"
        ? "0.0.0.0"
        : customHost.trim();

  const needsToken = effectiveBindHost !== "" && !isLoopbackString(effectiveBindHost);

  const ensureToken = async () => {
    if (!authToken.trim()) {
      try {
        const tok = await onGenerateToken();
        setAuthToken(tok);
      } catch {
        // Backend will still auto-generate on save
      }
    }
  };

  const handleSelectMode = (next: BindMode) => {
    setBindMode(next);
    setError(null);
    if (next === "custom" && !customHost.trim() && lanIps.length > 0) {
      setCustomHost(lanIps[0]);
    }
    if (next !== "local") {
      void ensureToken();
    }
  };

  const handleRegenerateToken = async () => {
    try {
      const tok = await onGenerateToken();
      setAuthToken(tok);
      setCopiedToken(false);
    } catch (e) {
      setError(String(e));
    }
  };

  const handleCopyToken = async () => {
    if (!authToken.trim()) return;
    try {
      await navigator.clipboard.writeText(authToken.trim());
    } catch {
      const ta = document.createElement("textarea");
      ta.value = authToken.trim();
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      document.body.removeChild(ta);
    }
    setCopiedToken(true);
    setTimeout(() => setCopiedToken(false), 1500);
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const mp = Number(mcpPort);
    const rp = Number(relayPort);
    if (!effectiveBindHost) {
      setError("请输入有效的网卡 IP 地址");
      return;
    }
    if (!Number.isInteger(mp) || mp < 1024 || mp > 65535) {
      setError("MCP 端口需为 1024–65535 之间的整数");
      return;
    }
    if (!Number.isInteger(rp) || rp < 1 || rp > 65535) {
      setError("Relay 体检端口需为 1–65535 之间的整数");
      return;
    }
    const cleanTok = authToken.trim();
    if (needsToken && cleanTok.length > 0) {
      if (cleanTok.length < 8 || cleanTok.length > 128) {
        setError("局域网访问 Token 长度需在 8–128 个字符之间");
        return;
      }
      if (!/^[A-Za-z0-9._-]+$/.test(cleanTok)) {
        setError("Token 仅支持字母、数字及 - _ .");
        return;
      }
    }

    onSave({
      ...config,
      mcp_bind_host: effectiveBindHost,
      mcp_port: mp,
      mcp_auth_token: cleanTok,
      relay_port: rp,
      restore_cursor: restoreCursor,
      show_all_windows: showAllWindows,
      auto_start_mcp: autoStartMcp,
    });
    onClose();
  };

  const listenChanged =
    Number(mcpPort) !== config.mcp_port || effectiveBindHost !== config.mcp_bind_host;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-[1px]"
      onMouseDown={onClose}
    >
      <div
        className="max-h-[90vh] w-full max-w-[500px] overflow-y-auto rounded-xl border border-zinc-200 bg-white p-5 shadow-2xl dark:border-zinc-700 dark:bg-zinc-900"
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
          {/* Bind host selector */}
          <div className="space-y-2">
            <span className="block text-zinc-600 dark:text-zinc-300">
              MCP 监听范围
            </span>
            <div className="grid grid-cols-3 gap-1 rounded-lg bg-zinc-100 p-1 dark:bg-zinc-800">
              {(
                [
                  ["local", "仅本机 (127.0.0.1)"],
                  ["lan", "局域网 (0.0.0.0)"],
                  ["custom", "指定网卡 IP"],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  onClick={() => handleSelectMode(key)}
                  className={`whitespace-nowrap rounded-md px-2 py-1.5 text-[11px] font-medium transition ${
                    bindMode === key
                      ? "bg-white text-zinc-900 shadow-xs dark:bg-zinc-700 dark:text-white"
                      : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>

            {bindMode === "custom" && (
              <div className="flex items-center gap-2">
                <input
                  type="text"
                  value={customHost}
                  onChange={(e) => setCustomHost(e.target.value)}
                  placeholder="例如 192.168.1.25 或 Tailscale IP"
                  className="h-8 min-w-0 flex-1 rounded-md border border-zinc-200 bg-zinc-50 px-2.5 font-mono text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-100"
                />
                {lanIps.length > 0 && (
                  <select
                    value={lanIps.includes(customHost.trim()) ? customHost.trim() : ""}
                    onChange={(e) => {
                      if (e.target.value) setCustomHost(e.target.value);
                    }}
                    title="从本机网卡快速选择"
                    className="h-8 shrink-0 rounded-md border border-zinc-200 bg-white px-2 font-mono text-[11px] text-zinc-700 outline-none focus:border-violet-500 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200"
                  >
                    <option value="">选择网卡 IP…</option>
                    {lanIps.map((ip, idx) => (
                      <option key={ip} value={ip}>
                        {ip}
                        {idx === 0 ? "（推荐）" : ""}
                      </option>
                    ))}
                  </select>
                )}
              </div>
            )}

            {needsToken && (
              <div className="space-y-2 rounded-lg border border-amber-500/35 bg-amber-500/5 p-2.5">
                <div className="flex items-center gap-1.5 font-medium text-amber-700 dark:text-amber-300">
                  <ShieldAlert className="h-3.5 w-3.5 shrink-0" />
                  <span>局域网访问 Token（强制启用）</span>
                </div>
                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    value={authToken}
                    onChange={(e) => setAuthToken(e.target.value)}
                    placeholder="保存时自动生成 32 位随机 Token"
                    className="h-8 min-w-0 flex-1 rounded-md border border-zinc-200 bg-white px-2 font-mono text-[11px] text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-100"
                  />
                  <button
                    type="button"
                    onClick={handleCopyToken}
                    title="复制 Token"
                    className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
                  >
                    {copiedToken ? (
                      <Check className="h-3.5 w-3.5 text-emerald-500" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={handleRegenerateToken}
                    title="重新生成随机 Token（保存后立即生效）"
                    className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-700"
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                  </button>
                </div>
                <p className="text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
                  远程 Agent 在 URL 附带{" "}
                  <code className="rounded bg-zinc-200/70 px-1 font-mono dark:bg-zinc-800">
                    ?token=...
                  </code>
                  （亦支持 <code className="font-mono">Authorization: Bearer</code>
                  ）即可鉴权；切回仅本机后无需携带 Token。
                </p>
              </div>
            )}
          </div>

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

          {mcpRunning && listenChanged && (
            <p className="text-[11px] text-amber-600 dark:text-amber-400">
              MCP 服务正在运行，修改监听地址或端口后需重新开关顶部 MCP 才会生效。
            </p>
          )}

          <label className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border border-zinc-200 p-2.5 dark:border-zinc-800">
            <div>
              <div className="font-medium text-zinc-800 dark:text-zinc-100">
                启动时自动开启 MCP（保持只读）
              </div>
              <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                默认关闭（零后台监听）；开启后按当前监听地址与端口自动启动，仍保持只读安全状态。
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
            <div className="flex shrink-0 gap-2">
              <button
                type="button"
                onClick={onClose}
                className="inline-flex h-8 shrink-0 items-center whitespace-nowrap rounded-md border border-zinc-200 px-3 text-xs text-zinc-600 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
              >
                取消
              </button>
              <button
                type="submit"
                className="inline-flex h-8 shrink-0 items-center whitespace-nowrap rounded-md bg-zinc-900 px-3.5 text-xs font-medium text-white hover:bg-zinc-700 dark:bg-zinc-100 dark:text-zinc-900 dark:hover:bg-zinc-200"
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
