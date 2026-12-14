import { useMemo, useState } from "react"
import {
  ChevronRightIcon,
  Columns3Icon,
  KeyRoundIcon,
  Link2Icon,
  PlusIcon,
  Table2Icon,
} from "lucide-react"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import { useT } from "@/lib/i18n"
import type { DatabaseTable } from "@/lib/lair/api"

/** The schema of one database: each table expands to its columns, and every
 * name inserts into the editor. */
export function SchemaTree({
  tables,
  onInsert,
  mongo = false,
  bare = false,
}: {
  tables: DatabaseTable[]
  onInsert: (text: string) => void
  mongo?: boolean
  /** Without its own card and header, to live inside a settings section. */
  bare?: boolean
}) {
  const t = useT()
  const [open, setOpen] = useState<Record<string, boolean>>({})
  const sorted = useMemo(
    () => [...tables].sort((a, b) => a.name.localeCompare(b.name)),
    [tables]
  )

  const rows = sorted.map((table) => {
          const expanded = open[table.name] ?? false

          return (
            <div key={table.name}>
              <div
                className={cn(
                  "group flex items-center gap-1 px-1.5 py-0.5",
                  expanded && "bg-muted/40"
                )}
              >
                <button
                  className="flex min-w-0 flex-1 items-center gap-1.5 rounded px-1 py-0.5 text-left hover:bg-muted/60"
                  onClick={() =>
                    setOpen((all) => ({ ...all, [table.name]: !expanded }))
                  }
                  aria-expanded={expanded}
                >
                  <ChevronRightIcon
                    className={cn(
                      "size-3 shrink-0 text-muted-foreground transition-transform",
                      expanded && "rotate-90"
                    )}
                  />
                  <Table2Icon className="size-3 shrink-0 text-sky-500" />
                  <span className="truncate font-mono text-[11px] font-medium">
                    {table.name}
                  </span>
                  <span className="shrink-0 text-[10px] text-muted-foreground tabular-nums">
                    {table.columns.length}
                  </span>
                </button>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  className="opacity-0 group-hover:opacity-100"
                  aria-label={t("database.insert_table", { name: table.name })}
                  onClick={() =>
                    onInsert(mongo ? `db.${table.name}.find({})` : table.name)
                  }
                >
                  <PlusIcon />
                </Button>
              </div>
              {expanded ? (
                <div className="pb-1 pl-8">
                  {table.columns.map((column) => (
                    <button
                      key={column.name}
                      className="flex w-full items-center gap-1.5 rounded px-1.5 py-0.5 text-left font-mono text-[10.5px] hover:bg-muted/60"
                      onClick={() => onInsert(column.name)}
                      title={t("database.insert_column", { name: column.name })}
                    >
                      {column.primary ? (
                        <KeyRoundIcon className="size-2.5 shrink-0 text-amber-500" />
                      ) : column.references ? (
                        <Link2Icon className="size-2.5 shrink-0 text-sky-500" />
                      ) : (
                        <Columns3Icon className="size-2.5 shrink-0 text-muted-foreground/60" />
                      )}
                      <span className="truncate">{column.name}</span>
                      <span className="ml-auto shrink-0 truncate text-[9px] text-muted-foreground">
                        {column.dataType}
                      </span>
                    </button>
                  ))}
                </div>
              ) : null}
            </div>
          )
        })

  if (bare) {
    return <div className="max-h-56 overflow-y-auto">{rows}</div>
  }

  return (
    <div className="flex max-h-56 flex-col overflow-hidden rounded-lg border bg-muted/20">
      <div className="flex items-center gap-1.5 border-b bg-muted/40 px-2.5 py-1.5 text-[11px] font-medium text-muted-foreground">
        <Table2Icon className="size-3.5" />
        {t("database.tables")}
        <span className="rounded-full bg-muted px-1.5 text-[10px] tabular-nums">
          {tables.length}
        </span>
      </div>
      <div className="overflow-y-auto">{rows}</div>
    </div>
  )
}
