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
import { openRuntimeIni, revealRuntimeIni } from "@/lib/lair/api"
import { useLair } from "@/lib/lair/store"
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

async function openIni(kind: RuntimeKind, version: string, action: "file" | "folder") {
  try {
    if (action === "file") {
      await openRuntimeIni(kind, version)
    } else {
      await revealRuntimeIni(kind, version)
    }
  } catch (cause) {
    toast.error("Could not open php.ini", { description: errorText(cause) })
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
          {row.isDefault ? <Badge variant="secondary">Default</Badge> : null}
          {row.lts ? <Badge variant="outline">LTS</Badge> : null}
          {row.prerelease ? <Badge variant="outline">pre-release</Badge> : null}
          {row.build && row.build > 1 ? (
            <Badge variant="outline">build {row.build}</Badge>
          ) : null}
          {row.yanked ? (
            <Badge variant="destructive">yanked: {row.yanked}</Badge>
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
                    variant="outline"
                    disabled={busy}
                    aria-label={`Update ${row.version} to ${row.latest}`}
                    onClick={() => void manager.update(row.version, row.latest!)}
                  >
                    <RefreshCwIcon />
                    Update
                  </Button>
                ) : null}
                {!row.isDefault ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy}
                    onClick={() => void manager.makeDefault(row.version)}
                  >
                    Make default
                  </Button>
                ) : null}
                <Button
                  size="icon-sm"
                  variant="ghost"
                  aria-label={`Uninstall ${row.version}`}
                  disabled={row.isDefault || busy}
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
                variant="outline"
                disabled={busy || Boolean(row.yanked)}
                onClick={() => void manager.install(row.version)}
              >
                <DownloadIcon />
                {busy ? "Installing…" : "Install"}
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
        <DropdownMenuItem onClick={() => void openIni(kind, row.version, "file")}>
          <FileCogIcon />
          Open php.ini
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => void openIni(kind, row.version, "folder")}>
          <FolderOpenIcon />
          Open php.ini folder
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function IniEditor({
  kind,
  version,
}: {
  kind: RuntimeKind
  version: string | null
}) {
  const { ini, error, saving, save, openFile, openFolder } = useRuntimeIni(
    kind,
    version
  )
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

  const disabled = !version

  return (
    <div className="flex flex-col gap-3 border-t pt-4">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="text-sm font-medium">Global limits</div>
          <p className="truncate font-mono text-[11px] text-muted-foreground">
            {version
              ? (ini?.path ?? `php.ini of ${version}`)
              : "Install a version to configure its php.ini."}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            size="sm"
            variant="ghost"
            disabled={disabled}
            onClick={() => void openFile()}
          >
            <FileCogIcon />
            php.ini
          </Button>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label="Open php.ini folder"
            disabled={disabled}
            onClick={() => void openFolder()}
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
            Max memory per script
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
            Script timeout, in seconds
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
            Largest uploaded file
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
            Largest POST body; raised to the upload size if smaller
          </span>
        </label>
      </div>

      <div className="flex items-center justify-end">
        <Button
          size="sm"
          disabled={disabled || saving}
          onClick={() => void save(memory, execution, upload, post)}
        >
          {saving ? "Saving…" : "Save"}
        </Button>
      </div>
    </div>
  )
}

function RuntimeCard({
  kind,
  title,
  description,
  showIni = false,
}: {
  kind: RuntimeKind
  title: string
  description: string
  showIni?: boolean
}) {
  const manager = useRuntimeManager(kind)
  const rows = [...manager.rows].sort(
    (a, b) => Number(b.installed) - Number(a.installed)
  )
  const activeVersion =
    manager.defaultVersion ??
    manager.rows.find((row) => row.installed)?.version ??
    null

  return (
    <SettingsSection
      title={title}
      description={description}
      action={
        <Button
          variant="outline"
          size="sm"
          disabled={!manager.isLive || manager.loading}
          onClick={() => void manager.refresh()}
        >
          <RefreshCwIcon
            className={manager.loading ? "animate-spin" : undefined}
          />
          Refresh
        </Button>
      }
    >
      <div className="flex flex-col gap-4">
        {manager.error ? (
          <Alert variant="destructive">
            <AlertTriangleIcon />
            <AlertTitle>Could not read the package manifest</AlertTitle>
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
              title={manager.loading ? "Loading…" : "No versions in this channel"}
              description={
                manager.isLive
                  ? "Switch to beta or experimental in General → Updates to see more packages."
                  : undefined
              }
            />
          )}
        </div>

        {showIni ? <IniEditor kind={kind} version={activeVersion} /> : null}
      </div>
    </SettingsSection>
  )
}

function NpmSection() {
  const [npmVersion, setNpmVersion] = useState("10.9.2")

  return (
    <SettingsSection
      title="npm"
      description="Package manager shipped with the default Node.js version."
    >
      <FieldRow
        label={<span className="font-mono">{npmVersion}</span>}
        description="Updating npm does not change the Node.js version."
      >
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            setNpmVersion("11.3.0")
            toast.success("npm updated", { description: "10.9.2 → 11.3.0" })
          }}
        >
          <RefreshCwIcon />
          Update npm
        </Button>
      </FieldRow>
    </SettingsSection>
  )
}

export function PhpPanel() {
  const { daemonRunning, setDaemonRunning } = useLair()

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="PHP"
          description="PHP-FPM and FrankenPHP versions offered by the update channel."
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title="PHP"
        description="PHP-FPM and FrankenPHP versions offered by the update channel."
      />
      <div className="grid items-start gap-6 xl:grid-cols-2">
        <RuntimeCard
          kind="php"
          title="PHP-FPM"
          description="PHP CLI and FPM builds, installed side by side."
          showIni
        />
        <RuntimeCard
          kind="frankenphp"
          title="FrankenPHP"
          description="Application server used for sites served as FrankenPHP."
          showIni
        />
      </div>
    </div>
  )
}

export function NodePanel() {
  const { daemonRunning, setDaemonRunning } = useLair()

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="Node"
          description="Node.js versions offered by the update channel."
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title="Node"
        description="Node.js versions offered by the update channel."
      />
      <div className="grid items-start gap-6 xl:grid-cols-2">
        <RuntimeCard
          kind="node"
          title="Node.js"
          description="Installed versions are used by sites and the terminal."
        />
        <NpmSection />
      </div>
    </div>
  )
}
