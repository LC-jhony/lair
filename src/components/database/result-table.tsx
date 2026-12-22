import { useEffect, useMemo, useState } from "react"
import {
  ArrowDownIcon,
  ArrowUpIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronsLeftIcon,
  ChevronsRightIcon,
  DownloadIcon,
} from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { useT } from "@/lib/i18n"
import type { QueryResult } from "@/lib/lair/api"

const PAGE_SIZES = [10, 25, 50, 100, 200]

type Sort = { column: number; desc: boolean }

/** Numbers compare as numbers, everything else as text, empty cells last. */
function compare(a: string, b: string): number {
  if (a === b) {
    return 0
  }
  if (a === "") {
    return 1
  }
  if (b === "") {
    return -1
  }

  const numberA = Number(a)
  const numberB = Number(b)

  if (!Number.isNaN(numberA) && !Number.isNaN(numberB)) {
    return numberA - numberB
  }

  return a.localeCompare(b)
}

function csvCell(value: string): string {
  return /[",\n\r]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value
}

export function ResultTable({
  result,
  elapsedMs,
}: {
  result: QueryResult
  elapsedMs?: number
}) {
  const t = useT()
  const [page, setPage] = useState(0)
  const [pageSize, setPageSize] = useState(PAGE_SIZES[0])
  const [sort, setSort] = useState<Sort | null>(null)

  // A new result starts clean.
  useEffect(() => {
    setPage(0)
    setSort(null)
  }, [result])

  const rows = useMemo(() => {
    if (!sort) {
      return result.rows
    }

    return [...result.rows].sort((a, b) => {
      const order = compare(a[sort.column] ?? "", b[sort.column] ?? "")
      return sort.desc ? -order : order
    })
  }, [result.rows, sort])

  if (result.message) {
    return (
      <pre className="overflow-x-auto rounded-lg border bg-muted/50 p-3 font-mono text-[11px] whitespace-pre-wrap">
        {result.message}
      </pre>
    )
  }

  const total = rows.length
  const pages = Math.max(1, Math.ceil(total / pageSize))
  const current = Math.min(page, pages - 1)
  const start = current * pageSize
  const visible = rows.slice(start, start + pageSize)

  function exportCsv() {
    const lines = [
      result.columns.map(csvCell).join(","),
      ...rows.map((row) => row.map((cell) => csvCell(cell ?? "")).join(",")),
    ]
    // The BOM makes Excel read the file as UTF-8 (accents, ñ, emoji).
    const blob = new Blob(["\uFEFF" + lines.join("\n")], {
      type: "text/csv;charset=utf-8",
    })
    const url = URL.createObjectURL(blob)
    const link = document.createElement("a")
    link.href = url
    link.download = `lair-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}.csv`
    link.click()
    URL.revokeObjectURL(url)
  }

  return (
    <div className="overflow-hidden rounded-lg border">
      <div className="flex items-center gap-2 border-b bg-muted/40 px-3 py-2">
        <Badge variant="secondary">{t("database.rows", { count: total })}</Badge>
        {elapsedMs !== undefined ? (
          <Badge variant="outline" className="font-mono tabular-nums">
            {elapsedMs} ms
          </Badge>
        ) : null}
        <span className="truncate font-mono text-xs text-muted-foreground">
          {result.columns.join(" · ")}
        </span>
        <Button
          size="icon-xs"
          variant="ghost"
          className="ml-auto"
          aria-label={t("database.export_csv")}
          onClick={exportCsv}
        >
          <DownloadIcon />
        </Button>
      </div>
      <div className="overflow-x-auto">
        <table className="w-full text-left font-mono text-xs">
          <thead>
            <tr className="border-b">
              {result.columns.map((column, index) => {
                const active = sort?.column === index
                return (
                  <th key={column} className="px-3 py-2 font-semibold">
                    <button
                      className="inline-flex items-center gap-1 hover:text-foreground"
                      onClick={() =>
                        setSort((current) =>
                          current?.column === index
                            ? { column: index, desc: !current.desc }
                            : { column: index, desc: false }
                        )
                      }
                      aria-label={t("database.sort_by", { column })}
                    >
                      {column}
                      {active ? (
                        sort.desc ? (
                          <ArrowDownIcon className="size-3" />
                        ) : (
                          <ArrowUpIcon className="size-3" />
                        )
                      ) : null}
                    </button>
                  </th>
                )
              })}
            </tr>
          </thead>
          <tbody>
            {visible.map((row, index) => (
              <tr
                key={start + index}
                className="border-b last:border-0 hover:bg-muted/30"
              >
                {row.map((cell, cellIndex) => (
                  <td
                    key={cellIndex}
                    className={
                      cell !== "" && !Number.isNaN(Number(cell))
                        ? "max-w-64 truncate px-3 py-1.5 text-right tabular-nums"
                        : "max-w-64 truncate px-3 py-1.5"
                    }
                    title={cell}
                  >
                    {cell}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {total > PAGE_SIZES[0] ? (
        <div className="flex items-center gap-2 border-t bg-muted/20 px-2 py-1.5">
          <label className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
            {t("database.page_size")}
            <Select
              value={String(pageSize)}
              onValueChange={(next) => {
                setPageSize(Number(next))
                setPage(0)
              }}
            >
              <SelectTrigger
                size="sm"
                aria-label={t("database.page_size")}
                className="h-6 w-16 px-2 font-mono text-[11px]"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {PAGE_SIZES.map((size) => (
                  <SelectItem key={size} value={String(size)}>
                    {size}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </label>
          <span className="ml-2 text-[11px] text-muted-foreground tabular-nums">
            {t("database.page_range", {
              from: start + 1,
              to: Math.min(start + pageSize, total),
              total,
            })}
          </span>
          <div className="ml-auto flex items-center gap-0.5">
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={t("database.first_page")}
              disabled={current === 0}
              onClick={() => setPage(0)}
            >
              <ChevronsLeftIcon />
            </Button>
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={t("database.previous_page")}
              disabled={current === 0}
              onClick={() => setPage(current - 1)}
            >
              <ChevronLeftIcon />
            </Button>
            <span className="px-1.5 text-[11px] tabular-nums">
              {t("database.page_of", { page: current + 1, pages })}
            </span>
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={t("database.next_page")}
              disabled={current >= pages - 1}
              onClick={() => setPage(current + 1)}
            >
              <ChevronRightIcon />
            </Button>
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={t("database.last_page")}
              disabled={current >= pages - 1}
              onClick={() => setPage(pages - 1)}
            >
              <ChevronsRightIcon />
            </Button>
          </div>
        </div>
      ) : null}
    </div>
  )
}
