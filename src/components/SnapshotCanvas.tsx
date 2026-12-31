import React, { useState } from "react";
import {
  Camera,
  ScanText,
  Crosshair,
  AlertTriangle,
  MonitorSmartphone,
  Loader2,
  RotateCcw,
} from "lucide-react";
import type { ClickMarker, OcrItem, RuntimeStatus, SnapshotData } from "../types";

interface SnapshotCanvasProps {
  status: RuntimeStatus;
  snapshot: SnapshotData | null;
  activeMarker: ClickMarker | null;
  capturing: boolean;
  onManualSnapshot: () => void;
  onRelockSameWindow: () => void;
}

export const SnapshotCanvas: React.FC<SnapshotCanvasProps> = ({
  status,
  snapshot,
  activeMarker,
  capturing,
  onManualSnapshot,
  onRelockSameWindow,
}) => {
  const [showOcr, setShowOcr] = useState(true);
  const [showCrosshair, setShowCrosshair] = useState(true);
  const [hoveredOcr, setHoveredOcr] = useState<OcrItem | null>(null);

  const isLocked = status.locked_hwnd !== null;
  const imgSrc = snapshot?.image_base64
    ? `data:${snapshot.mime_type || "image/jpeg"};base64,${snapshot.image_base64}`
    : null;

  const markerFitsCanvas =
    activeMarker &&
    snapshot &&
    activeMarker.x >= 0 &&
    activeMarker.y >= 0 &&
    activeMarker.x <= snapshot.img_width &&
    activeMarker.y <= snapshot.img_height;

  return (
    <section className="flex h-full min-w-0 flex-col bg-zinc-50 dark:bg-zinc-950">
      {/* Compact control bar */}
      <div className="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-zinc-200 bg-white/80 px-3 dark:border-zinc-800 dark:bg-zinc-900/70">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={onManualSnapshot}
            disabled={!isLocked || capturing}
            className="inline-flex h-7 items-center gap-1.5 rounded-md bg-zinc-900 px-2.5 text-xs font-medium text-white transition hover:bg-zinc-700 disabled:cursor-not-allowed disabled:opacity-45 dark:bg-zinc-100 dark:text-zinc-900 dark:hover:bg-zinc-200"
          >
            {capturing ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Camera className="h-3.5 w-3.5" />
            )}
            <span>手动快照</span>
          </button>

          <button
            type="button"
            onClick={() => setShowOcr((v) => !v)}
            className={`inline-flex h-7 items-center gap-1.5 rounded-md border px-2 text-xs transition ${
              showOcr
                ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                : "border-zinc-200 bg-white text-zinc-500 hover:text-zinc-800 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-400"
            }`}
          >
            <ScanText className="h-3.5 w-3.5" />
            <span>叠加 OCR 框</span>
          </button>

          <button
            type="button"
            onClick={() => setShowCrosshair((v) => !v)}
            className={`inline-flex h-7 items-center gap-1.5 rounded-md border px-2 text-xs transition ${
              showCrosshair
                ? "border-rose-500/40 bg-rose-500/10 text-rose-700 dark:text-rose-300"
                : "border-zinc-200 bg-white text-zinc-500 hover:text-zinc-800 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-400"
            }`}
          >
            <Crosshair className="h-3.5 w-3.5" />
            <span>点击准星</span>
          </button>
        </div>

        <div className="truncate font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
          {snapshot ? (
            <span>
              {snapshot.img_width}×{snapshot.img_height} · {snapshot.dpi} DPI ·{" "}
              {snapshot.ocr_items.length} 项文字
            </span>
          ) : status.locked_window ? (
            <span>
              {status.locked_window.client_width}×{status.locked_window.client_height} ·{" "}
              {status.locked_window.dpi} DPI
            </span>
          ) : (
            <span>未锁定窗口</span>
          )}
        </div>
      </div>

      {/* Warning banner if locked window became invalid or OCR fell back */}
      {(status.locked_window_error || snapshot?.ocr_warning) && (
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-amber-500/25 bg-amber-500/10 px-3 py-1.5 text-xs text-amber-800 dark:text-amber-300">
          <div className="flex min-w-0 items-center gap-2">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">
              {status.locked_window_error || snapshot?.ocr_warning}
            </span>
          </div>
          {status.locked_window_error && (
            <button
              type="button"
              onClick={onRelockSameWindow}
              className="inline-flex h-6 shrink-0 items-center gap-1 rounded border border-amber-600/40 bg-amber-500/15 px-2 text-[11px] font-medium text-amber-900 transition hover:bg-amber-500/25 dark:text-amber-200"
              title="重新查找并锁定同名窗口（仅人工触发，保持只读安全状态）"
            >
              <RotateCcw className="h-3 w-3" />
              <span>
                {status.last_locked_title
                  ? `一键重锁「${status.last_locked_title}」`
                  : "一键重锁同名窗口"}
              </span>
            </button>
          )}
        </div>
      )}

      {/* Centered aspect-preserving canvas */}
      <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden p-4">
        {imgSrc && snapshot ? (
          <div className="relative flex max-h-full max-w-full items-center justify-center">
            <div className="relative inline-flex max-h-full max-w-full overflow-hidden rounded-lg border border-zinc-200 bg-white shadow-md dark:border-zinc-800 dark:bg-zinc-900">
              <img
                src={imgSrc}
                alt={snapshot.window_title}
                draggable={false}
                className="block max-h-[calc(100vh-145px)] w-auto max-w-full select-none object-contain"
              />

              {/* Exact 1:1 coordinate space SVG overlay */}
              <svg
                viewBox={`0 0 ${snapshot.img_width} ${snapshot.img_height}`}
                preserveAspectRatio="none"
                className="absolute inset-0 h-full w-full"
              >
                {showOcr &&
                  snapshot.ocr_items.map((item) => {
                    const [bx, by, bw, bh] = item.bbox;
                    const isHovered = hoveredOcr?.id === item.id;
                    return (
                      <rect
                        key={item.id}
                        x={bx}
                        y={by}
                        width={bw}
                        height={bh}
                        rx={2}
                        fill={isHovered ? "rgba(16, 185, 129, 0.24)" : "rgba(16, 185, 129, 0.04)"}
                        stroke={isHovered ? "#059669" : "#10b981"}
                        strokeWidth={isHovered ? 2 : 1.15}
                        className="cursor-crosshair transition-colors"
                        onMouseEnter={() => setHoveredOcr(item)}
                        onMouseLeave={() => setHoveredOcr(null)}
                      />
                    );
                  })}

                {showCrosshair && markerFitsCanvas && activeMarker && (
                  <g className="pointer-events-none">
                    <circle
                      cx={activeMarker.x}
                      cy={activeMarker.y}
                      r={14}
                      fill="none"
                      stroke="#ef4444"
                      strokeWidth={2}
                      className="crosshair-pulse"
                    />
                    <circle
                      cx={activeMarker.x}
                      cy={activeMarker.y}
                      r={10}
                      fill="rgba(239, 68, 68, 0.16)"
                      stroke="#ef4444"
                      strokeWidth={1.6}
                    />
                    <line
                      x1={activeMarker.x - 16}
                      y1={activeMarker.y}
                      x2={activeMarker.x + 16}
                      y2={activeMarker.y}
                      stroke="#ef4444"
                      strokeWidth={1.6}
                    />
                    <line
                      x1={activeMarker.x}
                      y1={activeMarker.y - 16}
                      x2={activeMarker.x}
                      y2={activeMarker.y + 16}
                      stroke="#ef4444"
                      strokeWidth={1.6}
                    />
                    <circle cx={activeMarker.x} cy={activeMarker.y} r={2.8} fill="#ef4444" />
                  </g>
                )}
              </svg>
            </div>
          </div>
        ) : (
          <div className="flex max-w-xs flex-col items-center text-center">
            <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-xl border border-zinc-200 bg-white text-zinc-400 shadow-xs dark:border-zinc-800 dark:bg-zinc-900">
              <MonitorSmartphone className="h-6 w-6" />
            </div>
            <div className="text-sm font-medium text-zinc-700 dark:text-zinc-200">
              {isLocked ? "已锁定目标窗口" : "等待锁定小程序窗口"}
            </div>
            <p className="mt-1.5 text-xs leading-relaxed text-zinc-500 dark:text-zinc-400">
              {isLocked
                ? "点击左上角「手动快照」，或启动 MCP 后由 AI Agent 调用 wxapp_snapshot 实时查看画面与 OCR 坐标。"
                : "请在顶部选择需要观察的微信小程序窗口并点击「锁定」。WxPilot 严格只截取和操作已锁定的单个窗口。"}
            </p>
            {isLocked && (
              <button
                type="button"
                onClick={onManualSnapshot}
                disabled={capturing}
                className="mt-4 inline-flex h-8 items-center gap-1.5 rounded-md bg-emerald-600 px-3.5 text-xs font-medium text-white transition hover:bg-emerald-700 disabled:opacity-50"
              >
                <Camera className="h-3.5 w-3.5" />
                <span>立即截取快照</span>
              </button>
            )}
          </div>
        )}

        {/* Floating bottom status strip for hovered OCR item or active crosshair */}
        {(hoveredOcr || (showCrosshair && markerFitsCanvas && activeMarker)) && (
          <div className="pointer-events-none absolute bottom-3 left-3 right-3 flex justify-center">
            <div className="flex max-w-full items-center gap-2 rounded-full border border-zinc-200/90 bg-white/95 px-3 py-1 text-[11px] shadow-md backdrop-blur dark:border-zinc-700 dark:bg-zinc-900/95">
              {hoveredOcr ? (
                <>
                  <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-emerald-700 dark:text-emerald-300">
                    OCR #{hoveredOcr.id}
                  </span>
                  <span className="truncate font-medium text-zinc-800 dark:text-zinc-100">
                    {hoveredOcr.text}
                  </span>
                  <span className="shrink-0 font-mono text-zinc-500 dark:text-zinc-400">
                    ({hoveredOcr.x}, {hoveredOcr.y})
                  </span>
                </>
              ) : activeMarker ? (
                <>
                  <span className="rounded bg-rose-500/15 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-rose-600 dark:text-rose-400">
                    落点 ({activeMarker.x}, {activeMarker.y})
                  </span>
                  <span className="truncate text-zinc-700 dark:text-zinc-200">
                    {activeMarker.purpose}
                  </span>
                </>
              ) : null}
            </div>
          </div>
        )}
      </div>
    </section>
  );
};
