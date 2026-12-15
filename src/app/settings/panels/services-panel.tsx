import { useCallback, useEffect, useState } from "react"
import {
  BanIcon,
  BoxIcon,
  ChevronDownIcon,
  CylinderIcon,
  DatabaseIcon,
  DownloadIcon,
  FlameIcon,
  HardDriveIcon,
  LeafIcon,
  RefreshCwIcon,
  ScanSearchIcon,
  SearchIcon,
  ServerIcon,
  Trash2Icon,
  ZapIcon,
  type LucideIcon,
} from "lucide-react"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useDaemon } from "@/hooks/use-server"
import { useServices, type ManagedService } from "@/hooks/use-services"
import { useSettings } from "@/hooks/use-settings"
import {
  installPostgresExtension,
  listPostgresExtensions,
  removePostgresExtension,
  runningInTauri,
  type PostgresExtension,
} from "@/lib/lair/api"
import { useT, type TranslationKey } from "@/lib/i18n"
import type { ServiceCategory } from "@/lib/lair/types"

import {
  DaemonOffline,
  EmptyState,
  PanelHeader,
  SettingsSection,
  SettingsSelect,
  StatusDot,
} from "../components/settings-primitives"

const CATEGORY_ORDER: ServiceCategory[] = [
  "Core",
  "Database",
  "Cache & Queue",
  "Search",
  "Storage",
  "Mail",
  "Debugging",
]

const CATEGORY_KEYS: Record<
  ServiceCategory,
  { label: TranslationKey; description: TranslationKey }
> = {
  Core: {
    label: "services.category.core",
    description: "services.category.core_desc",
  },
  Database: {
    label: "services.category.database",
    description: "services.category.database_desc",
  },
  "Cache & Queue": {
    label: "services.category.cache",
    description: "services.category.cache_desc",
  },
  Search: {
    label: "services.category.search",
    description: "services.category.search_desc",
  },
  Storage: {
    label: "services.category.storage",
    description: "services.category.storage_desc",
  },
  Mail: {
    label: "services.category.mail",
    description: "services.category.mail_desc",
  },
  Debugging: {
    label: "services.category.debugging",
    description: "services.category.debugging_desc",
  },
}

const SERVICE_ICONS: Record<string, LucideIcon> = {
  postgres: DatabaseIcon,
  mysql: CylinderIcon,
  mariadb: ServerIcon,
  mongodb: LeafIcon,
  valkey: ZapIcon,
  redis: FlameIcon,
  meilisearch: SearchIcon,
  typesense: ScanSearchIcon,
  rustfs: HardDriveIcon,
}

function formatSize(bytes?: number) {
  if (!bytes) {
    return null
  }

  const megabytes = bytes / 1024 / 1024

  return megabytes >= 1024
    ? `${(megabytes / 1024).toFixed(1)} GB`
    : `${Math.max(1, Math.round(megabytes))} MB`
}

export function ServicesPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const manager = useServices()
  const [expanded, setExpanded] = useState<string | null>(null)

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("services.title")}
          description={t("services.desc_offline")}
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title={t("services.title")}
        description={t("services.desc")}
      />

      {manager.error ? (
        <p className="text-xs text-destructive">{manager.error}</p>
      ) : null}

      {CATEGORY_ORDER.map((category) => {
        const categoryServices = manager.services.filter(
          (service) => service.category === category
        )

        if (categoryServices.length === 0) {
          return null
        }

        return (
          <SettingsSection
            key={category}
            title={t(CATEGORY_KEYS[category].label)}
            description={t(CATEGORY_KEYS[category].description)}
          >
            <div className="grid gap-3 sm:grid-cols-2">
              {categoryServices.map((service) => (
                <ServiceCard
                  key={service.id}
                  service={service}
                  manager={manager}
                  expanded={expanded === service.id}
                  onToggle={() =>
                    setExpanded(expanded === service.id ? null : service.id)
                  }
                />
              ))}
            </div>
          </SettingsSection>
        )
      })}

      {manager.services.length === 0 ? (
        <EmptyState
          title={t("services.none")}
          description={t("services.none_desc")}
        />
      ) : null}
    </div>
  )
}

