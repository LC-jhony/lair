import { useState } from "react"
import {
  ChevronDownIcon,
  ChevronRightIcon,
  CopyIcon,
  LayersIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { useDumpsFeed } from "@/hooks/use-local-tools"
import { useDaemon } from "@/hooks/use-server"
import { useT } from "@/lib/i18n"
import type { DumpEntryKind } from "@/lib/lair/types"

import { StatTile } from "../components/stat-tile"
import {
  DaemonOffline,
  EmptyState,
  PanelHeader,
} from "../components/settings-primitives"

type DumpFilter = "all" | DumpEntryKind

const filters: { value: DumpFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "dump", label: "dump() / dd()" },
  { value: "query", label: "SQL" },
  { value: "log", label: "Logs" },
  { value: "view", label: "Views" },
  { value: "job", label: "Jobs" },
]

const kindStyles: Record<DumpEntryKind, string> = {
  dump: "border-sky-500/25 bg-sky-500/10 text-sky-700 dark:text-sky-300",
  query:
    "border-violet-500/25 bg-violet-500/10 text-violet-700 dark:text-violet-300",
  log: "border-amber-500/25 bg-amber-500/10 text-amber-700 dark:text-amber-300",
  view: "border-emerald-500/25 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300",
  job: "border-rose-500/25 bg-rose-500/10 text-rose-700 dark:text-rose-300",
}

const methodStyles: Record<string, string> = {
  GET: "border-sky-500/25 bg-sky-500/10 text-sky-700 dark:text-sky-300",
  POST: "border-emerald-500/25 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300",
  PUT: "border-amber-500/25 bg-amber-500/10 text-amber-700 dark:text-amber-300",
  PATCH:
    "border-violet-500/25 bg-violet-500/10 text-violet-700 dark:text-violet-300",
  DELETE: "border-rose-500/25 bg-rose-500/10 text-rose-700 dark:text-rose-300",
  CLI: "border-muted-foreground/25 bg-muted text-muted-foreground",
}

