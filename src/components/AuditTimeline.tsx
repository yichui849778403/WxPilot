import React from "react";
import { Trash2, Crosshair, Activity } from "lucide-react";
import type { AuditEntry } from "../types";

interface AuditTimelineProps {
  entries: AuditEntry[];
  selectedEntryId: string | null;
  onSelectEntry: (entry: AuditEntry | null) => void;
  onClear: () => void;
}

const ACTION_STYLES: Record<string, string> = {
  SNAPSHOT:
    "border-sky-500/30 bg-sky-500/12 text-sky-700 dark:text-sky-300",
  CLICK:
    "border-amber-500/30 bg-amber-500/12 text-amber-700 dark:text-amber-300",
  INPUT:
    "border-cyan-500/30 bg-cyan-500/12 text-cyan-700 dark:text-cyan-300",
  SCROLL:
    "border-teal-500/30 bg-teal-500/12 text-teal-700 dark:text-teal-300",
  KEY:
    "border-indigo-500/30 bg-indigo-500/12 text-indigo-700 dark:text-indigo-300",
  BLOCKED:
    "border-rose-500/35 bg-rose-500/12 text-rose-700 dark:text-rose-300",
  EMERGENCY:
    "border-rose-600 bg-rose-600 text-white",
};

export const AuditTimeline: React.FC<AuditTimelineProps> = ({
  entries,
  selectedEntryId,
  onSelectEntry,
  onClear,
}) => {
  return (
    <section className="flex h-full min-w-0 flex-col bg-white dark:bg-zinc-900">
      {/* Header */}
      <div className="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-zinc-200 px-3 dark:border-zinc-800">
        <div className="flex items-center gap-2">
          <span className="text-xs font-semibold text-zinc-800 dark:text-zinc-100">
            AI 操作审计
          </span>
          <span className="rounded-full bg-zinc-100 px-2 py-0.5 font-mono text-[10px] text-zinc-500 dark:bg-zinc-800 dark:text-zinc-400">
            {entries.length} / 500
          </span>
          {selectedEntryId && (
            <button
              type="button"
              onClick={() => onSelectEntry(null)}
              className="rounded-full bg-rose-500/10 px-2 py-0.5 text-[10px] text-rose-600 hover:bg-rose-500/20 dark:text-rose-400"
            >
              取消落点高亮
            </button>
          )}
        </div>

        <button
          type="button"
          onClick={onClear}
          disabled={entries.length === 0}
          className="inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs text-zinc-500 transition hover:bg-zinc-100 hover:text-zinc-800 disabled:cursor-not-allowed disabled:opacity-40 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
        >
          <Trash2 className="h-3.5 w-3.5" />
          <span>清空</span>
        </button>
      </div>

      {/* Scrollable timeline list */}
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {entries.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center px-6 text-center">
            <Activity className="mb-2.5 h-7 w-7 text-zinc-300 dark:text-zinc-700" />
            <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
              暂无操作记录
            </div>
            <p className="mt-1 text-[11px] leading-relaxed text-zinc-400 dark:text-zinc-500">
              所有快照、点击、输入、滚动、按键与拦截事件都会实时记录在此（纯内存，退出即清）。
            </p>
          </div>
        ) : (
          <div className="space-y-1.5">
            {entries.map((entry) => {
              const hasCoord = entry.x !== null && entry.y !== null;
              const isSelected = selectedEntryId === entry.id;
              const badgeStyle =
                ACTION_STYLES[entry.action] ??
                "border-zinc-300 bg-zinc-100 text-zinc-700 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-300";

              return (
                <div
                  key={entry.id}
                  onClick={() => {
                    if (hasCoord) {
                      onSelectEntry(isSelected ? null : entry);
                    }
                  }}
                  className={`rounded-lg border px-2.5 py-2 transition ${
                    hasCoord ? "cursor-pointer" : ""
                  } ${
                    isSelected
                      ? "border-rose-500/50 bg-rose-500/5 dark:bg-rose-500/10"
                      : !entry.ok
                        ? "border-rose-200/80 bg-rose-50/40 hover:border-rose-300 dark:border-rose-900/50 dark:bg-rose-950/20"
                        : "border-zinc-200/80 bg-zinc-50/50 hover:border-zinc-300 hover:bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-800/30 dark:hover:border-zinc-700"
                  }`}
                >
                  {/* Top meta line */}
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <span className="shrink-0 font-mono text-[11px] text-zinc-400">
                        {entry.timestamp}
                      </span>
                      <span
                        className={`inline-flex shrink-0 items-center rounded border px-1.5 py-0.5 font-mono text-[10px] font-semibold tracking-tight ${badgeStyle}`}
                      >
                        {entry.action}
                      </span>
                      <span className="truncate text-xs font-medium text-zinc-800 dark:text-zinc-100">
                        {entry.target}
                      </span>
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      {hasCoord && (
                        <Crosshair
                          className={`h-3 w-3 ${
                            isSelected ? "text-rose-500" : "text-zinc-400"
                          }`}
                        />
                      )}
                      <span className="font-mono text-[10px] tabular-nums text-zinc-400">
                        {entry.duration_ms} ms
                      </span>
                    </div>
                  </div>

                  {/* Purpose violet pill */}
                  {entry.purpose && (
                    <div className="mt-1.5 flex items-start gap-1.5">
                      <span className="inline-flex max-w-full items-center rounded-md border border-violet-500/25 bg-violet-500/10 px-2 py-0.5 text-[11px] leading-snug text-violet-700 dark:text-violet-300">
                        {entry.purpose}
                      </span>
                    </div>
                  )}

                  {/* Optional error / warning detail */}
                  {entry.detail && (
                    <div
                      className={`mt-1 text-[11px] leading-snug ${
                        entry.ok
                          ? "text-amber-600 dark:text-amber-400"
                          : "text-rose-600 dark:text-rose-400"
                      }`}
                    >
                      {entry.detail}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
};
