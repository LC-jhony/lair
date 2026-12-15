import { useEffect, useState } from "react"
import {
  AlertTriangleIcon,
  DownloadIcon,
  FileCogIcon,
  FolderOpenIcon,
  MoreVerticalIcon,
  RefreshCwIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Progress } from "@/components/ui/progress"
import {
  useRuntimeIni,
  useRuntimeManager,
  type RuntimeRow as RuntimeRowData,
} from "@/hooks/use-runtime-manager"
import { useDaemon } from "@/hooks/use-server"
import { openRuntimeIni, revealRuntimeIni } from "@/lib/lair/api"
import { useT } from "@/lib/i18n"
import type { RuntimeKind } from "@/lib/lair/types"

import {
  DaemonOffline,
  EmptyState,
  FieldRow,
  PanelHeader,
  SettingsSection,
  StatusDot,
} from "../components/settings-primitives"

function formatSize(bytes?: number) {
  if (!bytes) {
    return null
  }

  const megabytes = bytes / 1024 / 1024

  return megabytes >= 1024
    ? `${(megabytes / 1024).toFixed(1)} GB`
    : `${Math.round(megabytes)} MB`
}

function formatDate(value?: string) {
  if (!value) {
    return null
  }

  const date = new Date(value)

  return Number.isNaN(date.getTime()) ? null : date.toLocaleDateString()
}

