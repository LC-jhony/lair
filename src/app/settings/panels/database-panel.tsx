import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react"
import {
  DatabaseIcon,
  KeyRoundIcon,
  Link2Icon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  Table2Icon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import {
  createDatabase,
  databaseTables,
  dropDatabase,
  listDatabaseConnections,
  listDatabases,
  runDatabaseQuery,
  runningInTauri,
  type DatabaseConnection,
  type DatabaseInfo,
  type DatabaseTable,
  type QueryResult,
} from "@/lib/lair/api"
import { useLair } from "@/lib/lair/store"
import { useT } from "@/lib/i18n"

import {
  DaemonOffline,
  EmptyState,
  PanelHeader,
  SettingsSection,
  StatusDot,
} from "../components/settings-primitives"

const SQL_KEYWORDS = [
  "SELECT",
  "FROM",
  "WHERE",
  "JOIN",
  "LEFT JOIN",
  "RIGHT JOIN",
  "INNER JOIN",
  "ON",
  "AND",
  "OR",
  "NOT",
  "NULL",
  "IS",
  "IN",
  "LIKE",
  "ORDER BY",
  "GROUP BY",
  "HAVING",
  "LIMIT",
  "OFFSET",
  "INSERT INTO",
  "VALUES",
  "UPDATE",
  "SET",
  "DELETE FROM",
  "CREATE TABLE",
  "ALTER TABLE",
  "DROP TABLE",
  "CREATE DATABASE",
  "DROP DATABASE",
  "CREATE INDEX",
  "PRIMARY KEY",
  "FOREIGN KEY",
  "REFERENCES",
  "DEFAULT",
  "UNIQUE",
  "ASC",
  "DESC",
  "COUNT",
  "SUM",
  "AVG",
  "MIN",
  "MAX",
  "COALESCE",
  "CAST",
  "AS",
  "EXISTS",
  "BETWEEN",
  "UNION",
  "UNION ALL",
  "DISTINCT",
  "CASE",
  "WHEN",
  "THEN",
  "ELSE",
  "END",
  "BEGIN",
  "COMMIT",
  "ROLLBACK",
]

const TABLE_HEADER = 33
const TABLE_ROW = 22

const CHIP_TONES = [
  "border-sky-500/40 text-sky-600 hover:bg-sky-500/10 dark:text-sky-300",
  "border-violet-500/40 text-violet-600 hover:bg-violet-500/10 dark:text-violet-300",
  "border-emerald-500/40 text-emerald-600 hover:bg-emerald-500/10 dark:text-emerald-300",
  "border-amber-500/40 text-amber-600 hover:bg-amber-500/10 dark:text-amber-300",
  "border-rose-500/40 text-rose-600 hover:bg-rose-500/10 dark:text-rose-300",
]

function errorText(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

function wordBefore(value: string, caret: number) {
  const match = value.slice(0, caret).match(/[A-Za-z_][A-Za-z0-9_]*$/)
  return match?.[0] ?? ""
}

type Mode = "editor" | "erd"

export function DatabasePanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useLair()
  const [connections, setConnections] = useState<DatabaseConnection[]>([])
  const [selected, setSelected] = useState<string | null>(null)
  const [databases, setDatabases] = useState<DatabaseInfo[]>([])
  const [database, setDatabase] = useState("")
  const [newName, setNewName] = useState("")
  const [tables, setTables] = useState<DatabaseTable[]>([])
  const [mode, setMode] = useState<Mode>("editor")
  const [sql, setSql] = useState("SELECT * FROM ")
  const [caret, setCaret] = useState(14)
  const [highlighted, setHighlighted] = useState(0)
  const [result, setResult] = useState<QueryResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const editor = useRef<HTMLTextAreaElement>(null)

  const connection =
    connections.find((entry) => entry.id === selected) ?? connections[0]
  // Only the database services that exist on this machine: the catalog lists
  // every supported one, but there is nothing to connect to for the rest.
  const availableConnections = connections.filter((entry) => entry.installed)

  const refreshConnections = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setConnections(await listDatabaseConnections())
      setError(null)
    } catch (cause) {
      setError(errorText(cause))
    }
  }, [])

  useEffect(() => {
    void refreshConnections()
  }, [refreshConnections])

  const refreshDatabases = useCallback(async (id: string) => {
    try {
      const list = await listDatabases(id)
      setDatabases(list)
      setDatabase((current) =>
        list.some((entry) => entry.name === current)
          ? current
          : (list[0]?.name ?? "")
      )
      setError(null)
    } catch (cause) {
      setDatabases([])
      setError(errorText(cause))
    }
  }, [])

  useEffect(() => {
    if (connection) {
      void refreshDatabases(connection.id)
    }
  }, [connection, refreshDatabases])

  useEffect(() => {
    if (!connection || !database) {
      setTables([])
      return
    }

    void (async () => {
      try {
        setTables(await databaseTables(connection.id, database))
      } catch {
        setTables([])
      }
    })()
  }, [connection, database])

  const vocabulary = useMemo(() => {
    const words = new Set<string>(SQL_KEYWORDS)

    for (const table of tables) {
      words.add(table.name)

      for (const column of table.columns) {
        words.add(column.name)
      }
    }

    return [...words]
  }, [tables])

  const word = wordBefore(sql, caret)
  const suggestions = useMemo(() => {
    if (!word) {
      return []
    }

    const lower = word.toLowerCase()

    return vocabulary
      .filter(
        (entry) =>
          entry.toLowerCase().startsWith(lower) && entry.toLowerCase() !== lower
      )
      .slice(0, 8)
  }, [vocabulary, word])

  useEffect(() => {
    setHighlighted(0)
  }, [word])

  function insert(value: string) {
    const start = caret - word.length
    const next = sql.slice(0, start) + value + sql.slice(caret)
    const position = start + value.length

    setSql(next)
    setCaret(position)

    requestAnimationFrame(() => {
      const element = editor.current

      if (element) {
        element.focus()
        element.setSelectionRange(position, position)
      }
    })
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault()
      void run()
      return
    }

    if (suggestions.length === 0) {
      return
    }

    if (event.key === "Tab") {
      event.preventDefault()
      insert(suggestions[highlighted] ?? suggestions[0])
    } else if (event.key === "ArrowDown") {
      event.preventDefault()
      setHighlighted((index) => (index + 1) % suggestions.length)
    } else if (event.key === "ArrowUp") {
      event.preventDefault()
      setHighlighted(
        (index) => (index - 1 + suggestions.length) % suggestions.length
      )
    }
  }

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("database.title")}
          description={t("database.desc")}
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  if (!runningInTauri) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("database.title")}
          description={t("database.desc")}
        />
        <EmptyState
          icon={<DatabaseIcon className="size-6" />}
          title={t("database.needs_desktop")}
          description={t("database.needs_desktop_desc")}
        />
      </div>
    )
  }

  async function run() {
    if (!connection) {
      return
    }

    setBusy(true)

    try {
      setResult(await runDatabaseQuery(connection.id, database, sql))
      setError(null)
    } catch (cause) {
      setResult(null)
      setError(errorText(cause))
    } finally {
      setBusy(false)
    }
  }

  async function create() {
    if (!newName.trim()) {
      toast.info(t("database.name_required"))
      return
    }

    if (!connection) {
      return
    }

    setBusy(true)

    try {
      await createDatabase(connection.id, newName.trim())
      toast.success(t("database.created"), { description: newName.trim() })
      setNewName("")
      await refreshDatabases(connection.id)
    } catch (cause) {
      toast.error(t("database.create_failed"), {
        description: errorText(cause),
      })
    } finally {
      setBusy(false)
    }
  }

  async function remove(name: string) {
    if (!connection) {
      return
    }

    setBusy(true)

    try {
      await dropDatabase(connection.id, name)
      toast.success(t("database.dropped", { name }))
      await refreshDatabases(connection.id)
    } catch (cause) {
      toast.error(t("database.drop_failed"), {
        description: errorText(cause),
      })
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title={t("database.title")}
        description={t("database.desc_main")}
        actions={
          <Button
            variant="info"
            size="sm"
            onClick={() => void refreshConnections()}
          >
            <RefreshCwIcon />
            {t("runtime.refresh")}
          </Button>
        }
      />

      {error ? <p className="text-xs text-destructive">{error}</p> : null}

      <div className="grid items-start gap-4 xl:grid-cols-[230px_minmax(0,1fr)]">
        <SettingsSection
          title={t("database.connections")}
          description={t("database.connections_desc")}
          contentClassName="p-1.5"
          className="order-2 xl:col-start-1 xl:row-start-2"
        >
          <div className="flex flex-col gap-0.5">
            {availableConnections.map((entry) => (
              <button
                key={entry.id}
                onClick={() => setSelected(entry.id)}
                className={cn(
                  "flex items-center gap-2 rounded-md px-2 py-1.5 text-left",
                  entry.id === connection?.id ? "bg-muted" : "hover:bg-muted/60"
                )}
              >
                <StatusDot tone={entry.running ? "success" : "muted"} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">
                    {entry.name}
                  </span>
                  <span className="block truncate font-mono text-[10px] text-muted-foreground">
                    {entry.host}:{entry.port}
                  </span>
                </span>
              </button>
            ))}
            {availableConnections.length === 0 ? (
              <p className="px-2 py-3 text-center text-xs text-muted-foreground">
                {t("database.no_services")}
              </p>
            ) : null}
          </div>
        </SettingsSection>

        <SettingsSection
          title={t("database.databases")}
          description={
            connection ? `${connection.name} · ${connection.user}` : undefined
          }
          contentClassName="p-1.5"
          className="order-1 xl:col-start-1 xl:row-start-1"
          action={
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={t("database.refresh_databases")}
              disabled={!connection}
              onClick={() => connection && void refreshDatabases(connection.id)}
            >
              <RefreshCwIcon />
            </Button>
          }
        >
          <div className="flex flex-col gap-0.5">
            {databases.map((entry) => (
              <div
                key={entry.name}
                className={cn(
                  "group flex items-center gap-1 rounded-md px-2 py-1.5",
                  entry.name === database ? "bg-muted" : "hover:bg-muted/60"
                )}
              >
                <button
                  className="min-w-0 flex-1 truncate text-left font-mono text-xs"
                  onClick={() => setDatabase(entry.name)}
                >
                  {entry.name}
                </button>
                <Button
                  size="icon-xs"
                  variant="destructive"
                  className="opacity-0 group-hover:opacity-100"
                  aria-label={t("database.drop", { name: entry.name })}
                  disabled={busy}
                  onClick={() => void remove(entry.name)}
                >
                  <Trash2Icon />
                </Button>
              </div>
            ))}
            {databases.length === 0 ? (
              <p className="px-2 py-3 text-center text-xs text-muted-foreground">
                {t("database.none")}
              </p>
            ) : null}
          </div>

          <div className="mt-2 flex items-center gap-1 border-t px-1 pt-2">
            <Input
              value={newName}
              onChange={(event) => setNewName(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  void create()
                }
              }}
              placeholder="my_database"
              className="h-7 font-mono text-xs"
            />
            <Button
              size="icon-sm"
              variant="success"
              aria-label={t("database.create")}
              disabled={busy}
              onClick={() => void create()}
            >
              <PlusIcon />
            </Button>
          </div>
          {connection && !connection.running ? (
            <p className="px-1 pt-1.5 text-[11px] text-muted-foreground">
              {t("database.service_stopped_hint")}
            </p>
          ) : null}
        </SettingsSection>

        <SettingsSection
          title={database || t("database.query")}
          description={
            connection
              ? `${connection.name} · ${connection.host}:${connection.port}`
              : undefined
          }
          className="order-3 xl:col-start-2 xl:row-span-2 xl:row-start-1"
          action={
            <div className="flex items-center gap-1">
              {(["editor", "erd"] as const).map((entry) => (
                <Button
                  key={entry}
                  size="sm"
                  variant={mode === entry ? "outline" : "ghost"}
                  className={cn(
                    "uppercase",
                    mode === entry &&
                      (entry === "editor"
                        ? "border-sky-500/40 bg-sky-500/15 text-sky-700 hover:bg-sky-500/20 dark:text-sky-300"
                        : "border-violet-500/40 bg-violet-500/15 text-violet-700 hover:bg-violet-500/20 dark:text-violet-300")
                  )}
                  onClick={() => setMode(entry)}
                >
                  {entry}
                </Button>
              ))}
              {mode === "editor" ? (
                <Button
                  size="sm"
                  variant="success"
                  disabled={busy || !connection?.running}
                  onClick={() => void run()}
                >
                  <PlayIcon />
                  {t("database.run")}
                </Button>
              ) : null}
            </div>
          }
        >
          {connection && !connection.running ? (
            <p className="mb-3 rounded-md border border-amber-500/30 bg-amber-500/5 px-2 py-1.5 text-[11px] text-amber-600 dark:text-amber-400">
              {t("database.start_service", { name: connection.name })}
            </p>
          ) : null}

          {mode === "editor" ? (
            <div className="flex flex-col gap-3">
              {tables.length > 0 ? (
                <div className="rounded-lg border bg-muted/30 p-2">
                  <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
                    <Table2Icon className="size-3.5" />
                    {t("database.tables")}
                    <span className="rounded-full bg-muted px-1.5 text-[10px] tabular-nums">
                      {tables.length}
                    </span>
                  </div>
                  <div className="flex flex-wrap gap-1">
                    {tables.map((table, index) => (
                      <button
                        key={table.name}
                        className={cn(
                          "inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 font-mono text-[10.5px] transition-colors",
                          CHIP_TONES[index % CHIP_TONES.length]
                        )}
                        onClick={() => insert(table.name)}
                      >
                        <Table2Icon className="size-2.5 opacity-70" />
                        {table.name}
                        <span className="opacity-60">{table.columns.length}</span>
                      </button>
                    ))}
                  </div>
                </div>
              ) : null}

              <Textarea
                ref={editor}
                value={sql}
                spellCheck={false}
                className="min-h-32 font-mono text-xs"
                onChange={(event) => {
                  setSql(event.target.value)
                  setCaret(event.target.selectionStart ?? 0)
                }}
                onKeyDown={onKeyDown}
                onKeyUp={(event) =>
                  setCaret(event.currentTarget.selectionStart ?? 0)
                }
                onClick={(event) =>
                  setCaret(event.currentTarget.selectionStart ?? 0)
                }
              />

              {suggestions.length > 0 ? (
                <div className="flex flex-wrap gap-1">
                  {suggestions.map((suggestion, index) => (
                    <button
                      key={suggestion}
                      className={cn(
                        "rounded-md border px-2 py-0.5 font-mono text-[11px] transition-colors hover:bg-accent",
                        index === highlighted &&
                          "border-sky-500/40 bg-sky-500/15 text-sky-700 dark:text-sky-300"
                      )}
                      onClick={() => insert(suggestion)}
                    >
                      {suggestion}
                    </button>
                  ))}
                  <span className="self-center text-[10px] text-muted-foreground">
                    {t("database.tab_complete")}
                  </span>
                </div>
              ) : null}

              {result ? <ResultTable result={result} /> : null}
            </div>
          ) : (
            <Erd tables={tables} />
          )}
        </SettingsSection>
      </div>
    </div>
  )
}

