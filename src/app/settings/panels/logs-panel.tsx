import { useEffect, useRef, useState } from "react"
import {
  ArrowDownToLineIcon,
  ChevronRightIcon,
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
  const [filter, setFilter] = useState<LevelFilter>("all")
  const [query, setQuery] = useState("")
  const [follow, setFollow] = useState(true)
  const [expanded, setExpanded] = useState<Set<string>>(new Set())
  const consoleRef = useRef<HTMLDivElement>(null)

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

  useEffect(() => {
    if (follow && consoleRef.current) {
      consoleRef.current.scrollTop = consoleRef.current.scrollHeight
    }
  }, [follow, visibleLogs.length])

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
        <div className="flex items-center gap-2 border-b px-4 py-2">
          <span
            className={cn(
              "size-1.5 shrink-0 rounded-full",
              follow && logs.isLive
                ? "animate-pulse bg-emerald-500"
                : "bg-muted-foreground/40"
            )}
          />
          {logs.sources.length > 0 ? (
            <div className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto">
              {logs.sources.map((source) => (
                <button
                  key={source.id}
                  type="button"
                  onClick={() => logs.setSelected(source.path)}
                  className={cn(
                    "max-w-48 shrink-0 truncate rounded-md px-2 py-1 text-[11px] font-medium transition-colors",
                    logs.selected === source.path
                      ? "bg-secondary text-secondary-foreground"
                      : "text-muted-foreground hover:bg-muted hover:text-foreground"
                  )}
                >
                  {source.label}
                </button>
              ))}
            </div>
          ) : (
            <span className="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">
              {t("logs.title")}
            </span>
          )}
          <span className="ml-auto shrink-0 font-mono text-[10.5px] text-muted-foreground tabular-nums">
            {t("logs.lines_count", {
              shown: visibleLogs.length,
              total: logs.entries.length,
            })}
          </span>
        </div>

        <div
          ref={consoleRef}
          className="max-h-[480px] min-h-[220px] overflow-y-auto"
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
            <div className="flex h-[220px] flex-col items-center justify-center gap-2 text-center">
              <ScrollTextIcon className="size-6 text-muted-foreground/40" />
              <p className="text-xs text-muted-foreground">{t("logs.empty")}</p>
            </div>
          )}
        </div>
      </div>

      {logs.isLive && logs.sources.length === 0 ? (
        <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
          <ScrollTextIcon className="size-3.5" />
          {t("logs.no_files")}
        </p>
      ) : null}
    </div>
  )
}
