import { useState } from "react"
import { ScrollTextIcon, Trash2Icon } from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import { useLogs } from "@/hooks/use-local-tools"
import { useLair } from "@/lib/lair/store"
import type { LogLevel } from "@/lib/lair/types"

import {
  DaemonOffline,
  EmptyState,
  PanelHeader,
} from "../components/settings-primitives"

type LevelFilter = "all" | LogLevel

const levelFilters: { value: LevelFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "debug", label: "Debug" },
  { value: "info", label: "Info" },
  { value: "warn", label: "Warn" },
  { value: "error", label: "Error" },
]

const levelStyles: Record<LogLevel, string> = {
  debug: "text-muted-foreground",
  info: "text-sky-600 dark:text-sky-400",
  warn: "text-amber-600 dark:text-amber-400",
  error: "text-red-600 dark:text-red-400",
}

export function LogsPanel() {
  const { daemonRunning, setDaemonRunning, clearLogs } = useLair()
  const logs = useLogs()
  const [filter, setFilter] = useState<LevelFilter>("all")

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="Logs"
          description="Daemon and application logs from this session."
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  const visibleLogs =
    filter === "all"
      ? logs.entries
      : logs.entries.filter((entry) => entry.level === filter)

  return (
    <div className="flex flex-col gap-4">
      <PanelHeader
        title="Logs"
        description="The daemon's logs and every site's Laravel logs, read from disk."
        actions={
          <Button
            variant="outline"
            size="sm"
            disabled={logs.isLive}
            title={
              logs.isLive ? "Clearing files on disk is not wired yet" : undefined
            }
            onClick={() => {
              clearLogs()
              toast.success("Logs cleared")
            }}
          >
            <Trash2Icon />
            Clear
          </Button>
        }
      />

      {logs.isLive && logs.sources.length > 0 ? (
        <div className="flex flex-wrap gap-1.5">
          {logs.sources.map((source) => (
            <Button
              key={source.id}
              size="sm"
              variant={logs.selected === source.path ? "default" : "outline"}
              onClick={() => logs.setSelected(source.path)}
            >
              {source.label}
            </Button>
          ))}
        </div>
      ) : null}

      <div className="flex flex-wrap gap-1.5">
        {levelFilters.map((item) => (
          <Button
            key={item.value}
            size="sm"
            variant={filter === item.value ? "default" : "outline"}
            onClick={() => setFilter(item.value)}
          >
            {item.label}
          </Button>
        ))}
      </div>

      {visibleLogs.length > 0 ? (
        <div className="overflow-hidden rounded-xl border">
          {visibleLogs.map((entry) => (
            <div
              key={entry.id}
              className="flex items-start gap-2 border-b px-3 py-2 font-mono text-xs last:border-0"
            >
              <span className="shrink-0 text-muted-foreground">{entry.at}</span>
              <span
                className={cn(
                  "w-12 shrink-0 font-medium uppercase",
                  levelStyles[entry.level as LogLevel]
                )}
              >
                {entry.level}
              </span>
              <span className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground">
                {entry.source}
              </span>
              <span className="min-w-0 flex-1 break-words">{entry.message}</span>
            </div>
          ))}
        </div>
      ) : (
        <EmptyState
          icon={<ScrollTextIcon className="size-6" />}
          title="No log entries"
          description={
            logs.entries.length === 0
              ? "Nothing has been written yet."
              : "No entries match this filter."
          }
        />
      )}
    </div>
  )
}