function ResultTable({ result }: { result: QueryResult }) {
  const t = useT()

  if (result.message) {
    return (
      <pre className="overflow-x-auto rounded bg-muted/50 p-2 font-mono text-[11px]">
        {result.message}
      </pre>
    )
  }

  return (
    <div className="overflow-hidden rounded-lg border">
      <div className="flex items-center gap-2 border-b bg-muted/40 px-3 py-1.5">
        <Badge variant="secondary">
          {t("database.rows", { count: result.rows.length })}
        </Badge>
        <span className="truncate font-mono text-[11px] text-muted-foreground">
          {result.columns.join(" · ")}
        </span>
      </div>
      <div className="overflow-x-auto">
        <table className="w-full text-left font-mono text-[11px]">
          <thead>
            <tr className="border-b">
              {result.columns.map((column) => (
                <th key={column} className="px-3 py-1.5 font-semibold">
                  {column}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {result.rows.map((row, index) => (
              <tr key={index} className="border-b last:border-0">
                {row.map((cell, cellIndex) => (
                  <td key={cellIndex} className="max-w-64 truncate px-3 py-1">
                    {cell}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  )
}

type Line = { id: string; x1: number; y1: number; x2: number; y2: number }

function Erd({ tables }: { tables: DatabaseTable[] }) {
  const t = useT()
  const container = useRef<HTMLDivElement>(null)
  const cards = useRef(new Map<string, HTMLDivElement>())
  const [lines, setLines] = useState<Line[]>([])

  const measure = useCallback(() => {
    const base = container.current?.getBoundingClientRect()

    if (!base) {
      return
    }

    const next: Line[] = []

    for (const table of tables) {
      const from = cards.current.get(table.name)

      if (!from) {
        continue
      }

      const fromRect = from.getBoundingClientRect()

      table.columns.forEach((column, index) => {
        if (!column.references) {
          return
        }

        const [targetName, targetColumn] = column.references.split(".")
        const target = cards.current.get(targetName)

        if (!target) {
          return
        }

        const targetTable = tables.find((entry) => entry.name === targetName)
        const targetIndex =
          targetTable?.columns.findIndex(
            (entry) => entry.name === targetColumn
          ) ?? 0
        const targetRect = target.getBoundingClientRect()
        const rightward = targetRect.left >= fromRect.left
        const x1 = (rightward ? fromRect.right : fromRect.left) - base.left
        const x2 = (rightward ? targetRect.left : targetRect.right) - base.left
        const y1 =
          fromRect.top -
          base.top +
          TABLE_HEADER +
          index * TABLE_ROW +
          TABLE_ROW / 2
        const y2 =
          targetRect.top -
          base.top +
          TABLE_HEADER +
          targetIndex * TABLE_ROW +
          TABLE_ROW / 2

        next.push({ id: `${table.name}.${column.name}`, x1, y1, x2, y2 })
      })
    }

    setLines(next)
  }, [tables])

  useLayoutEffect(() => {
    measure()
  }, [measure])

  useEffect(() => {
    window.addEventListener("resize", measure)
    return () => window.removeEventListener("resize", measure)
  }, [measure])

  if (tables.length === 0) {
    return (
      <EmptyState
        icon={<Table2Icon className="size-6" />}
        title={t("database.no_tables")}
        description={t("database.no_tables_desc")}
      />
    )
  }

  return (
    <div ref={container} className="relative">
      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
        {tables.map((table) => (
          <div
            key={table.name}
            ref={(element) => {
              if (element) {
                cards.current.set(table.name, element)
              } else {
                cards.current.delete(table.name)
              }
            }}
            className="overflow-hidden rounded-xl border bg-card shadow-sm transition-shadow hover:shadow-md"
          >
            <div className="flex items-center gap-1.5 border-b bg-muted/40 px-2.5 py-1.5">
              <Table2Icon className="size-3.5 shrink-0 text-muted-foreground" />
              <span className="truncate font-mono text-xs font-semibold">
                {table.name}
              </span>
              <Badge variant="secondary" className="ml-auto">
                {table.columns.length}
              </Badge>
            </div>
            <div>
              {table.columns.map((column) => (
                <div
                  key={column.name}
                  className="flex h-[22px] items-center gap-1.5 px-2.5 font-mono text-[11px] even:bg-muted/20 hover:bg-muted/40"
                >
                  {column.primary ? (
                    <KeyRoundIcon className="size-3 shrink-0 text-amber-500" />
                  ) : column.references ? (
                    <Link2Icon className="size-3 shrink-0 text-sky-500" />
                  ) : (
                    <span className="size-3 shrink-0" />
                  )}
                  <span className="truncate">{column.name}</span>
                  <span className="ml-auto truncate text-[10px] text-muted-foreground">
                    {column.dataType}
                  </span>
                </div>
              ))}
            </div>
          </div>
        ))}
      </div>
      <svg className="pointer-events-none absolute inset-0 h-full w-full">
        {lines.map((line) => (
          <path
            key={line.id}
            d={`M ${line.x1} ${line.y1} C ${(line.x1 + line.x2) / 2} ${line.y1}, ${(line.x1 + line.x2) / 2} ${line.y2}, ${line.x2} ${line.y2}`}
            fill="none"
            stroke="currentColor"
            strokeWidth="1.2"
            className="text-sky-500/50"
          />
        ))}
      </svg>
    </div>
  )
}