function errorText(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

async function openIni(
  kind: RuntimeKind,
  version: string,
  action: "file" | "folder",
  onError: (cause: unknown) => void
) {
  try {
    if (action === "file") {
      await openRuntimeIni(kind, version)
    } else {
      await revealRuntimeIni(kind, version)
    }
  } catch (cause) {
    onError(cause)
  }
}

function RuntimeRow({
  kind,
  row,
  manager,
}: {
  kind: RuntimeKind
  row: RuntimeRowData
  manager: ReturnType<typeof useRuntimeManager>
}) {
  const t = useT()
  const [menuOpen, setMenuOpen] = useState(false)
  const busy = manager.busy === row.version
  const progress =
    manager.progress?.version === row.version ? manager.progress : null
  const size = formatSize(row.size)
  const published = formatDate(row.published)
  const percent =
    progress && progress.total > 0
      ? Math.round((progress.downloaded / progress.total) * 100)
      : 0

  return (
    <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
      <div
        className="py-2.5 first:pt-0 last:pb-0"
        onContextMenu={(event) => {
          if (!row.installed) {
            return
          }

          event.preventDefault()
          setMenuOpen(true)
        }}
      >
        <div className="flex flex-wrap items-center gap-2">
          <StatusDot tone={row.installed ? "success" : "muted"} />
          <span className="font-mono text-sm">{row.version}</span>
          {row.isDefault ? (
            <Badge variant="secondary">{t("runtime.default_badge")}</Badge>
          ) : null}
          {row.lts ? <Badge variant="outline">LTS</Badge> : null}
          {row.prerelease ? <Badge variant="outline">pre-release</Badge> : null}
          {row.build && row.build > 1 ? (
            <Badge variant="outline">build {row.build}</Badge>
          ) : null}
          {row.yanked ? (
            <Badge variant="destructive">
              {t("runtime.yanked", { reason: row.yanked })}
            </Badge>
          ) : null}
          {size || published ? (
            <span className="font-mono text-[11px] text-muted-foreground">
              {[size, published].filter(Boolean).join(" · ")}
            </span>
          ) : null}
          <div className="ml-auto flex items-center gap-1.5">
            {row.installed ? (
              <>
                {row.latest ? (
                  <Button
                    size="sm"
                    variant="warning"
                    disabled={busy}
                    aria-label={`${t("runtime.update")} ${row.version} → ${row.latest}`}
                    onClick={() =>
                      void manager.update(row.version, row.latest!)
                    }
                  >
                    <RefreshCwIcon />
                    {t("runtime.update")}
                  </Button>
                ) : null}
                {!row.isDefault ? (
                  <Button
                    size="sm"
                    variant="info"
                    disabled={busy}
                    onClick={() => void manager.makeDefault(row.version)}
                  >
                    {t("runtime.make_default")}
                  </Button>
                ) : null}
                <Button
                  size="icon-sm"
                  variant="destructive"
                  aria-label={`${t("runtime.uninstall")} ${row.version}`}
                  disabled={busy}
                  onClick={() => void manager.uninstall(row.version)}
                >
                  <Trash2Icon />
                </Button>
                <DropdownMenuTrigger className="inline-flex size-7 items-center justify-center rounded-md text-muted-foreground outline-hidden transition-colors hover:bg-accent hover:text-accent-foreground">
                  <MoreVerticalIcon className="size-4" />
                </DropdownMenuTrigger>
              </>
            ) : (
              <Button
                size="sm"
                variant="success"
                disabled={busy || Boolean(row.yanked)}
                onClick={() => void manager.install(row.version)}
              >
                <DownloadIcon />
                {busy ? t("runtime.installing") : t("runtime.install")}
              </Button>
            )}
          </div>
        </div>
        {progress ? (
          <div className="mt-2 flex items-center gap-2">
            <Progress value={percent} className="flex-1" />
            <span className="w-10 text-right font-mono text-[11px] text-muted-foreground">
              {percent}%
            </span>
          </div>
        ) : null}
      </div>
      <DropdownMenuContent align="end" className="w-52">
        <DropdownMenuItem
          onClick={() =>
            void openIni(kind, row.version, "file", (cause) =>
              toast.error(t("runtime.open_ini_failed"), {
                description: errorText(cause),
              })
            )
          }
        >
          <FileCogIcon />
          {t("runtime.open_ini")}
        </DropdownMenuItem>
        <DropdownMenuItem
          onClick={() =>
            void openIni(kind, row.version, "folder", (cause) =>
              toast.error(t("runtime.open_ini_failed"), {
                description: errorText(cause),
              })
            )
          }
        >
          <FolderOpenIcon />
          {t("runtime.open_ini_folder")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function IniEditor({
  primary,
  mirror,
}: {
  primary: { kind: RuntimeKind; version: string | null }
  mirror: { kind: RuntimeKind; version: string | null }
}) {
  const t = useT()
  const main = useRuntimeIni(primary.kind, primary.version)
  const extra = useRuntimeIni(mirror.kind, mirror.version)
  const ini = main.ini
  const error = main.error ?? extra.error
  const [memory, setMemory] = useState("")
  const [execution, setExecution] = useState("")
  const [upload, setUpload] = useState("")
  const [post, setPost] = useState("")

  useEffect(() => {
    setMemory(ini?.memoryLimit ?? "")
    setExecution(ini?.maxExecutionTime ?? "")
    setUpload(ini?.uploadMaxFilesize ?? "")
    setPost(ini?.postMaxSize ?? "")
  }, [ini])

  const disabled = !primary.version

  async function saveAll() {
    await main.save(memory, execution, upload, post)

    if (mirror.version) {
      await extra.save(memory, execution, upload, post)
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0 space-y-0.5">
          <p className="truncate font-mono text-[11px] text-muted-foreground">
            {primary.version
              ? (ini?.path ?? `php.ini (${primary.version})`)
              : t("runtime.ini_missing")}
          </p>
          {mirror.version ? (
            <p className="truncate font-mono text-[11px] text-muted-foreground">
              + {mirror.kind} {mirror.version}
            </p>
          ) : null}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            size="sm"
            variant="ghost"
            disabled={disabled}
            onClick={() => void main.openFile()}
          >
            <FileCogIcon />
            php.ini
          </Button>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={t("runtime.open_ini_folder")}
            disabled={disabled}
            onClick={() => void main.openFolder()}
          >
            <FolderOpenIcon />
          </Button>
        </div>
      </div>

      {error ? <p className="text-xs text-destructive">{error}</p> : null}

      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1">
          <span className="text-xs font-medium">memory_limit</span>
          <Input
            className="font-mono"
            disabled={disabled}
            value={memory}
            placeholder="512M"
            onChange={(event) => setMemory(event.target.value)}
          />
          <span className="text-[11px] text-muted-foreground">
            {t("runtime.memory_hint")}
          </span>
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-xs font-medium">max_execution_time</span>
          <Input
            className="font-mono"
            disabled={disabled}
            inputMode="numeric"
            value={execution}
            placeholder="60"
            onChange={(event) => setExecution(event.target.value)}
          />
          <span className="text-[11px] text-muted-foreground">
            {t("runtime.execution_hint")}
          </span>
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-xs font-medium">upload_max_filesize</span>
          <Input
            className="font-mono"
            disabled={disabled}
            value={upload}
            placeholder="64M"
            onChange={(event) => setUpload(event.target.value)}
          />
          <span className="text-[11px] text-muted-foreground">
            {t("runtime.upload_hint")}
          </span>
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-xs font-medium">post_max_size</span>
          <Input
            className="font-mono"
            disabled={disabled}
            value={post}
            placeholder="64M"
            onChange={(event) => setPost(event.target.value)}
          />
          <span className="text-[11px] text-muted-foreground">
            {t("runtime.post_hint")}
          </span>
        </label>
      </div>

      <div className="flex items-center justify-end">
        <Button
          size="sm"
          variant="success"
          disabled={disabled || main.saving || extra.saving}
          onClick={() => void saveAll()}
        >
          {main.saving || extra.saving
            ? t("runtime.saving")
            : t("runtime.save")}
        </Button>
      </div>
    </div>
  )
}

function RuntimeCard({
  kind,
  title,
  description,
  manager,
}: {
  kind: RuntimeKind
  title: string
  description: string
  manager: ReturnType<typeof useRuntimeManager>
}) {
  const t = useT()
  const rows = [...manager.rows].sort(
    (a, b) => Number(b.installed) - Number(a.installed)
  )

  return (
    <SettingsSection
      title={title}
      description={description}
      action={
        <Button
          variant="info"
          size="sm"
          disabled={!manager.isLive || manager.loading}
          onClick={() => void manager.refresh()}
        >
          <RefreshCwIcon
            className={manager.loading ? "animate-spin" : undefined}
          />
          {t("runtime.refresh")}
        </Button>
      }
    >
      <div className="flex flex-col gap-4">
        {manager.error ? (
          <Alert variant="destructive">
            <AlertTriangleIcon />
            <AlertTitle>{t("runtime.manifest_failed")}</AlertTitle>
            <AlertDescription>{manager.error}</AlertDescription>
          </Alert>
        ) : null}

        <div className="divide-y">
          {rows.length > 0 ? (
            rows.map((row) => (
              <RuntimeRow
                key={row.version}
                kind={kind}
                row={row}
                manager={manager}
              />
            ))
          ) : (
            <EmptyState
              title={
                manager.loading
                  ? t("runtime.loading")
                  : t("runtime.empty_title")
              }
              description={
                manager.isLive ? t("runtime.empty_desc") : undefined
              }
            />
          )}
        </div>
      </div>
    </SettingsSection>
  )
}

function NpmSection() {
  const t = useT()
  const [npmVersion, setNpmVersion] = useState("10.9.2")

  return (
    <SettingsSection title="npm" description={t("npm.desc")}>
      <FieldRow
        label={<span className="font-mono">{npmVersion}</span>}
        description={t("npm.no_change")}
      >
        <Button
          variant="warning"
          size="sm"
          onClick={() => {
            setNpmVersion("11.3.0")
            toast.success(t("npm.updated"), {
              description: "10.9.2 → 11.3.0",
            })
          }}
        >
          <RefreshCwIcon />
          {t("npm.update")}
        </Button>
      </FieldRow>
    </SettingsSection>
  )
}

export function PhpPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const php = useRuntimeManager("php")
  const franken = useRuntimeManager("frankenphp")

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader title="PHP" description={t("runtime.php_desc")} />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader title="PHP" description={t("runtime.php_desc")} />
      <div className="grid items-start gap-6 xl:grid-cols-2">
        <RuntimeCard
          kind="php"
          title={t("runtime.php_fpm")}
          description={t("runtime.php_fpm_desc")}
          manager={php}
        />
        <RuntimeCard
          kind="frankenphp"
          title={t("runtime.frankenphp")}
          description={t("runtime.frankenphp_desc")}
          manager={franken}
        />
      </div>
      <SettingsSection
        title={t("runtime.global_limits")}
        description={t("runtime.global_limits_desc")}
      >
        <IniEditor
          primary={{ kind: "php", version: php.defaultVersion }}
          mirror={{ kind: "frankenphp", version: franken.defaultVersion }}
        />
      </SettingsSection>
    </div>
  )
}

export function NodePanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const node = useRuntimeManager("node")

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader title="Node" description={t("runtime.node_desc")} />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader title="Node" description={t("runtime.node_desc")} />
      <div className="grid items-start gap-6 xl:grid-cols-2">
        <RuntimeCard
          kind="node"
          title={t("runtime.node")}
          description={t("runtime.node_install_desc")}
          manager={node}
        />
        <NpmSection />
      </div>
    </div>
  )
}
