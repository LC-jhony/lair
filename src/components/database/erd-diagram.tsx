import { useMemo, useRef, useState } from "react"
import { KeyRoundIcon, Link2Icon, RotateCcwIcon, Table2Icon } from "lucide-react"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import { useT } from "@/lib/i18n"
import type { DatabaseTable } from "@/lib/lair/api"

const CARD_WIDTH = 236
const HEADER = 34
const ROW = 22
const GAP_X = 72
const GAP_Y = 20
/// A column never grows past this: a layer with many tables wraps into
/// further columns instead of one endless strip.
const MAX_COLUMN_HEIGHT = 720

type Placed = {
  table: DatabaseTable
  x: number
  y: number
  height: number
}

type Edge = {
  id: string
  path: string
  from: string
  to: string
}

type Move = { x: number; y: number }

function stackHeight(group: DatabaseTable[]): number {
  return group.reduce(
    (sum, table) => sum + HEADER + table.columns.length * ROW + GAP_Y,
    -GAP_Y
  )
}

/** Columns of tables, parents to the left of whatever references them. */
function placeTables(tables: DatabaseTable[]) {
  const known = new Set(tables.map((table) => table.name))
  const parents = new Map<string, string[]>()

  for (const table of tables) {
    const found = new Set<string>()
    for (const column of table.columns) {
      if (!column.references) {
        continue
      }
      const [parent] = column.references.split(".")
      if (parent !== table.name && known.has(parent)) {
        found.add(parent)
      }
    }
    parents.set(table.name, [...found])
  }

  const layer = new Map(tables.map((table) => [table.name, 0]))

  // A parent is always one column left of its child; a cycle stops after
  // one pass per table instead of growing forever.
  for (let pass = 0; pass < tables.length; pass++) {
    let changed = false

    for (const table of tables) {
      const next = (parents.get(table.name) ?? []).reduce(
        (max, parent) => Math.max(max, (layer.get(parent) ?? 0) + 1),
        0
      )

      if (next > (layer.get(table.name) ?? 0)) {
        layer.set(table.name, next)
        changed = true
      }
    }

    if (!changed) {
      break
    }
  }

  const byLayer = new Map<number, DatabaseTable[]>()

  for (const table of tables) {
    const index = layer.get(table.name) ?? 0
    byLayer.set(index, [...(byLayer.get(index) ?? []), table])
  }

  // Consecutive columns only, and each layer wrapped so no column is taller
  // than MAX_COLUMN_HEIGHT.
  const columns: DatabaseTable[][] = []

  for (const index of [...byLayer.keys()].sort((a, b) => a - b)) {
    const group = [...(byLayer.get(index) ?? [])].sort((a, b) =>
      a.name.localeCompare(b.name)
    )
    let current: DatabaseTable[] = []

    for (const table of group) {
      if (current.length > 0 && stackHeight([...current, table]) > MAX_COLUMN_HEIGHT) {
        columns.push(current)
        current = []
      }
      current.push(table)
    }

    if (current.length > 0) {
      columns.push(current)
    }
  }

  const heights = columns.map(stackHeight)
  const height = Math.max(0, ...heights)
  const placed: Placed[] = []

  columns.forEach((group, columnIndex) => {
    let y = Math.max(0, (height - heights[columnIndex]) / 2)

    for (const table of group) {
      placed.push({
        table,
        x: columnIndex * (CARD_WIDTH + GAP_X),
        y,
        height: HEADER + table.columns.length * ROW,
      })
      y += HEADER + table.columns.length * ROW + GAP_Y
    }
  })

  return {
    placed,
    width: Math.max(0, columns.length) * (CARD_WIDTH + GAP_X) - GAP_X,
    height,
  }
}

