import React, { useEffect, useState } from "react";
import { X, Copy, Check, ShieldCheck, AlertTriangle, ChevronDown } from "lucide-react";

interface McpConfigModalProps {
  open: boolean;
  bindHost: string;
  port: number;
  running: boolean;
  authRequired: boolean;
  authToken: string;
  lanIps: string[];
  configPendingRestart: boolean;
  onOpenSettings: () => void;
  onClose: () => void;
}

function formatUrlHost(host: string): string {
  return host.includes(":") && !host.startsWith("[") ? `[${host}]` : host;
}

export const McpConfigModal: React.FC<McpConfigModalProps> = ({
  open,
  bindHost,
  port,
  running,
  authRequired,
  authToken,
  lanIps,
  configPendingRestart,
  onOpenSettings,
  onClose,
}) => {
  const [mode, setMode] = useState<"http" | "sse">("http");
  const [selectedLanIp, setSelectedLanIp] = useState<string>("");
  const [showFirewallTip, setShowFirewallTip] = useState(false);
  const [copied, setCopied] = useState(false);
  const [copiedFw, setCopiedFw] = useState(false);

  useEffect(() => {
    if (open) {
      setSelectedLanIp(lanIps[0] ?? "");
      setShowFirewallTip(false);
      setCopied(false);
      setCopiedFw(false);
    }
  }, [open, lanIps]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    if (open) window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const isWildcardBind = bindHost === "0.0.0.0" || bindHost === "::";
  const displayHost = authRequired
    ? isWildcardBind
      ? selectedLanIp || lanIps[0] || "<本机局域网IP>"
      : bindHost
    : bindHost || "127.0.0.1";

  const tokenQuery = authRequired
    ? `?token=${authToken || "<启动MCP后自动生成>"}`
    : "";

  const baseUrl = `http://${formatUrlHost(displayHost)}:${port}`;

  const httpConfig = JSON.stringify(
    {
      mcpServers: {
        wxpilot: {
          url: `${baseUrl}/mcp${tokenQuery}`,
        },
      },
    },
    null,
    2
  );

  const sseConfig = JSON.stringify(
    {
      mcpServers: {
        wxpilot: {
          type: "sse",
          url: `${baseUrl}/sse${tokenQuery}`,
        },
      },
    },
    null,
    2
  );

  const currentJson = mode === "http" ? httpConfig : sseConfig;
  const fwCommand = `New-NetFirewallRule -DisplayName "WxPilot MCP" -Direction Inbound -Protocol TCP -LocalPort ${port} -Action Allow`;

  const copyText = async (text: string, onDone: () => void) => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      const ta = document.createElement("textarea");
      ta.value = text;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      document.body.removeChild(ta);
    }
    onDone();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-[1px]"
      onMouseDown={onClose}
    >
      <div
        className="w-full max-w-[640px] rounded-xl border border-zinc-200 bg-white p-5 shadow-2xl dark:border-zinc-700 dark:bg-zinc-900"
        onMouseDown={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                MCP 客户端配置
              </h2>
              <span
                className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                  running
                    ? "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                    : "bg-zinc-100 text-zinc-500 dark:bg-zinc-800 dark:text-zinc-400"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    running ? "bg-emerald-500" : "bg-zinc-400"
                  }`}
                />
                {running ? "运行中" : "未启动"}
              </span>
              {authRequired && (
                <span className="inline-flex items-center rounded-full bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300">
                  局域网 · Token 鉴权
                </span>
              )}
            </div>
            <p className="mt-1 font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
              当前监听：{bindHost}:{port}
            </p>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {configPendingRestart && (
          <div className="mt-3 flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-[11px] text-amber-700 dark:text-amber-300">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span>
              监听地址或端口已在设置中变更，请先停止并重新启动顶部 MCP 开关使其生效。
            </span>
          </div>
        )}

        {/* Controls row: Transport tabs + optional LAN IP select */}
        <div className="mt-3.5 flex flex-wrap items-center gap-2.5">
          <div className="flex min-w-[260px] flex-1 gap-1 rounded-lg bg-zinc-100 p-1 dark:bg-zinc-800">
            <button
              type="button"
              onClick={() => setMode("http")}
              className={`flex-1 whitespace-nowrap rounded-md px-2.5 py-1.5 text-xs font-medium transition ${
                mode === "http"
                  ? "bg-white text-zinc-900 shadow-xs dark:bg-zinc-700 dark:text-white"
                  : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400"
              }`}
            >
              Streamable HTTP（推荐）
            </button>
            <button
              type="button"
              onClick={() => setMode("sse")}
              className={`flex-1 whitespace-nowrap rounded-md px-2.5 py-1.5 text-xs font-medium transition ${
                mode === "sse"
                  ? "bg-white text-zinc-900 shadow-xs dark:bg-zinc-700 dark:text-white"
                  : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400"
              }`}
            >
              Legacy SSE
            </button>
          </div>

          {authRequired && isWildcardBind && lanIps.length > 0 && (
            <label className="flex shrink-0 items-center gap-1.5 text-xs text-zinc-500 dark:text-zinc-400">
              <span className="whitespace-nowrap">访问 IP</span>
              <select
                value={selectedLanIp || lanIps[0]}
                onChange={(e) => setSelectedLanIp(e.target.value)}
                className="h-8 rounded-lg border border-zinc-200 bg-zinc-50 px-2.5 font-mono text-xs text-zinc-800 outline-none focus:border-violet-500 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-100"
              >
                {lanIps.map((ip, idx) => (
                  <option key={ip} value={ip}>
                    {ip}
                    {idx === 0 ? "（推荐）" : ""}
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>

        {/* JSON preview */}
        <pre className="mt-3 overflow-x-auto rounded-lg border border-zinc-200 bg-zinc-950 px-4 py-3.5 font-mono text-[12px] leading-relaxed text-emerald-300 dark:border-zinc-800">
          {currentJson}
        </pre>

        {/* Context hint / collapsible firewall helper */}
        {authRequired ? (
          <div className="mt-3 rounded-lg border border-zinc-200 bg-zinc-50/80 px-3 py-2 text-[11px] text-zinc-600 dark:border-zinc-800 dark:bg-zinc-800/50 dark:text-zinc-300">
            <div className="flex items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-1.5">
                <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                <span className="truncate text-zinc-600 dark:text-zinc-300">
                  已通过 <code className="font-mono">?token=...</code> 鉴权（亦支持{" "}
                  <code className="font-mono">Authorization: Bearer</code>）
                </span>
              </div>
              <button
                type="button"
                onClick={() => setShowFirewallTip((v) => !v)}
                className="inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap font-medium text-violet-600 hover:text-violet-700 dark:text-violet-400"
              >
                <span>防火墙放行命令</span>
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform ${
                    showFirewallTip ? "rotate-180" : ""
                  }`}
                />
              </button>
            </div>

            {showFirewallTip && (
              <div className="mt-2 space-y-1.5 border-t border-zinc-200 pt-2 dark:border-zinc-700/80">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-zinc-500 dark:text-zinc-400">
                    若局域网其他机器连不通，请以管理员运行 PowerShell 放行入站端口：
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      copyText(fwCommand, () => {
                        setCopiedFw(true);
                        setTimeout(() => setCopiedFw(false), 1600);
                      })
                    }
                    className="inline-flex h-6 shrink-0 items-center gap-1 whitespace-nowrap rounded border border-zinc-300 bg-white px-2 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-600 dark:bg-zinc-800 dark:text-zinc-200 dark:hover:bg-zinc-700"
                  >
                    {copiedFw ? (
                      <Check className="h-3 w-3 text-emerald-500" />
                    ) : (
                      <Copy className="h-3 w-3" />
                    )}
                    <span>{copiedFw ? "已复制" : "复制命令"}</span>
                  </button>
                </div>
                <pre className="whitespace-pre-wrap break-all rounded-md bg-zinc-900 px-2.5 py-2 font-mono text-[11px] leading-relaxed text-zinc-200">
                  {fwCommand}
                </pre>
              </div>
            )}
          </div>
        ) : (
          <div className="mt-3 flex items-center justify-between gap-3 rounded-lg border border-zinc-200/80 bg-zinc-50 px-3 py-2 text-[11px] text-zinc-500 dark:border-zinc-800 dark:bg-zinc-800/50 dark:text-zinc-400">
            <span className="min-w-0">
              Agent 在局域网其他机器上？可切换为局域网监听（带 Token 鉴权）
            </span>
            <button
              type="button"
              onClick={() => {
                onClose();
                onOpenSettings();
              }}
              className="shrink-0 whitespace-nowrap font-medium text-violet-600 hover:underline dark:text-violet-400"
            >
              前往设置
            </button>
          </div>
        )}

        {/* Footer */}
        <div className="mt-4 flex items-center justify-between gap-4">
          <span className="min-w-0 truncate text-[11px] text-zinc-500 dark:text-zinc-400">
            暴露 6 个工具：status / snapshot / click / input / scroll / key
          </span>
          <button
            type="button"
            onClick={() =>
              copyText(currentJson, () => {
                setCopied(true);
                setTimeout(() => setCopied(false), 1600);
              })
            }
            className="inline-flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg bg-violet-600 px-3.5 text-xs font-medium text-white transition hover:bg-violet-700"
          >
            {copied ? (
              <>
                <Check className="h-3.5 w-3.5" />
                <span>已复制</span>
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" />
                <span>一键复制 JSON</span>
              </>
            )}
          </button>
        </div>
      </div>
    </div>
  );
};
