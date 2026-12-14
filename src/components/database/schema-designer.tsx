import { useState } from "react"
import {
  Columns3Icon,
  KeyRoundIcon,
  Link2Icon,
  PlusIcon,
  Table2Icon,
} from "lucide-react"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { useT } from "@/lib/i18n"
import type { DatabaseTable } from "@/lib/lair/api"

const TYPES: Record<string, string[]> = {
  postgres: [
    "text",
    "varchar(255)",
    "integer",
    "bigint",
    "boolean",
    "timestamp",
    "timestamptz",
    "date",
    "numeric(10,2)",
    "jsonb",
    "uuid",
  ],
  mysql: [
    "varchar(255)",
    "text",
    "int",
    "bigint",
    "tinyint(1)",
    "datetime",
    "date",
    "decimal(10,2)",
    "json",
  ],
  mariadb: [
    "varchar(255)",
    "text",
    "int",
    "bigint",
    "tinyint(1)",
    "datetime",
    "date",
    "decimal(10,2)",
    "json",
  ],
}

const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/

/** A default value as SQL: numbers, booleans and functions go raw, anything
 * else is a quoted string. */
function defaultLiteral(raw: string): string {
  const value = raw.trim()

  if (!value) {
    return ""
  }
  if (/^-?\d+(\.\d+)?$/.test(value)) {
    return ` DEFAULT ${value}`
  }
  if (/^(true|false|null)$/i.test(value)) {
    return ` DEFAULT ${value.toUpperCase()}`
  }
  if (/^(now\(\)|current_timestamp)$/i.test(value)) {
    return ` DEFAULT ${value.toUpperCase()}`
  }

  return ` DEFAULT '${value.replaceAll("'", "''")}'`
}

/** Writes the ALTER TABLE for one engine; empty when it cannot be done. */
export function addColumnSql(
  engine: string,
  table: string,
  column: string,
  type: string,
  nullable: boolean,
  defaultValue: string
): string {
  if (!NAME.test(column) || !table) {
    return ""
  }

  const suffix = `${nullable ? "" : " NOT NULL"}${defaultLiteral(defaultValue)}`

  if (engine === "postgres") {
    return `ALTER TABLE "${table}" ADD COLUMN "${column}" ${type}${suffix}`
  }
  if (engine === "mysql" || engine === "mariadb") {
    return `ALTER TABLE \`${table}\` ADD COLUMN \`${column}\` ${type}${suffix}`
  }
  return ""
}

export function SchemaDesigner({
  tables,
  engine,
  busy,
  onExecute,
}: {
  tables: DatabaseTable[]
  engine: string
  busy: boolean
  onExecute: (sql: string) => void
}) {
  const t = useT()
  const [selected, setSelected] = useState("")
  const [name, setName] = useState("")
  const [type, setType] = useState("")
  const [nullable, setNullable] = useState(true)
  const [value, setValue] = useState("")

  const table = tables.find((entry) => entry.name === selected) ?? tables[0]
  const types = TYPES[engine] ?? []
  const chosenType = types.includes(type) ? type : (types[0] ?? "")
  const sql = table
    ? addColumnSql(engine, table.name, name, chosenType, nullable, value)
    : ""
  const mongo = engine === "mongodb"

  return (
    <div className="grid gap-3 lg:grid-cols-[240px_minmax(0,1fr)]">
      <div className="flex max-h-72 flex-col overflow-hidden rounded-lg border">
        <div className="border-b bg-muted/40 px-2.5 py-1.5 text-[11px] font-medium text-muted-foreground">
          {t("database.tables")}
        </div>
        <div className="overflow-y-auto p-1">
          {tables.map((entry) => (
            <button
              key={entry.name}
              onClick={() => setSelected(entry.name)}
              className={cn(
                "flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left font-mono text-[11px]",
                entry.name === table?.name
                  ? "bg-muted"
                  : "hover:bg-muted/60"
              )}
            >
              <Table2Icon className="size-3 shrink-0 text-sky-500" />
              <span className="truncate">{entry.name}</span>
              <span className="ml-auto text-[10px] text-muted-foreground tabular-nums">
                {entry.columns.length}
              </span>
            </button>
          ))}
        </div>
      </div>

      <div className="flex min-w-0 flex-col gap-3">
        {table ? (
          <div className="overflow-hidden rounded-lg border">
            <div className="flex items-center gap-1.5 border-b bg-gradient-to-r from-sky-500/10 via-violet-500/10 to-transparent px-2.5 py-1.5">
              <Table2Icon className="size-3.5 text-sky-500" />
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
                className="flex h-[26px] items-center gap-1.5 px-2.5 font-mono text-[11px] even:bg-muted/20"
              >
                {column.primary ? (
                  <KeyRoundIcon className="size-3 shrink-0 text-amber-500" />
                ) : column.references ? (
                  <Link2Icon className="size-3 shrink-0 text-sky-500" />
                ) : (
                  <Columns3Icon className="size-3 shrink-0 text-muted-foreground/50" />
                )}
                <span className={cn("truncate", column.primary && "font-semibold")}>
                  {column.name}
                </span>
                <span className="ml-auto truncate text-[10px] text-muted-foreground">
                  {column.dataType}
                  {column.nullable ? "" : " · not null"}
                </span>
              </div>
            ))}
          </div>
        ) : null}

        {mongo ? (
          <p className="rounded-md border border-amber-500/30 bg-amber-500/5 px-2.5 py-2 text-[11px] text-amber-600 dark:text-amber-400">
            {t("database.schema_mongo")}
          </p>
        ) : (
          <>
            <div className="flex flex-wrap items-end gap-2 rounded-lg border bg-muted/20 p-2.5">
              <label className="flex flex-col gap-1 text-[10px] text-muted-foreground">
                {t("database.column_name")}
                <Input
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder="new_column"
                  className="h-7 w-36 font-mono text-xs"
                />
              </label>
              <label className="flex flex-col gap-1 text-[10px] text-muted-foreground">
                {t("database.column_type")}
                <Select
                  value={chosenType}
                  onValueChange={(next) => setType(next ?? "")}
                >
                  <SelectTrigger
                    size="sm"
                    aria-label={t("database.column_type")}
                    className="h-7 w-36 font-mono text-[11px]"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {types.map((entry) => (
                      <SelectItem key={entry} value={entry}>
                        {entry}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </label>
              <label className="flex flex-col gap-1 text-[10px] text-muted-foreground">
                {t("database.column_default")}
                <Input
                  value={value}
                  onChange={(event) => setValue(event.target.value)}
                  placeholder="NULL"
                  className="h-7 w-32 font-mono text-xs"
                />
              </label>
              <label className="flex h-7 items-center gap-1.5 text-[11px]">
                <Switch
                  checked={nullable}
                  onCheckedChange={setNullable}
                  aria-label={t("database.column_nullable")}
                />
                {t("database.column_nullable")}
              </label>
              <Button
                size="sm"
                variant="success"
                className="ml-auto"
                disabled={busy || !sql}
                onClick={() => sql && onExecute(sql)}
              >
                <PlusIcon />
                {t("database.add_column")}
              </Button>
            </div>
            <pre className="overflow-x-auto rounded-md border bg-muted/30 px-2.5 py-1.5 font-mono text-[10px] text-muted-foreground whitespace-pre-wrap">
              {sql || t("database.add_column_preview")}
            </pre>
          </>
        )}
      </div>
    </div>
  )
}