function ServiceCard({
  service,
  manager,
  expanded,
  onToggle,
}: {
  service: ManagedService
  manager: ReturnType<typeof useServices>
  expanded: boolean
  onToggle: () => void
}) {
  const t = useT()
  const installed = service.status !== "not-installed"
  const running = service.status === "running"
  const busy = manager.busy === service.id
  const versions = service.versions ?? []
  // No published build for this platform (e.g. Redis on Linux): nothing to install.
  const unavailable = !installed && versions.length === 0
  const updatable =
    installed &&
    service.latestVersion &&
    service.latestVersion !== service.version
  const Icon = SERVICE_ICONS[service.id] ?? BoxIcon
  const [port, setPort] = useState(String(service.port ?? ""))
  const [picked, setPicked] = useState("")
  const chosen = versions.includes(picked) ? picked : (versions[0] ?? "")
  const versionOptions = versions.map((version) => ({
    value: version,
    label:
      version === service.version
        ? t("services.installed_suffix", { version })
        : version,
  }))
  const size = formatSize(service.size)
  const connection =
    service.connection ??
    (service.port ? `127.0.0.1:${service.port}` : undefined)

  useEffect(() => {
    setPort(String(service.port ?? ""))
  }, [service.port])

  return (
    <div className="flex flex-col overflow-hidden rounded-lg border">
      <div className="flex flex-1 flex-col gap-3 p-3">
        <div className="flex items-start gap-2.5">
          <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
            <Icon className="size-4" />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-sm font-medium">{service.name}</span>
              {installed && service.version ? (
                <Badge variant="secondary">v{service.version}</Badge>
              ) : null}
              {updatable && service.latestVersion ? (
                <Badge
                  variant="outline"
                  className="border-amber-500/40 text-amber-600 dark:text-amber-400"
                >
                  {t("services.available", {
                    version: service.latestVersion,
                  })}
                </Badge>
              ) : null}
            </div>
            <div className="mt-0.5 flex items-center gap-1.5 text-[11px] text-muted-foreground">
              <StatusDot
                tone={running ? "success" : installed ? "warning" : "muted"}
              />
              {running
                ? t("general.running")
                : installed
                  ? t("general.stopped")
                  : unavailable
                    ? t("services.unavailable")
                    : t("services.not_installed")}
            </div>
          </div>
        </div>

        <dl className="grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 font-mono text-[11px]">
          <dt className="text-muted-foreground">{t("services.port")}</dt>
          <dd>{service.port ?? "–"}</dd>
          {service.database ? (
            <>
              <dt className="text-muted-foreground">
                {t("services.database")}
              </dt>
              <dd className="truncate">{service.database}</dd>
            </>
          ) : null}
          <dt className="text-muted-foreground">{t("services.size")}</dt>
          <dd>{size ?? "–"}</dd>
          <dt className="text-muted-foreground">{t("services.connection")}</dt>
          <dd className="truncate" title={connection}>
            {connection ?? "–"}
          </dd>
        </dl>

        <div className="mt-auto flex flex-wrap items-center gap-1.5">
          {updatable ? (
            <Button
              size="sm"
              variant="warning"
              disabled={busy}
              onClick={() => void manager.install(service.id)}
            >
              <RefreshCwIcon />
              {t("runtime.update")}
            </Button>
          ) : null}
          {installed ? (
            <>
              <Switch
                checked={running}
                disabled={busy}
                onCheckedChange={() => void manager.toggleRunning(service.id)}
                aria-label={t("services.toggle", { name: service.name })}
              />
              <Button
                size="icon-sm"
                variant="destructive"
                aria-label={t("services.uninstall", { name: service.name })}
                disabled={busy}
                onClick={() => void manager.uninstall(service.id)}
              >
                <Trash2Icon />
              </Button>
            </>
          ) : unavailable ? (
            <Button size="sm" variant="outline" disabled>
              <BanIcon />
              {t("services.unavailable")}
            </Button>
          ) : (
            <Button
              size="sm"
              variant="success"
              disabled={busy}
              onClick={() => void manager.install(service.id)}
            >
              <DownloadIcon />
              {busy ? t("runtime.installing") : t("runtime.install")}
            </Button>
          )}
          <Button
            size="icon-sm"
            variant="ghost"
            className="ml-auto"
            aria-label={t("services.details", { name: service.name })}
            onClick={onToggle}
          >
            <ChevronDownIcon
              className={cn("transition-transform", expanded && "rotate-180")}
            />
          </Button>
        </div>
      </div>

      {expanded ? (
        <div className="border-t bg-muted/30 px-3 py-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <p className="text-xs font-medium">{t("services.port_title")}</p>
              <p className="text-[11px] text-muted-foreground">
                {t("services.port_desc")}
              </p>
            </div>
            <div className="flex items-center gap-1.5">
              <Input
                value={port}
                inputMode="numeric"
                onChange={(event) => setPort(event.target.value)}
                className="h-7 w-24 font-mono text-xs"
              />
              <Button
                size="sm"
                variant="success"
                disabled={busy || !/^\d+$/.test(port)}
                onClick={() => void manager.setPort(service.id, Number(port))}
              >
                {t("runtime.save")}
              </Button>
            </div>
          </div>

          {versions.length > 0 ? (
            <div className="mt-2 flex flex-wrap items-center justify-between gap-2 border-t pt-2">
              <div>
                <p className="text-xs font-medium">
                  {t("services.install_version")}
                </p>
                <p className="text-[11px] text-muted-foreground">
                  {t("services.install_version_desc")}
                </p>
              </div>
              <div className="flex items-center gap-1.5">
                <SettingsSelect
                  value={chosen}
                  onValueChange={setPicked}
                  options={versionOptions}
                  className="w-32"
                />
                <Button
                  size="sm"
                  variant="success"
                  disabled={busy || !chosen || chosen === service.version}
                  onClick={() => void manager.install(service.id, chosen)}
                >
                  <DownloadIcon />
                  {t("runtime.install")}
                </Button>
              </div>
            </div>
          ) : null}

          {service.id === "postgres" && installed ? (
            <PostgresExtensions />
          ) : null}
        </div>
      ) : null}
    </div>
  )
}

