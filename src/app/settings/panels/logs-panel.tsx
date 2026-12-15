import { useEffect, useRef, useState } from "react"
import {
  ArrowDownToLineIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ScrollTextIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { useLogs } from "@/hooks/use-local-tools"
import { useDaemon } from "@/hooks/use-server"
import { useT } from "@/lib/i18n"
import type { LogLevel } from "@/lib/lair/types"

import { StatTile } from "../components/stat-tile"
import { DaemonOffline, PanelHeader } from "../components/settings-primitives"

type LevelFilter = "all" | LogLevel

const levelFilters: { value: LevelFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "debug", label: "DEBUG" },
  { value: "info", label: "INFO" },
  { value: "warn", label: "WARNING" },
  { value: "error", label: "ERROR" },
]

const levelTones: Record<string, string> = {
  debug: "text-zinc-500",
  info: "text-sky-400",
  warn: "text-amber-400",
  error: "text-red-400",
}

function toneOf(level: string): "debug" | "info" | "warn" | "error" {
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

  const errors = logs.entries.filter(
    (entry) => toneOf(String(entry.level)) === "error"
  ).length
  const warnings = logs.entries.filter(
    (entry) => toneOf(String(entry.level)) === "warn"
  ).length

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
        <StatTile label={t("logs.errors")} value={errors} />
        <StatTile label={t("logs.warnings")} value={warnings} />
        <StatTile label={t("logs.sources")} value={logs.sources.length || 1} />
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        <Input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={t("logs.search")}
          className="h-7 w-56 font-mono text-xs"
        />
        {logs.isLive && logs.sources.length > 0 ? (
          <div className="flex flex-wrap gap-1">
            {logs.sources.map((source) => (
              <Button
                key={source.id}
                size="sm"
                variant={logs.selected === source.path ? "secondary" : "ghost"}
                className="h-7 max-w-48 truncate font-mono text-[11px]"
                onClick={() => logs.setSelected(source.path)}
              >
                {source.label}
              </Button>
            ))}
          </div>
        ) : null}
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

      <div className="flex flex-wrap gap-1.5">
        {levelFilters.map((item) => (
          <Button
            key={item.value}
            size="sm"
            variant={filter === item.value ? "info" : "outline"}
            onClick={() => setFilter(item.value)}
          >
            {item.value === "all" ? t("logs.filter_all") : item.label}
          </Button>
        ))}
      </div>

      <div className="overflow-hidden rounded-xl border">
        <div className="flex items-center gap-2 border-b bg-muted/40 px-4 py-2.5">
          <span className="size-1.5 animate-pulse rounded-full bg-red-500" />
          <span className="truncate font-mono text-[12px] font-semibold">
            tail -f storage/logs/*.log
          </span>
          <span className="ml-auto shrink-0 font-mono text-[11px] text-muted-foreground">
            {t("logs.lines_count", {
              shown: visibleLogs.length,
              total: logs.entries.length,
            })}
          </span>
        </div>
        <div
          ref={consoleRef}
          className="console-scroll h-[420px] overflow-y-auto bg-zinc-950 p-4 font-mono text-[11.5px] leading-[1.9] text-zinc-100"
        >
          {visibleLogs.length > 0 ? (
            visibleLogs.map((entry) => {
              const tone = toneOf(String(entry.level))
              const open = expanded.has(entry.id)

              return (
                <div key={entry.id}>
                  <div
                    className={
                      entry.details
                        ? "cursor-pointer px-1 hover:bg-white/[0.04]"
                        : "px-1"
                    }
                    onClick={
                      entry.details
                        ? () =>
                            setExpanded((current) => {
                              const next = new Set(current)
                              if (next.has(entry.id)) next.delete(entry.id)
                              else next.add(entry.id)
                              return next
                            })
                        : undefined
                    }
                  >
                    <div className="flex gap-2.5">
                      <span className="shrink-0 text-zinc-500">{entry.at}</span>
                      <span
                        className={cn(
                          "w-[62px] shrink-0 font-bold",
                          levelTones[tone]
                        )}
                      >
                        {String(entry.level).toUpperCase()}
                      </span>
                      <span className="hidden shrink-0 text-violet-400 sm:inline">
                        {entry.source}
                      </span>
                      <span className="flex-1 break-all">{entry.message}</span>
                      {entry.details ? (
                        open ? (
                          <ChevronDownIcon className="mt-1.5 size-3 shrink-0 text-zinc-500" />
                        ) : (
                          <ChevronRightIcon className="mt-1.5 size-3 shrink-0 text-zinc-500" />
                        )
                      ) : null}
                    </div>
                  </div>
                  {open && entry.details ? (
                    <pre className="my-1 ml-[74px] rounded border border-zinc-800 bg-zinc-900 p-2.5 text-[10.5px] leading-relaxed whitespace-pre-wrap text-rose-200">
                      {entry.details}
                    </pre>
                  ) : null}
                </div>
              )
            })
          ) : (
            <div className="py-12 text-center text-zinc-500">
              {t("logs.empty")}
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
