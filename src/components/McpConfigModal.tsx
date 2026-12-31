import React, { useEffect, useState } from "react";
import { X, Copy, Check } from "lucide-react";

interface McpConfigModalProps {
  open: boolean;
  port: number;
  running: boolean;
  onClose: () => void;
}

export const McpConfigModal: React.FC<McpConfigModalProps> = ({
  open,
  port,
  running,
  onClose,
}) => {
  const [mode, setMode] = useState<"http" | "sse">("http");
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    if (open) window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const httpConfig = JSON.stringify(
    {
      mcpServers: {
        wxpilot: {
          url: `http://127.0.0.1:${port}/mcp`,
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
          url: `http://127.0.0.1:${port}/sse`,
        },
      },
    },
    null,
    2
  );

  const currentJson = mode === "http" ? httpConfig : sseConfig;

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(currentJson);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // Fallback for restricted clipboard contexts
      const ta = document.createElement("textarea");
      ta.value = currentJson;
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      document.body.removeChild(ta);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    }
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
              仅监听本机 127.0.0.1:{port} · 当前状态：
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

        <div className="mt-3 flex items-center justify-between">
          <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
            暴露 6 个工具：status / snapshot / click / input / scroll / key
          </span>
          <button
            type="button"
            onClick={handleCopy}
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