function PostgresExtensions() {
  const t = useT()
  const { config } = useSettings()
  const [extensions, setExtensions] = useState<PostgresExtension[]>([])
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<string | null>(null)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setExtensions(await listPostgresExtensions(config.updateChannel))
      setError(null)
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    }
  }, [config.updateChannel])

  useEffect(() => {
    void refresh()
  }, [refresh])

  if (!runningInTauri) {
    return null
  }

  async function act(name: string, action: "install" | "remove") {
    setBusy(name)

    try {
      if (action === "install") {
        await installPostgresExtension(name, config.updateChannel)
      } else {
        await removePostgresExtension(name)
      }
      await refresh()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setBusy(null)
    }
  }

  return (
    <div className="mt-2 border-t pt-2">
      <p className="mb-1 text-xs font-medium">
        {t("services.pg_extensions")}
      </p>
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
      <div className="divide-y">
        {extensions.map((extension) => (
          <div
            key={extension.name}
            className="flex items-center justify-between py-1.5"
          >
            <span className="font-mono text-xs">
              {extension.name}
              {extension.installed ? ` v${extension.installed}` : ""}
            </span>
            {extension.installed ? (
              <Button
                size="sm"
                variant="destructive"
                disabled={busy === extension.name}
                onClick={() => void act(extension.name, "remove")}
              >
                {t("services.remove")}
              </Button>
            ) : (
              <Button
                size="sm"
                variant="success"
                disabled={busy === extension.name || !extension.latest}
                onClick={() => void act(extension.name, "install")}
              >
                {t("runtime.install")}
              </Button>
            )}
          </div>
        ))}
      </div>
    </div>
  )
}
