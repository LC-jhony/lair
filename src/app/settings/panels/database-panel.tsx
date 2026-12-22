import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react"
import {
  Code2Icon,
  Columns3Icon,
  CylinderIcon,
  DatabaseIcon,
  HistoryIcon,
  LeafIcon,
  NetworkIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  ServerIcon,
  SquareIcon,
  Table2Icon,
  Trash2Icon,
  type LucideIcon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { ErdDiagram } from "@/components/database/erd-diagram"
import { ResultTable } from "@/components/database/result-table"
import { SchemaDesigner } from "@/components/database/schema-designer"
import { SqlEditor, type EditorApi } from "@/components/database/sql-editor"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import {
  cancelDatabaseQuery,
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
import { useDaemon } from "@/hooks/use-server"
import { useT } from "@/lib/i18n"

import {
  DaemonOffline,
  EmptyState,
  PanelHeader,
  SettingsSection,
  StatusDot,
} from "../components/settings-primitives"

const ENGINE_ICONS: Record<string, LucideIcon> = {
  postgres: DatabaseIcon,
  mysql: CylinderIcon,
  mariadb: ServerIcon,
  mongodb: LeafIcon,
}

const HISTORY_KEY = "lair.sql.history"

function loadHistory(): string[] {
  try {
    const parsed = JSON.parse(localStorage.getItem(HISTORY_KEY) ?? "[]")
    return Array.isArray(parsed)
      ? parsed.filter((entry) => typeof entry === "string").slice(0, 30)
      : []
  } catch {
    return []
  }
}

function errorText(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

/**
 * Whether the SQL drops data (DROP, TRUNCATE, or DELETE/UPDATE without a
 * WHERE): those statements ask before running.
 */
function isDestructive(statement: string): boolean {
  const cleaned = statement
    .replace(/--.*$/gm, "")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .toUpperCase()

  return cleaned
    .split(";")
    .map((part) => part.trim())
    .filter(Boolean)
    .some(
      (part) =>
        /^(DROP|TRUNCATE)\b/.test(part) ||
        (/^(DELETE|UPDATE)\b/.test(part) && !/\bWHERE\b/.test(part))
    )
}

type Mode = "editor" | "erd" | "schema"

export function DatabasePanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const [connections, setConnections] = useState<DatabaseConnection[]>([])
  const [selected, setSelected] = useState<string | null>(null)
  const [databases, setDatabases] = useState<DatabaseInfo[]>([])
  const [database, setDatabase] = useState("")
  const [newName, setNewName] = useState("")
  const [tables, setTables] = useState<DatabaseTable[]>([])
  const [mode, setMode] = useState<Mode>("editor")
  const [sql, setSql] = useState("SELECT * FROM ")
  const [result, setResult] = useState<QueryResult | null>(null)
  const [elapsed, setElapsed] = useState<number | undefined>(undefined)
  const [history, setHistory] = useState<string[]>(loadHistory)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  // The database the confirmation dialog is about to drop.
  const [dropTarget, setDropTarget] = useState<string | null>(null)
  // The statement the confirmation dialog is about to run.
  const [pending, setPending] = useState<string | null>(null)
  const editor = useRef<EditorApi | null>(null)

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
    // The starter text follows the engine, but only while it is untouched.
    const engine = connection?.engine
    if (engine) {
      setSql((current) =>
        current === "" || current === "SELECT * FROM "
          ? engine === "mongodb"
            ? ""
            : "SELECT * FROM "
          : current
      )
    }
  }, [connection?.engine])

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

  const tokenVocabulary = useMemo(
    () => ({
      tables: new Map(
        tables.map((table) => [
          table.name.toLowerCase(),
          table.columns.map((column) => column.name),
        ])
      ),
      columns: new Set(
        tables.flatMap((table) =>
          table.columns.map((column) => column.name.toLowerCase())
        )
      ),
    }),
    [tables]
  )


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

    // Like an IDE: the selection runs when there is one.
    const statement = (editor.current?.selection() ?? "").trim() || sql

    if (!statement.trim()) {
      return
    }

    // A statement that drops data asks first.
    if (isDestructive(statement)) {
      setPending(statement)
      return
    }

    await execute(statement)
  }

  async function execute(statement: string) {
    if (!connection) {
      return
    }

    setBusy(true)
    const started = performance.now()

    try {
      setResult(await runDatabaseQuery(connection.id, database, statement))
      setElapsed(Math.round(performance.now() - started))
      setError(null)

      const next = [
        statement,
        ...history.filter((entry) => entry !== statement),
      ].slice(0, 30)
      setHistory(next)
      localStorage.setItem(HISTORY_KEY, JSON.stringify(next))
    } catch (cause) {
      setResult(null)
      setElapsed(undefined)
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

  async function addColumn(statement: string) {
    if (!connection) {
      return
    }

    setBusy(true)

    try {
      await runDatabaseQuery(connection.id, database, statement)
      toast.success(t("database.add_column_done"))
      setTables(await databaseTables(connection.id, database))
    } catch (cause) {
      toast.error(t("database.add_column_failed"), {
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

      {error ? (
        <div className="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 font-mono text-[11px] text-destructive">
          {error}
        </div>
      ) : null}

      <div className="grid items-start gap-4 xl:grid-cols-[260px_minmax(0,1fr)]">
        {/* The left stack is independent of the editor's height: a tall
            result or diagram no longer pushes these cards around. */}
        <div className="flex flex-col gap-4">
        <SettingsSection
          title={t("database.connections")}
          description={t("database.connections_desc")}
          contentClassName="p-1.5"
        >
          <div className="flex flex-col gap-0.5">
            {availableConnections.map((entry) => {
              const Icon = ENGINE_ICONS[entry.engine] ?? DatabaseIcon
              const active = entry.id === connection?.id

              return (
                <button
                  key={entry.id}
                  onClick={() => setSelected(entry.id)}
                  className={cn(
                    "group flex items-center gap-2 rounded-md px-1.5 py-1.5 text-left transition-colors",
                    active ? "bg-muted" : "hover:bg-muted/60"
                  )}
                >
                  <span
                    className={cn(
                      "flex size-7 shrink-0 items-center justify-center rounded-md border transition-colors",
                      active
                        ? "border-sky-500/40 bg-sky-500/10 text-sky-600 dark:text-sky-300"
                        : "border-transparent text-muted-foreground group-hover:border-border"
                    )}
                  >
                    <Icon className="size-3.5" />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium">
                      {entry.name}
                    </span>
                    <span className="block truncate font-mono text-[10px] text-muted-foreground">
                      {entry.host}:{entry.port}
                    </span>
                  </span>
                  <StatusDot tone={entry.running ? "success" : "muted"} />
                </button>
              )
            })}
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
                  onClick={() => setDropTarget(entry.name)}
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
        </div>

        <SettingsSection
          title={database || t("database.query")}
          description={
            connection
              ? `${connection.name} · ${connection.host}:${connection.port}`
              : undefined
          }
          action={
            <div className="flex items-center gap-1">
              {(["editor", "erd", "schema"] as const).map((entry) => (
                <Button
                  key={entry}
                  size="sm"
                  variant={mode === entry ? "outline" : "ghost"}
                  className={cn(
                    "uppercase",
                    mode === entry &&
                      (entry === "editor"
                        ? "border-sky-500/40 bg-sky-500/15 text-sky-700 hover:bg-sky-500/20 dark:text-sky-300"
                        : entry === "erd"
                          ? "border-violet-500/40 bg-violet-500/15 text-violet-700 hover:bg-violet-500/20 dark:text-violet-300"
                          : "border-emerald-500/40 bg-emerald-500/15 text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300")
                  )}
                  onClick={() => setMode(entry)}
                >
                  {entry === "editor" ? (
                    <Code2Icon />
                  ) : entry === "erd" ? (
                    <NetworkIcon />
                  ) : (
                    <Columns3Icon />
                  )}
                  {entry}
                </Button>
              ))}
              {mode === "editor" ? (
                <>
                  <DropdownMenu>
                    <DropdownMenuTrigger
                      aria-label={t("database.history")}
                      className="inline-flex size-7 shrink-0 items-center justify-center rounded-lg text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 aria-expanded:bg-muted"
                    >
                      <HistoryIcon className="size-4" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="max-h-80 w-80 overflow-y-auto">
                      {history.length === 0 ? (
                        <DropdownMenuItem disabled>
                          {t("database.history_empty")}
                        </DropdownMenuItem>
                      ) : (
                        history.map((entry) => (
                          <DropdownMenuItem
                            key={entry}
                            onClick={() => setSql(entry)}
                          >
                            <span className="truncate font-mono text-[11px]">
                              {entry.replace(/\s+/g, " ")}
                            </span>
                          </DropdownMenuItem>
                        ))
                      )}
                    </DropdownMenuContent>
                  </DropdownMenu>
                  <Button
                    size="sm"
                    variant="success"
                    disabled={busy || !connection?.running}
                    onClick={() => void run()}
                  >
                    <PlayIcon />
                    {t("database.run")}
                  </Button>
                  {busy ? (
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void cancelDatabaseQuery()}
                    >
                      <SquareIcon />
                      {t("database.cancel_query")}
                    </Button>
                  ) : null}
                </>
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
              <SqlEditor
                ref={editor}
                value={sql}
                vocabulary={tokenVocabulary}
                language={
                  connection?.engine === "mongodb" ? "shell" : "sql"
                }
                placeholder={
                  connection?.engine === "mongodb"
                    ? "db.items.find({})"
                    : "SELECT * FROM …"
                }
                onChange={setSql}
                onRun={() => void run()}
              />

              {connection?.engine === "mongodb" ? (
                <p className="text-[11px] text-muted-foreground">
                  {t("database.mongo_hint")}
                </p>
              ) : null}

              <div className="flex flex-wrap items-center gap-2 font-mono text-[10px] text-muted-foreground">
                <span className="rounded bg-muted px-1.5 py-0.5 uppercase">
                  {connection?.engine ?? "–"}
                </span>
                <span>
                  {connection ? `${connection.host}:${connection.port}` : "–"}
                </span>
                <span className="text-foreground/70">{database || "–"}</span>
                {result?.truncated ? (
                  <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-amber-600 dark:text-amber-400">
                    {t("database.truncated")}
                  </span>
                ) : null}
                {result ? (
                  <span className="ml-auto tabular-nums">
                    {t("database.rows", { count: result.rows.length })}
                    {elapsed !== undefined ? ` · ${elapsed} ms` : ""}
                  </span>
                ) : null}
              </div>

              {result ? <ResultTable result={result} elapsedMs={elapsed} /> : null}
            </div>
          ) : mode === "erd" ? (
            tables.length === 0 ? (
              <EmptyState
                icon={<Table2Icon className="size-6" />}
                title={t("database.no_tables")}
                description={t("database.no_tables_desc")}
              />
            ) : (
              <ErdDiagram tables={tables} />
            )
          ) : (
            <SchemaDesigner
              tables={tables}
              engine={connection?.engine ?? ""}
              busy={busy}
              onExecute={(statement) => void addColumn(statement)}
            />
          )}
        </SettingsSection>
      </div>

      {/* Dropping a database deletes every table in it: never on one click. */}
      <Dialog
        open={dropTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDropTarget(null)
          }
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>
              {t("database.drop_title", { name: dropTarget ?? "" })}
            </DialogTitle>
            <DialogDescription>{t("database.drop_desc")}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="ghost" onClick={() => setDropTarget(null)}>
              {t("database.cancel_action")}
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                if (dropTarget) {
                  void remove(dropTarget)
                }
                setDropTarget(null)
              }}
            >
              <Trash2Icon />
              {t("database.drop_confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      {/* A statement that drops data asks first. */}
      <Dialog
        open={pending !== null}
        onOpenChange={(open) => {
          if (!open) {
            setPending(null)
          }
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t("database.destructive_title")}</DialogTitle>
            <DialogDescription>
              {t("database.destructive_desc")}
            </DialogDescription>
          </DialogHeader>
          <pre className="max-h-40 overflow-auto rounded-md bg-muted p-2 font-mono text-xs whitespace-pre-wrap">
            {pending}
          </pre>
          <DialogFooter>
            <Button variant="ghost" onClick={() => setPending(null)}>
              {t("database.cancel_action")}
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                const statement = pending
                setPending(null)
                if (statement) {
                  void execute(statement)
                }
              }}
            >
              <PlayIcon />
              {t("database.run_anyway")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
