import { useEffect, useMemo, useRef, useState } from "react"
import {
  ArrowDownToLineIcon,
  ChevronRightIcon,
  FileTextIcon,
  RefreshCwIcon,
  ScrollTextIcon,
  SearchIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { useLogs, type LogView } from "@/hooks/use-local-tools"
import { useDaemon } from "@/hooks/use-server"
import { useT } from "@/lib/i18n"
import type { LogSource } from "@/lib/lair/api"
import type { LogLevel } from "@/lib/lair/types"

import { StatTile } from "../components/stat-tile"
import { DaemonOffline, PanelHeader } from "../components/settings-primitives"

type LevelFilter = "all" | LogLevel
type Tone = "debug" | "info" | "warn" | "error"

const levelFilters: LevelFilter[] = ["all", "debug", "info", "warn", "error"]

const levelLabels: Record<Tone, string> = {
  debug: "DEBUG",
  info: "INFO",
  warn: "WARN",
  error: "ERROR",
}

const levelBadges: Record<Tone, string> = {
  debug: "bg-zinc-500/10 text-zinc-600 dark:text-zinc-400",
  info: "bg-sky-500/10 text-sky-600 dark:text-sky-400",
  warn: "bg-amber-500/10 text-amber-600 dark:text-amber-400",
  error: "bg-red-500/10 text-red-600 dark:text-red-400",
}

function toneOf(level: string): Tone {
  const value = level.toLowerCase()

  if (["error", "critical", "alert", "emergency"].includes(value)) {
    return "error"
  }

  if (["warning", "warn"].includes(value)) {
    return "warn"
  }

  if (["debug", "trace"].includes(value)) {
    return "debug"
  }

  return "info"
}

/** Laravel stamps a full date; the row only needs the clock. */
function timeOf(value: string) {
  const match = value.match(/\d{2}:\d{2}:\d{2}/)
  return match ? match[0] : value
}

/** The backend labels sources as "project · file.log". */
function projectOf(source: LogSource) {
  return source.label.split(" · ")[0] || source.label
}

function fileOf(source: LogSource) {
  const parts = source.label.split(" · ")
  return parts.length > 1 ? parts.slice(1).join(" · ") : source.label
}

function LogRow({
  entry,
  open,
  onToggle,
}: {
  entry: LogView
  open: boolean
  onToggle: () => void
}) {
  const tone = toneOf(String(entry.level))

  const content = (
    <>
      <span
        className={cn(
          "mt-0.5 inline-flex w-14 shrink-0 justify-center rounded-full px-1.5 py-0.5 text-[9px] font-semibold tracking-wider",
          levelBadges[tone]
        )}
      >
        {levelLabels[tone]}
      </span>
      <span
        title={entry.at}
        className="mt-0.5 w-14 shrink-0 font-mono text-[10.5px] text-muted-foreground tabular-nums"
      >
        {timeOf(entry.at)}
      </span>
      <span className="min-w-0 flex-1 text-[12.5px] leading-relaxed break-words">
        {entry.message}
      </span>
      {entry.details ? (
        <ChevronRightIcon
          className={cn(
            "mt-0.5 size-3.5 shrink-0 text-muted-foreground transition-transform",
            open && "rotate-90"
          )}
        />
      ) : null}
    </>
  )

  return (
    <div className={cn(open && "bg-muted/30")}>
      {entry.details ? (
        <button
          type="button"
          aria-expanded={open}
          onClick={onToggle}
          className="flex w-full items-start gap-3 px-4 py-2 text-left transition-colors hover:bg-muted/40"
        >
          {content}
        </button>
      ) : (
        <div className="flex items-start gap-3 px-4 py-2">{content}</div>
      )}
      {open && entry.details ? (
        <pre className="mx-4 mb-3 rounded-lg border bg-muted/40 p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-muted-foreground">
          {entry.details}
        </pre>
      ) : null}
    </div>
  )
}

export function LogsPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const logs = useLogs()
  const { reload } = logs
  const [filter, setFilter] = useState<LevelFilter>("all")
  const [query, setQuery] = useState("")
  const [follow, setFollow] = useState(true)
  const [expanded, setExpanded] = useState<Set<string>>(new Set())
  const feedRef = useRef<HTMLDivElement>(null)

  const search = query.trim().toLowerCase()
  const visibleLogs = logs.entries.filter((entry) => {
    if (filter !== "all" && toneOf(String(entry.level)) !== filter) {
      return false
    }

    return (
      !search ||
      entry.message.toLowerCase().includes(search) ||
      entry.source.toLowerCase().includes(search)
    )
  })

  const counts: Record<LevelFilter, number> = {
    all: logs.entries.length,
    debug: 0,
    info: 0,
    warn: 0,
    error: 0,
  }

  for (const entry of logs.entries) {
    counts[toneOf(String(entry.level))] += 1
  }

  // One entry per project, then its files, in the backend's order.
  const projects = useMemo(() => {
    const grouped = new Map<string, LogSource[]>()

    for (const source of logs.sources) {
      const project = projectOf(source)
      grouped.set(project, [...(grouped.get(project) ?? []), source])
    }

    return [...grouped.entries()]
  }, [logs.sources])

  const current = logs.sources.find((source) => source.path === logs.selected)

  // The backend returns the newest entries first: following means keeping the
  // view pinned to the top.
  useEffect(() => {
    if (follow && feedRef.current) {
      feedRef.current.scrollTop = 0
    }
  }, [follow, visibleLogs.length])

  // Live tail of the selected file while following.
  useEffect(() => {
    if (!follow) {
      return
    }

    const timer = window.setInterval(() => void reload(), 2000)
    return () => window.clearInterval(timer)
  }, [follow, reload])

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("logs.title")}
          description={t("logs.desc_offline")}
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <PanelHeader
        title={t("logs.title")}
        description={t("logs.desc")}
        actions={
          <Button
            variant="destructive"
            size="sm"
            onClick={() => {
              void logs.clear().then((ok) => {
                if (ok) {
                  toast.success(t("logs.cleared"))
                }
              })
            }}
          >
            <Trash2Icon />
            {t("logs.clear")}
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <StatTile label={t("logs.lines")} value={logs.entries.length} />
        <StatTile label={t("logs.errors")} value={counts.error} />
        <StatTile label={t("logs.warnings")} value={counts.warn} />
        <StatTile label={t("logs.sources")} value={logs.sources.length} />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <div className="relative">
          <SearchIcon className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("logs.search")}
            className="h-7 w-60 rounded-lg pl-8 text-xs"
          />
        </div>

        <div className="flex flex-wrap items-center gap-0.5">
          {levelFilters.map((value) => {
            const active = filter === value

            return (
              <button
                key={value}
                type="button"
                onClick={() => setFilter(value)}
                className={cn(
                  "inline-flex h-7 items-center gap-1.5 rounded-full px-2.5 text-[11px] font-medium transition-colors",
                  active
                    ? "bg-secondary text-secondary-foreground"
                    : "text-muted-foreground hover:bg-muted hover:text-foreground"
                )}
              >
                {value === "all" ? t("logs.filter_all") : levelLabels[value]}
                <span
                  className={cn(
                    "rounded-full px-1 text-[9.5px] tabular-nums",
                    active ? "bg-background/70" : "bg-muted"
                  )}
                >
                  {counts[value]}
                </span>
              </button>
            )
          })}
        </div>

        <Button
          size="sm"
          variant={follow ? "info" : "outline"}
          className="ml-auto h-7"
          onClick={() => setFollow((value) => !value)}
        >
          <ArrowDownToLineIcon />
          {t("logs.follow")}
        </Button>
      </div>

      <div className="overflow-hidden rounded-xl border bg-card">
        <div className="grid md:grid-cols-[210px_minmax(0,1fr)]">
          <aside className="flex max-h-48 flex-col overflow-y-auto border-b p-1.5 md:max-h-[480px] md:border-r md:border-b-0">
            <div className="flex items-center justify-between px-1.5 py-1">
              <span className="text-[10px] font-semibold tracking-wider text-muted-foreground uppercase">
                {t("logs.sources")}
              </span>
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label={t("logs.refresh_sources")}
                onClick={() => void logs.refresh()}
              >
                <RefreshCwIcon />
              </Button>
            </div>

            {projects.length > 0 ? (
              projects.map(([project, list]) => (
                <div key={project} className="pb-1">
                  <p className="truncate px-2 py-1 text-[10px] font-semibold tracking-wider text-muted-foreground uppercase">
                    {project}
                  </p>
                  {list.map((source) => (
                    <button
                      key={source.id}
                      type="button"
                      title={source.path}
                      onClick={() => logs.setSelected(source.path)}
                      className={cn(
                        "flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-[11.5px] transition-colors",
                        logs.selected === source.path
                          ? "bg-secondary font-medium text-secondary-foreground"
                          : "text-muted-foreground hover:bg-muted hover:text-foreground"
                      )}
                    >
                      <FileTextIcon className="size-3 shrink-0" />
                      <span className="min-w-0 flex-1 truncate">
                        {fileOf(source)}
                      </span>
                    </button>
                  ))}
                </div>
              ))
            ) : (
              <p className="px-2 py-2 text-[11px] leading-snug text-muted-foreground">
                {t("logs.no_files")}
              </p>
            )}
          </aside>

          <section className="flex min-h-[280px] min-w-0 flex-col">
            <div className="flex items-center gap-2 border-b px-4 py-2">
              <span
                className={cn(
                  "size-1.5 shrink-0 rounded-full",
                  follow && logs.isLive
                    ? "animate-pulse bg-emerald-500"
                    : "bg-muted-foreground/40"
                )}
              />
              <span className="min-w-0 flex-1 truncate text-[11.5px] font-medium">
                {current ? fileOf(current) : t("logs.title")}
              </span>
              <span className="shrink-0 font-mono text-[10.5px] text-muted-foreground tabular-nums">
                {t("logs.lines_count", {
                  shown: visibleLogs.length,
                  total: logs.entries.length,
                })}
              </span>
            </div>

            <div
              ref={feedRef}
              className="max-h-[480px] min-h-[240px] flex-1 overflow-y-auto"
            >
              {visibleLogs.length > 0 ? (
                <div className="divide-y divide-border/60">
                  {visibleLogs.map((entry) => (
                    <LogRow
                      key={entry.id}
                      entry={entry}
                      open={expanded.has(entry.id)}
                      onToggle={() =>
                        setExpanded((current) => {
                          const next = new Set(current)
                          if (next.has(entry.id)) {
                            next.delete(entry.id)
                          } else {
                            next.add(entry.id)
                          }
                          return next
                        })
                      }
                    />
                  ))}
                </div>
              ) : (
                <div className="flex h-[240px] flex-col items-center justify-center gap-2 text-center">
                  <ScrollTextIcon className="size-6 text-muted-foreground/40" />
                  <p className="text-xs text-muted-foreground">
                    {t("logs.empty")}
                  </p>
                </div>
              )}
            </div>
          </section>
        </div>
      </div>
    </div>
  )
}
