import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react"
import {
  DatabaseIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  Table2Icon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { ErdDiagram } from "@/components/database/erd-diagram"
import { ResultTable } from "@/components/database/result-table"
import { SqlEditor, type EditorApi } from "@/components/database/sql-editor"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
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
  const [result, setResult] = useState<QueryResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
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
                  <div className="flex max-h-32 flex-wrap gap-1 overflow-y-auto">
                    {tables.map((table, index) => (
                      <button
                        key={table.name}
                        className={cn(
                          "inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 font-mono text-[10.5px] transition-colors",
                          CHIP_TONES[index % CHIP_TONES.length]
                        )}
                        onClick={() =>
                          editor.current?.insert(
                            connection?.engine === "mongodb"
                              ? `db.${table.name}.find({})`
                              : table.name
                          )
                        }
                      >
                        <Table2Icon className="size-2.5 opacity-70" />
                        {table.name}
                        <span className="opacity-60">{table.columns.length}</span>
                      </button>
                    ))}
                  </div>
                </div>
              ) : null}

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

              {result ? <ResultTable result={result} /> : null}
            </div>
          ) : tables.length === 0 ? (
            <EmptyState
              icon={<Table2Icon className="size-6" />}
              title={t("database.no_tables")}
              description={t("database.no_tables_desc")}
            />
          ) : (
            <ErdDiagram tables={tables} />
          )}
        </SettingsSection>
      </div>
    </div>
  )
}
