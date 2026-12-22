import { useEffect, useState } from "react"
import {
  ExternalLinkIcon,
  GlobeIcon,
  NetworkIcon,
  PlusIcon,
  RefreshCwIcon,
  ScanSearchIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import { useRuntimeManager } from "@/hooks/use-runtime-manager"
import { useDaemon, useServer } from "@/hooks/use-server"
import { useSettings } from "@/hooks/use-settings"
import { useSites } from "@/hooks/use-sites"
import { openExternal } from "@/lib/lair/api"
import { siteUrl } from "@/lib/lair/site-url"
import { useT } from "@/lib/i18n"
import type { Site } from "@/lib/lair/types"

import {
  DaemonOffline,
  EmptyState,
  FieldList,
  FieldRow,
  PanelHeader,
  SettingsSection,
  SettingsSelect,
  StatusDot,
} from "../components/settings-primitives"

type SitesManager = ReturnType<typeof useSites>

const servedByOptions = [
  { value: "FrankenPHP", label: "FrankenPHP" },
  { value: "PHP-FPM", label: "PHP-FPM" },
]

function runtimeOptions(
  rows: { version: string; installed: boolean }[],
  current: string,
  label: string,
  missing: string
) {
  const options = rows
    .filter((row) => row.installed)
    .map((row) => ({ value: row.version, label: `${label} ${row.version}` }))

  if (current && !options.some((option) => option.value === current)) {
    options.unshift({
      value: current,
      label: `${label} ${current} (${missing})`,
    })
  }

  return options
}

export function SitesPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const manager = useSites()
  const server = useServer()
  const { config } = useSettings()
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const selected =
    manager.sites.find((site) => site.id === selectedId) ?? manager.sites[0]

  function openSite(address: string) {
    if (server.status && !server.status.running) {
      toast.warning(t("server.stopped_open"))
      return
    }

    void openExternal(siteUrl(address, config))
  }

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("sites.title")}
          description={t("sites.desc")}
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title={t("sites.title")}
        description={t("sites.desc")}
        actions={
          <Button size="sm" variant="info" onClick={() => void manager.scan()}>
            <RefreshCwIcon />
            {t("sites.scan")}
          </Button>
        }
      />

      {manager.error ? (
        <p className="text-xs text-destructive">{manager.error}</p>
      ) : null}

      <div className="grid items-start gap-4 lg:grid-cols-[260px_minmax(0,1fr)]">
        <div className="flex flex-col gap-1 rounded-xl border p-1.5">
          {manager.sites.map((site) => (
            <div
              key={site.id}
              className={cn(
                "group flex items-start gap-1 rounded-lg px-2.5 py-2 transition-colors",
                site.id === selected?.id ? "bg-muted" : "hover:bg-muted/60"
              )}
            >
              <button
                onClick={() => setSelectedId(site.id)}
                className="flex min-w-0 flex-1 items-start gap-2 text-left"
              >
                <StatusDot
                  tone={site.status === "running" ? "success" : "muted"}
                  className="mt-1.5"
                />
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-1.5">
                    <span className="truncate text-sm font-medium">
                      {site.name}
                    </span>
                    {site.framework ? (
                      <Badge variant="outline" className="shrink-0 text-[10px]">
                        {site.framework}
                      </Badge>
                    ) : null}
                  </span>
                  <span className="block truncate font-mono text-[11px] text-muted-foreground">
                    {site.address}
                  </span>
                </span>
              </button>
              <Button
                size="icon-xs"
                variant="ghost"
                className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                aria-label={t("sites.open_browser_aria", {
                  address: site.address,
                })}
                onClick={() => openSite(site.address)}
              >
                <ExternalLinkIcon />
              </Button>
            </div>
          ))}
          {manager.sites.length === 0 ? (
            <p className="px-2 py-4 text-center text-xs text-muted-foreground">
              {t("sites.none")}
            </p>
          ) : null}
        </div>

        <div className="flex min-w-0 flex-col gap-4">
          {selected ? (
            <SiteDetail
              key={selected.id}
              site={selected}
              manager={manager}
              onOpen={openSite}
            />
          ) : (
            <EmptyState
              icon={<GlobeIcon className="size-6" />}
              title={t("sites.no_selected")}
              description={t("sites.no_selected_desc")}
            />
          )}
        </div>
      </div>
    </div>
  )
}