export function DumpsPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const dumps = useDumpsFeed()
  const [filter, setFilter] = useState<DumpFilter>("all")
  const [query, setQuery] = useState("")
  const [expanded, setExpanded] = useState<Set<string>>(new Set())

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("dumps.title")}
          description={t("dumps.desc_offline")}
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
    .filter((request) => {
      if (request.entries.length === 0) {
        return false
      }

      const text = query.trim().toLowerCase()

      if (!text) {
        return true
      }

      return (
        request.path.toLowerCase().includes(text) ||
        request.entries.some(
          (entry) =>
            entry.label.toLowerCase().includes(text) ||
            entry.content.toLowerCase().includes(text)
        )
      )
    })

  const entryCount = dumps.requests.reduce(
    (total, request) => total + request.entries.length,
    0
  )
  const byMethod = dumps.requests.reduce<Record<string, number>>(
    (counts, request) => {
      counts[request.method] = (counts[request.method] ?? 0) + 1
      return counts
    },
    {}
  )
  const maxMethod = Math.max(1, ...Object.values(byMethod))

  function toggle(id: string) {
    setExpanded((current) => {
      const next = new Set(current)

      if (next.has(id)) {
        next.delete(id)
      } else {
        next.add(id)
      }

      return next
    })
  }

  return (
    <div className="flex flex-col gap-4">
      <PanelHeader
        title={t("dumps.title")}
        description={t("dumps.desc")}
        actions={
          <Button
            variant="destructive"
            size="sm"
            onClick={() => {
              void dumps.clear().then((ok) => {
                if (ok) {
                  toast.success(t("dumps.cleared"))
                }
              })
            }}
          >
            <Trash2Icon />
            {t("dumps.clear")}
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <StatTile label={t("dumps.requests")} value={dumps.requests.length} />
        <StatTile label={t("dumps.entries")} value={entryCount} />
        <StatTile
          label={t("dumps.latest")}
          value={dumps.requests[0]?.at?.slice(0, 19) ?? "–"}
        />
        <StatTile
          label={t("dumps.store")}
          value={dumps.isLive ? "dumps.jsonl" : "preview"}
        />
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {filters.map((item) => (
          <Button
            key={item.value}
            size="sm"
            variant={filter === item.value ? "info" : "outline"}
            onClick={() => setFilter(item.value)}
          >
            {item.value === "all"
              ? t("dumps.filter_all")
              : item.value === "log"
                ? t("dumps.filter_logs")
                : item.value === "view"
                  ? t("dumps.filter_views")
                  : item.value === "job"
                    ? t("dumps.filter_jobs")
                    : item.label}
          </Button>
        ))}
        <Input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={t("dumps.search")}
          className="ml-auto h-7 w-56 font-mono text-xs"
        />
      </div>

      <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_260px]">
        <div className="overflow-hidden rounded-xl border">
          <div className="flex items-center gap-2 border-b bg-muted/40 px-4 py-2.5">
            <span className="size-1.5 animate-pulse rounded-full bg-amber-500" />
            <span className="text-[12px] font-semibold">
              {t("dumps.feed")}
            </span>
            <span className="ml-auto font-mono text-[11px] text-muted-foreground">
              {t("dumps.events", {
                shown: visibleRequests.length,
                total: dumps.requests.length,
              })}
            </span>
          </div>

          <div className="max-h-[520px] space-y-2 overflow-y-auto p-3">
            {visibleRequests.length > 0 ? (
              visibleRequests.map((request) => (
                <div
                  key={request.id}
                  className="overflow-hidden rounded-lg border bg-muted/20"
                >
                  <div className="flex flex-wrap items-center gap-2 px-3 py-2">
                    <Badge
                      className={cn(
                        "font-mono",
                        methodStyles[request.method] ?? ""
                      )}
                    >
                      {request.method}
                    </Badge>
                    <span className="min-w-0 flex-1 truncate font-mono text-[12.5px] font-medium">
                      {request.path || "cli"}
                    </span>
                    <span className="shrink-0 font-mono text-[10.5px] text-muted-foreground">
                      {request.at?.slice(11, 19) ?? ""}
                    </span>
                  </div>
                  <div className="divide-y border-t">
                    {request.entries.map((entry) => {
                      const open = expanded.has(entry.id)

                      return (
                        <div key={entry.id}>
                          <button
                            className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-muted/40"
                            onClick={() => toggle(entry.id)}
                          >
                            {open ? (
                              <ChevronDownIcon className="size-3.5 shrink-0 text-muted-foreground" />
                            ) : (
                              <ChevronRightIcon className="size-3.5 shrink-0 text-muted-foreground" />
                            )}
                            <Badge
                              className={cn(
                                "font-mono uppercase",
                                kindStyles[entry.kind as DumpEntryKind] ?? ""
                              )}
                            >
                              {entry.kind}
                            </Badge>
                            <span className="min-w-0 flex-1 truncate text-xs font-medium">
                              {entry.label}
                            </span>
                          </button>
                          {open ? (
                            <div className="px-3 pb-3">
                              <pre className="overflow-x-auto rounded-md border bg-background p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap">
                                {entry.content}
                              </pre>
                              <div className="mt-2 flex justify-end">
                                <Button
                                  variant="ghost"
                                  size="sm"
                                  onClick={() =>
                                    void navigator.clipboard
                                      .writeText(entry.content)
                                      .then(() =>
                                        toast.success(t("dumps.payload_copied"))
                                      )
                                      .catch(() => toast.error(t("common.copy_failed")))
                                  }
                                >
                                  <CopyIcon />
                                  {t("dumps.copy_payload")}
                                </Button>
                              </div>
                            </div>
                          ) : null}
                        </div>
                      )
                    })}
                  </div>
                </div>
              ))
            ) : (
              <EmptyState
                icon={<LayersIcon className="size-6" />}
                title={t("dumps.nothing")}
                description={
                  dumps.requests.length === 0
                    ? t("dumps.nothing_desc")
                    : t("dumps.no_match")
                }
              />
            )}
          </div>
        </div>

        <div className="rounded-xl border p-4">
          <div className="mb-3 flex items-center gap-2 text-[13px] font-semibold">
            <LayersIcon className="size-4 text-muted-foreground" />
            {t("dumps.activity")}
          </div>
          <div className="mb-2 text-[10px] font-semibold tracking-wider text-muted-foreground uppercase">
            {t("dumps.by_method")}
          </div>
          {Object.keys(byMethod).length > 0 ? (
            Object.entries(byMethod).map(([method, count]) => (
              <div key={method} className="mb-2.5">
                <div className="mb-1 flex justify-between font-mono text-[11px]">
                  <span>{method}</span>
                  <span className="text-muted-foreground">{count}</span>
                </div>
                <div className="h-1.5 overflow-hidden rounded-full bg-muted">
                  <div
                    className="h-full rounded-full bg-emerald-500"
                    style={{ width: `${(count / maxMethod) * 100}%` }}
                  />
                </div>
              </div>
            ))
          ) : (
            <p className="text-xs text-muted-foreground">
              {t("dumps.no_events")}
            </p>
          )}
        </div>
      </div>
    </div>
  )
}