/** One curve per foreign key, from the child column to the parent column. */
function buildEdges(placed: Placed[]): Edge[] {
  const byName = new Map(placed.map((entry) => [entry.table.name, entry]))
  const edges: Edge[] = []

  for (const { table, x, y } of placed) {
    table.columns.forEach((column, index) => {
      if (!column.references) {
        return
      }

      const [parentName, parentColumn] = column.references.split(".")
      const parent = byName.get(parentName)

      if (!parent) {
        return
      }

      const parentIndex = Math.max(
        0,
        parent.table.columns.findIndex((entry) => entry.name === parentColumn)
      )
      const fromY = y + HEADER + index * ROW + ROW / 2
      const toY = parent.y + HEADER + parentIndex * ROW + ROW / 2
      const parentIsLeft = parent.x < x
      const x1 = parentIsLeft ? x : x + CARD_WIDTH
      const x2 = parentIsLeft ? parent.x + CARD_WIDTH : parent.x
      const curve = Math.max(40, Math.abs(x2 - x1) / 2)
      const c1 = parentIsLeft ? x1 - curve : x1 + curve
      const c2 = parentIsLeft ? x2 + curve : x2 - curve

      edges.push({
        id: `${table.name}.${column.name}`,
        path: `M ${x1} ${fromY} C ${c1} ${fromY}, ${c2} ${toY}, ${x2} ${toY}`,
        from: table.name,
        to: parentName,
      })
    })
  }

  return edges
}

/** A color per type family so the diagram reads at a glance. */
function typeTone(type: string): string {
  const name = type.toLowerCase()

  if (/int|serial|decimal|numeric|float|double|real|money|oid/.test(name)) {
    return "bg-sky-500/10 text-sky-600 dark:text-sky-300"
  }
  if (/char|text|string|uuid|enum|citext/.test(name)) {
    return "bg-emerald-500/10 text-emerald-600 dark:text-emerald-300"
  }
  if (/date|time|stamp|interval/.test(name)) {
    return "bg-amber-500/10 text-amber-600 dark:text-amber-300"
  }
  if (/bool/.test(name)) {
    return "bg-rose-500/10 text-rose-600 dark:text-rose-300"
  }
  if (/json|jsonb|array|\[\]/.test(name)) {
    return "bg-violet-500/10 text-violet-600 dark:text-violet-300"
  }
  if (/blob|bytea|binary|bit/.test(name)) {
    return "bg-orange-500/10 text-orange-600 dark:text-orange-300"
  }
  return "bg-muted text-muted-foreground"
}