function TextField({
  label,
  description,
  value,
  mono,
  placeholder,
  onCommit,
}: {
  label: string
  description: string
  value: string
  mono?: boolean
  placeholder?: string
  onCommit: (value: string) => void
}) {
  const [draft, setDraft] = useState(value)

  useEffect(() => {
    setDraft(value)
  }, [value])

  const commit = () => {
    if (draft !== value) {
      onCommit(draft)
    }
  }

  return (
    <div className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
      <div className="min-w-0 space-y-0.5">
        <span className="block text-sm font-medium">{label}</span>
        <p className="text-xs text-muted-foreground">{description}</p>
      </div>
      <Input
        value={draft}
        placeholder={placeholder}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            commit()
          }
        }}
        className={cn("w-full sm:w-64", mono ? "font-mono text-xs" : undefined)}
      />
    </div>
  )
}

function HandlersField({
  value,
  onCommit,
}: {
  value: string
  onCommit: (value: string) => void
}) {
  const t = useT()
  const [draft, setDraft] = useState(value)

  useEffect(() => {
    setDraft(value)
  }, [value])

  return (
    <div className="py-3">
      <p className="text-sm font-medium">{t("sites.handlers")}</p>
      <p className="mb-2 text-xs text-muted-foreground">
        {t("sites.handlers_desc")}
      </p>
      <Textarea
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => {
          if (draft !== value) {
            onCommit(draft)
          }
        }}
        rows={4}
        spellCheck={false}
        placeholder={'header X-Robots-Tag noindex\nrespond "maintenance" 503'}
        className="min-h-20 font-mono text-xs"
      />
    </div>
  )
}

