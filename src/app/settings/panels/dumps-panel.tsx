import { useState } from "react"
import { LayersIcon, Trash2Icon } from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { useDumpsFeed } from "@/hooks/use-local-tools"
import { useLair } from "@/lib/lair/store"
import type { DumpEntryKind, DumpRequest } from "@/lib/lair/types"

import {
  DaemonOffline,
  EmptyState,
  PanelHeader,
} from "../components/settings-primitives"

type DumpFilter = "all" | DumpEntryKind

const filters: { value: DumpFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "dump", label: "Dumps" },
  { value: "query", label: "Queries" },
  { value: "log", label: "Logs" },
  { value: "view", label: "Views" },
  { value: "job", label: "Jobs" },
]

const kindStyles: Record<DumpEntryKind, string> = {
  dump: "bg-sky-500/10 text-sky-700 dark:text-sky-300",
  query: "bg-violet-500/10 text-violet-700 dark:text-violet-300",
  log: "bg-amber-500/10 text-amber-700 dark:text-amber-300",
  view: "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300",
  job: "bg-rose-500/10 text-rose-700 dark:text-rose-300",
}

const methodStyles: Record<DumpRequest["method"], string> = {
  GET: "bg-sky-500/10 text-sky-700 dark:text-sky-300",
  POST: "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300",
  PUT: "bg-amber-500/10 text-amber-700 dark:text-amber-300",
  PATCH: "bg-violet-500/10 text-violet-700 dark:text-violet-300",
  DELETE: "bg-rose-500/10 text-rose-700 dark:text-rose-300",
}

export function DumpsPanel() {
  const { daemonRunning, setDaemonRunning } = useLair()
  const dumps = useDumpsFeed()
  const [filter, setFilter] = useState<DumpFilter>("all")

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="Dumps"
          description="Captured dump(), dd(), queries, logs, views and jobs."
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  const visibleRequests = dumps.requests
    .map((request) => ({
      ...request,
      entries:
        filter === "all"
          ? request.entries
          : request.entries.filter((entry) => entry.kind === filter),
    }))
    .filter((request) => request.entries.length > 0)

  return (
    <div className="flex flex-col gap-4">
      <PanelHeader
        title="Dumps"
        description="Captured dump(), dd(), queries, logs, views and jobs, grouped by request."
        actions={
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              void dumps.clear()
              toast.success("Dumps cleared")
            }}
          >
            <Trash2Icon />
            Clear
          </Button>
        }
      />

      <div className="flex flex-wrap gap-1.5">
        {filters.map((item) => (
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

      {visibleRequests.length > 0 ? (
        <div className="flex flex-col gap-3">
          {visibleRequests.map((request) => (
            <div
              key={request.id}
              className="overflow-hidden rounded-xl border"
            >
              <div className="flex flex-wrap items-center gap-2 border-b bg-muted/40 px-3 py-2">
                <Badge
                  className={cn(
                    "font-mono",
                    methodStyles[request.method as DumpRequest["method"]] ?? ""
                  )}
                >
                  {request.method}
                </Badge>
                <span className="min-w-0 truncate font-mono text-sm">
                  {request.path || "cli"}
                </span>
                <span className="ml-auto shrink-0 font-mono text-[11px] text-muted-foreground">
                  {request.at} · {request.durationMs ?? 0} ms
                </span>
              </div>
              <div className="divide-y">
                {request.entries.map((entry) => {
                  const extra = entry as {
                    durationMs?: number
                    file?: string
                    line?: number
                  }

                  return (
                    <div key={entry.id} className="px-3 py-2.5">
                      <div className="flex flex-wrap items-center gap-2">
                        <Badge
                          className={cn(
                            "font-mono uppercase",
                            kindStyles[entry.kind as DumpEntryKind] ?? ""
                          )}
                        >
                          {entry.kind}
                        </Badge>
                        <span className="text-xs font-medium">
                          {entry.label}
                        </span>
                        {extra.durationMs !== undefined ? (
                          <span className="font-mono text-[11px] text-muted-foreground">
                            {extra.durationMs} ms
                          </span>
                        ) : null}
                        {extra.file ? (
                          <Button
                            variant="link"
                            size="xs"
                            className="ml-auto h-auto p-0 font-mono text-[11px]"
                            onClick={() =>
                              toast.info(
                                `Opening ${extra.file}${extra.line ? `:${extra.line}` : ""}`
                              )
                            }
                          >
                            {extra.file}
                            {extra.line ? `:${extra.line}` : ""}
                          </Button>
                        ) : null}
                      </div>
                      <pre className="mt-1.5 overflow-x-auto rounded bg-muted/50 p-2 font-mono text-[11px] leading-relaxed">
                        {entry.content}
                      </pre>
                    </div>
                  )
                })}
              </div>
            </div>
          ))}
        </div>
      ) : (
        <EmptyState
          icon={<LayersIcon className="size-6" />}
          title="Nothing captured"
          description={
            dumps.requests.length === 0
              ? "Call dump() or dd() from an app to see it here."
              : "No entries match this filter."
          }
        />
      )}
    </div>
  )
}