export function ErdDiagram({ tables }: { tables: DatabaseTable[] }) {
  const t = useT()
  const [active, setActive] = useState<string | null>(null)
  const [moved, setMoved] = useState<Record<string, Move>>({})
  const drag = useRef<{ name: string; dx: number; dy: number } | null>(null)

  const { placed, width, height } = useMemo(() => placeTables(tables), [tables])

  const positioned = useMemo(
    () =>
      placed.map((entry) => ({
        ...entry,
        ...(moved[entry.table.name] ?? {}),
      })),
    [placed, moved]
  )

  const edges = useMemo(() => buildEdges(positioned), [positioned])

  const canvas = {
    width: Math.max(
      width,
      ...positioned.map((entry) => entry.x + CARD_WIDTH)
    ),
    height: Math.max(
      height,
      ...positioned.map((entry) => entry.y + entry.height)
    ),
  }

  const movedCount = Object.keys(moved).length

  const related = useMemo(() => {
    if (!active) {
      return new Set<string>()
    }

    const set = new Set([active])
    for (const edge of edges) {
      if (edge.from === active) {
        set.add(edge.to)
      }
      if (edge.to === active) {
        set.add(edge.from)
      }
    }
    return set
  }, [active, edges])

  return (
    <div className="flex flex-col gap-2">
      <div className="relative overflow-auto rounded-xl border bg-muted/20 p-4">
        <div
          className="relative mx-auto"
          style={{ width: canvas.width, height: canvas.height }}
        >
          <svg
            className="pointer-events-none absolute inset-0"
            width={canvas.width}
            height={canvas.height}
          >
            <defs>
              <marker
                id="erd-arrow"
                viewBox="0 0 8 8"
                refX="7"
                refY="4"
                markerWidth="7"
                markerHeight="7"
                orient="auto-start-reverse"
              >
                <path d="M 0 0 L 8 4 L 0 8 z" className="fill-sky-500/60" />
              </marker>
            </defs>
            {edges.map((edge) => {
              const lit =
                active !== null && (edge.from === active || edge.to === active)
              const dim = active !== null && !lit

              return (
                <path
                  key={edge.id}
                  d={edge.path}
                  fill="none"
                  markerEnd="url(#erd-arrow)"
                  strokeWidth={lit ? 2 : 1.2}
                  className={cn(
                    "transition-all duration-150",
                    lit
                      ? "stroke-sky-500"
                      : dim
                        ? "stroke-border/60"
                        : "stroke-sky-500/40"
                  )}
                />
              )
            })}
          </svg>

          {positioned.map(({ table, x, y }) => {
            const dim = active !== null && !related.has(table.name)

            return (
              <div
                key={table.name}
                onMouseEnter={() => {
                  if (!drag.current) {
                    setActive(table.name)
                  }
                }}
                onMouseLeave={() => setActive(null)}
                className={cn(
                  "absolute overflow-hidden rounded-xl border bg-card shadow-sm transition-all duration-150",
                  related.has(table.name) &&
                    "border-sky-500/50 shadow-md ring-2 ring-sky-500/20",
                  dim && "opacity-40"
                )}
                style={{ left: x, top: y, width: CARD_WIDTH }}
              >
                <div
                  className="flex cursor-grab touch-none items-center gap-1.5 border-b bg-gradient-to-r from-sky-500/10 via-violet-500/10 to-transparent px-2.5 py-1.5 active:cursor-grabbing"
                  onPointerDown={(event) => {
                    if (event.button !== 0) {
                      return
                    }
                    event.currentTarget.setPointerCapture(event.pointerId)
                    drag.current = {
                      name: table.name,
                      dx: event.clientX - x,
                      dy: event.clientY - y,
                    }
                  }}
                  onPointerMove={(event) => {
                    const current = drag.current
                    if (!current) {
                      return
                    }
                    setMoved((all) => ({
                      ...all,
                      [current.name]: {
                        x: Math.max(0, event.clientX - current.dx),
                        y: Math.max(0, event.clientY - current.dy),
                      },
                    }))
                  }}
                  onPointerUp={(event) => {
                    drag.current = null
                    event.currentTarget.releasePointerCapture(event.pointerId)
                  }}
                  onPointerCancel={() => {
                    drag.current = null
                  }}
                >
                  <Table2Icon className="size-3.5 shrink-0 text-sky-500" />
                  <span className="truncate font-mono text-xs font-semibold">
                    {table.name}
                  </span>
                  <span className="ml-auto rounded-full bg-muted px-1.5 text-[10px] text-muted-foreground tabular-nums">
                    {table.columns.length}
                  </span>
                </div>
                {table.columns.map((column) => (
                  <div
                    key={column.name}
                    className="flex h-[22px] items-center gap-1.5 px-2.5 font-mono text-[11px] even:bg-muted/20"
                  >
                    {column.primary ? (
                      <KeyRoundIcon className="size-3 shrink-0 text-amber-500" />
                    ) : column.references ? (
                      <Link2Icon className="size-3 shrink-0 text-sky-500" />
                    ) : (
                      <span className="size-3 shrink-0" />
                    )}
                    <span
                      className={cn(
                        "truncate",
                        column.primary && "font-semibold"
                      )}
                    >
                      {column.name}
                    </span>
                    <span
                      className={cn(
                        "ml-auto shrink-0 truncate rounded px-1 py-px text-[9px]",
                        typeTone(column.dataType)
                      )}
                    >
                      {column.dataType}
                    </span>
                  </div>
                ))}
              </div>
            )
          })}
        </div>
      </div>
      <div className="flex items-center gap-2">
        <p className="text-[11px] text-muted-foreground">
          {t("database.erd_hint")}
        </p>
        {movedCount > 0 ? (
          <Button
            size="xs"
            variant="ghost"
            className="ml-auto"
            onClick={() => setMoved({})}
          >
            <RotateCcwIcon />
            {t("database.erd_reset")}
          </Button>
        ) : null}
      </div>
    </div>
  )
}