function SiteDetail({
  site,
  manager,
  onOpen,
}: {
  site: Site
  manager: SitesManager
  onOpen: (address: string) => void
}) {
  const t = useT()
  const php = useRuntimeManager("php")
  const node = useRuntimeManager("node")
  const [domain, setDomain] = useState("")
  const [proxyName, setProxyName] = useState("")
  const [proxyTarget, setProxyTarget] = useState("")

  const patch = (values: Partial<Site>) => {
    void manager.updateSite({ ...site, ...values })
  }

  function addDomain() {
    const value = domain.trim()

    if (!value || site.domains.includes(value)) {
      return
    }

    patch({ domains: [...site.domains, value] })
    setDomain("")
  }

  function addProxyEntry() {
    if (!proxyName.trim() || !proxyTarget.trim()) {
      return
    }

    patch({
      proxies: [
        ...site.proxies,
        {
          id: `proxy-${Date.now()}`,
          name: proxyName.trim(),
          target: proxyTarget.trim(),
        },
      ],
    })
    setProxyName("")
    setProxyTarget("")
    toast.success(t("sites.proxy_added"))
  }

  async function detectRoot() {
    const detected = await manager.detect(site.path)

    if (detected) {
      patch({
        documentRoot: detected.documentRoot,
        framework: detected.framework,
        kind: detected.kind,
      })
      toast.success(t("sites.docroot_detected"), {
        description: `${detected.framework} → ${detected.documentRoot}`,
      })
    }
  }

  return (
    <>
      <SettingsSection
        title={site.name}
        description={t("sites.config")}
        action={
          <div className="flex items-center gap-1.5">
            <Button
              variant="info"
              size="sm"
              onClick={() => onOpen(site.address)}
            >
              <ExternalLinkIcon />
              {t("sites.open_browser")}
            </Button>
            <Button
              variant="destructive"
              size="sm"
              onClick={() => {
                void manager.removeSite(site.id).then((ok) => {
                  if (ok) {
                    toast.success(t("sites.removed"), { description: site.name })
                  }
                })
              }}
            >
              <Trash2Icon />
              {t("services.remove")}
            </Button>
          </div>
        }
      >
        <div className="mb-3 flex flex-wrap items-center gap-2">
          {site.framework ? (
            <Badge variant="secondary">{site.framework}</Badge>
          ) : null}
          {site.kind ? <Badge variant="outline">{site.kind}</Badge> : null}
          <span className="truncate font-mono text-[11px] text-muted-foreground">
            {site.path}
          </span>
        </div>

        <FieldList>
          <TextField
            label={t("sites.address")}
            description={t("sites.address_desc")}
            value={site.address}
            mono
            onCommit={(address) => patch({ address })}
          />

          <div className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
            <div className="min-w-0 space-y-0.5">
              <span className="block text-sm font-medium">
                {t("sites.docroot")}
              </span>
              <p className="text-xs text-muted-foreground">
                {t("sites.docroot_desc")}
              </p>
            </div>
            <div className="flex items-center gap-1.5">
              <Input
                value={site.documentRoot}
                onChange={(event) =>
                  patch({ documentRoot: event.target.value })
                }
                className="w-36 font-mono text-xs"
              />
              <Button
                size="icon-sm"
                variant="info"
                aria-label={t("sites.detect_docroot")}
                onClick={() => void detectRoot()}
              >
                <ScanSearchIcon />
              </Button>
            </div>
          </div>

          <div className="py-3">
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
              <div>
                <p className="text-sm font-medium">{t("sites.domains")}</p>
                <p className="text-xs text-muted-foreground">
                  {t("sites.domains_desc")}
                </p>
              </div>
              <div className="flex items-center gap-1.5">
                <Input
                  value={domain}
                  onChange={(event) => setDomain(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      addDomain()
                    }
                  }}
                  placeholder="new.acme.test"
                  className="h-7 w-40 font-mono text-xs"
                />
                <Button
                  size="icon-sm"
                  variant="success"
                  onClick={addDomain}
                  disabled={!domain.trim()}
                  aria-label={t("sites.add_domain")}
                >
                  <PlusIcon />
                </Button>
              </div>
            </div>
            <div className="flex flex-wrap gap-1.5">
              {site.domains.map((item) => (
                <Badge
                  key={item}
                  variant="secondary"
                  className="gap-1 font-mono"
                >
                  {item}
                  <button
                    aria-label={t("sites.remove_domain", { domain: item })}
                    className="rounded-full transition-colors hover:text-destructive"
                    onClick={() =>
                      patch({
                        domains: site.domains.filter((entry) => entry !== item),
                      })
                    }
                  >
                    <XIcon className="size-3" />
                  </button>
                </Badge>
              ))}
            </div>
          </div>

          <FieldRow
            label={t("sites.php_version")}
            description={t("sites.php_version_desc")}
          >
            <SettingsSelect
              value={site.phpVersion}
              onValueChange={(value) => patch({ phpVersion: value })}
              options={runtimeOptions(
                php.rows,
                site.phpVersion,
                "PHP",
                t("sites.not_installed")
              )}
            />
          </FieldRow>

          <FieldRow label={t("sites.node_version")}>
            <SettingsSelect
              value={site.nodeVersion}
              onValueChange={(value) => patch({ nodeVersion: value })}
              options={runtimeOptions(
                node.rows,
                site.nodeVersion,
                "Node",
                t("sites.not_installed")
              )}
            />
          </FieldRow>

          <FieldRow
            label={t("sites.served_by")}
            description={t("sites.served_by_desc")}
          >
            <SettingsSelect
              value={site.servedBy}
              onValueChange={(value) =>
                patch({ servedBy: value as Site["servedBy"] })
              }
              options={servedByOptions}
            />
          </FieldRow>

          <FieldRow
            label={t("general.status")}
            description={t("sites.status_desc")}
          >
            <StatusDot tone={site.status === "running" ? "success" : "muted"} />
            <span className="text-sm">
              {site.status === "running"
                ? t("general.running")
                : t("general.stopped")}
            </span>
            <Switch
              checked={site.status === "running"}
              onCheckedChange={(checked) =>
                patch({ status: checked ? "running" : "stopped" })
              }
              aria-label={t("sites.toggle", { name: site.name })}
            />
          </FieldRow>

          <FieldRow label={t("sites.https")} description={t("sites.https_desc")}>
            <Switch
              checked={site.https !== false}
              onCheckedChange={(checked) => patch({ https: checked })}
              aria-label={t("sites.toggle_https")}
            />
          </FieldRow>

          <FieldRow label={t("sites.http")} description={t("sites.http_desc")}>
            <Switch
              checked={site.http !== false}
              onCheckedChange={(checked) => patch({ http: checked })}
              aria-label={t("sites.toggle_http")}
            />
          </FieldRow>

          <HandlersField
            value={site.handlers ?? ""}
            onCommit={(handlers) => patch({ handlers })}
          />

          <FieldRow
            label="Reverb"
            description={
              site.reverb && site.reverbPort
                ? `${t("sites.reverb_desc")} :${site.reverbPort}`
                : t("sites.reverb_desc")
            }
          >
            <Switch
              checked={site.reverb}
              onCheckedChange={(checked) => patch({ reverb: checked })}
              aria-label={t("sites.toggle_reverb")}
            />
          </FieldRow>

          <FieldRow
            label={t("sites.share")}
            description={
              site.share && site.shareUrl
                ? site.shareUrl
                : t("sites.share_desc")
            }
          >
            <Switch
              checked={site.share}
              onCheckedChange={(checked) =>
                patch({
                  share: checked,
                  shareUrl: checked
                    ? `https://${site.name}-lair.trycloudflare.com`
                    : undefined,
                })
              }
              aria-label={t("sites.toggle_share")}
            />
          </FieldRow>

          <FieldRow
            label={t("sites.boost")}
            description={t("sites.boost_desc")}
          >
            <Switch
              checked={site.laravelBoost}
              onCheckedChange={(checked) => patch({ laravelBoost: checked })}
              aria-label={t("sites.toggle_boost")}
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection
        title={t("sites.proxies")}
        description={t("sites.proxies_desc")}
      >
        <div className="flex flex-col gap-2">
          {site.proxies.map((proxy) => (
            <div
              key={proxy.id}
              className="flex items-center gap-2 rounded-lg border px-3 py-2"
            >
              <NetworkIcon className="size-4 shrink-0 text-muted-foreground" />
              <div className="min-w-0 flex-1">
                <p className="font-mono text-xs">{proxy.name}</p>
                <p className="truncate font-mono text-[11px] text-muted-foreground">
                  {proxy.target}
                </p>
              </div>
              <Button
                size="icon-sm"
                variant="destructive"
                aria-label={t("sites.remove_proxy")}
                onClick={() =>
                  patch({
                    proxies: site.proxies.filter(
                      (entry) => entry.id !== proxy.id
                    ),
                  })
                }
              >
                <Trash2Icon />
              </Button>
            </div>
          ))}
          {site.proxies.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {t("sites.no_proxies")}
            </p>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Input
              value={proxyName}
              onChange={(event) => setProxyName(event.target.value)}
              placeholder="ws.acme.test"
              className="h-7 w-40 font-mono text-xs"
            />
            <Input
              value={proxyTarget}
              onChange={(event) => setProxyTarget(event.target.value)}
              placeholder="http://127.0.0.1:8080"
              className="h-7 flex-1 font-mono text-xs"
            />
            <Button
              size="sm"
              variant="success"
              onClick={addProxyEntry}
              disabled={!proxyName.trim() || !proxyTarget.trim()}
            >
              <PlusIcon />
              {t("sites.add_proxy")}
            </Button>
          </div>
        </div>
      </SettingsSection>
    </>
  )
}
