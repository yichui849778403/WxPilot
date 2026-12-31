import React, { useEffect, useState } from "react";
import { X, Copy, Check, ShieldCheck, AlertTriangle } from "lucide-react";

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
  const [copied, setCopied] = useState(false);
  const [copiedFw, setCopiedFw] = useState(false);

  useEffect(() => {
    if (open) {
      setSelectedLanIp(lanIps[0] ?? "");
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
        className="w-full max-w-lg rounded-xl border border-zinc-200 bg-white p-4 shadow-2xl dark:border-zinc-700 dark:bg-zinc-900"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              MCP 客户端配置
            </h2>
            <p className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
              监听 {bindHost}:{port}
              {authRequired ? "（局域网 · Token 鉴权）" : "（仅本机）"} · 状态：
              {running ? "运行中" : "未启动（请先在顶部启动 MCP）"}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {configPendingRestart && (
          <div className="mt-2.5 flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-2.5 py-2 text-[11px] text-amber-700 dark:text-amber-300">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span>
              监听地址或端口已在设置中变更，请先停止并重新启动顶部 MCP 开关使其生效。
            </span>
          </div>
        )}

        {/* LAN IP selector when listening on 0.0.0.0 */}
        {authRequired && isWildcardBind && lanIps.length > 0 && (
          <div className="mt-2.5 flex flex-wrap items-center gap-1.5 text-[11px]">
            <span className="text-zinc-500 dark:text-zinc-400">目标局域网 IP：</span>
            {lanIps.map((ip) => (
              <button
                key={ip}
                type="button"
                onClick={() => setSelectedLanIp(ip)}
                className={`rounded border px-2 py-0.5 font-mono transition ${
                  (selectedLanIp || lanIps[0]) === ip
                    ? "border-violet-500 bg-violet-500/15 text-violet-700 dark:text-violet-300"
                    : "border-zinc-200 bg-zinc-50 text-zinc-600 hover:border-zinc-300 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300"
                }`}
              >
                {ip}
              </button>
            ))}
          </div>
        )}

        {/* Transport tabs */}
        <div className="mt-3 flex gap-1 rounded-lg bg-zinc-100 p-1 dark:bg-zinc-800">
          <button
            type="button"
            onClick={() => setMode("http")}
            className={`flex-1 rounded-md py-1.5 text-xs font-medium transition ${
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
            className={`flex-1 rounded-md py-1.5 text-xs font-medium transition ${
              mode === "sse"
                ? "bg-white text-zinc-900 shadow-xs dark:bg-zinc-700 dark:text-white"
                : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400"
            }`}
          >
            Legacy SSE（兼容旧客户端）
          </button>
        </div>

        <pre className="mt-3 overflow-x-auto rounded-lg border border-zinc-200 bg-zinc-950 p-3 font-mono text-xs leading-relaxed text-emerald-300 dark:border-zinc-800">
          {currentJson}
        </pre>

        {authRequired ? (
          <div className="mt-2.5 space-y-1.5 rounded-lg border border-zinc-200 bg-zinc-50 p-2.5 text-[11px] text-zinc-600 dark:border-zinc-800 dark:bg-zinc-800/60 dark:text-zinc-300">
            <div className="flex items-center gap-1.5 font-medium text-zinc-800 dark:text-zinc-100">
              <ShieldCheck className="h-3.5 w-3.5 text-emerald-500" />
              <span>局域网鉴权与防火墙提示</span>
            </div>
            <p className="text-zinc-500 dark:text-zinc-400">
              已内置 <code className="font-mono">?token=...</code> URL 鉴权（同时兼容{" "}
              <code className="font-mono">Authorization: Bearer</code>{" "}
              请求头）。若其他机器连不通，请在管理员 PowerShell 放行入站端口：
            </p>
            <div className="flex items-center gap-1.5">
              <code className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap rounded bg-zinc-900 px-2 py-1 font-mono text-[10.5px] text-zinc-200">
                {fwCommand}
              </code>
              <button
                type="button"
                onClick={() =>
                  copyText(fwCommand, () => {
                    setCopiedFw(true);
                    setTimeout(() => setCopiedFw(false), 1600);
                  })
                }
                title="复制防火墙放行命令"
                className="inline-flex h-6 shrink-0 items-center gap-1 rounded border border-zinc-300 bg-white px-2 text-[11px] text-zinc-700 hover:bg-zinc-100 dark:border-zinc-600 dark:bg-zinc-800 dark:text-zinc-200 dark:hover:bg-zinc-700"
              >
                {copiedFw ? (
                  <Check className="h-3 w-3 text-emerald-500" />
                ) : (
                  <Copy className="h-3 w-3" />
                )}
                <span>{copiedFw ? "已复制" : "复制"}</span>
              </button>
            </div>
          </div>
        ) : (
          <div className="mt-2.5 flex items-center justify-between rounded-lg border border-zinc-200/80 bg-zinc-50 px-2.5 py-2 text-[11px] text-zinc-500 dark:border-zinc-800 dark:bg-zinc-800/50 dark:text-zinc-400">
            <span>Agent 在局域网其他机器上？可切换为局域网监听（带 Token 鉴权）</span>
            <button
              type="button"
              onClick={() => {
                onClose();
                onOpenSettings();
              }}
              className="shrink-0 font-medium text-violet-600 hover:underline dark:text-violet-400"
            >
              前往设置
            </button>
          </div>
        )}

        <div className="mt-3 flex items-center justify-between">
          <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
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
            className="inline-flex h-8 items-center gap-1.5 rounded-md bg-violet-600 px-3 text-xs font-medium text-white transition hover:bg-violet-700"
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
