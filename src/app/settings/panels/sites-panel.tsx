import { useEffect, useState } from "react"
import {
  GlobeIcon,
  NetworkIcon,
  PlusIcon,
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
import { useRuntimeManager } from "@/hooks/use-runtime-manager"
import { useSites } from "@/hooks/use-sites"
import { useLair } from "@/lib/lair/store"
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
  label: string
) {
  const options = rows
    .filter((row) => row.installed)
    .map((row) => ({ value: row.version, label: `${label} ${row.version}` }))

  if (current && !options.some((option) => option.value === current)) {
    options.unshift({
      value: current,
      label: `${label} ${current} (not installed)`,
    })
  }

  return options
}

export function SitesPanel() {
  const { daemonRunning, setDaemonRunning } = useLair()
  const manager = useSites()
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)
  const selected =
    manager.sites.find((site) => site.id === selectedId) ?? manager.sites[0]

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="Sites"
          description="Local sites, their domains and proxies."
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title="Sites"
        description="Local sites, their domains and proxies."
        actions={
          <Button size="sm" onClick={() => setCreating((value) => !value)}>
            <PlusIcon />
            Add site
          </Button>
        }
      />

      {manager.error ? (
        <p className="text-xs text-destructive">{manager.error}</p>
      ) : null}

      <div className="grid items-start gap-4 lg:grid-cols-[260px_minmax(0,1fr)]">
        <div className="flex flex-col gap-1 rounded-xl border p-1.5">
          {manager.sites.map((site) => (
            <button
              key={site.id}
              onClick={() => setSelectedId(site.id)}
              className={cn(
                "flex items-start gap-2 rounded-lg px-2.5 py-2 text-left transition-colors",
                site.id === selected?.id ? "bg-muted" : "hover:bg-muted/60"
              )}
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
          ))}
          {manager.sites.length === 0 ? (
            <p className="px-2 py-4 text-center text-xs text-muted-foreground">
              No sites yet.
            </p>
          ) : null}
        </div>

        <div className="flex min-w-0 flex-col gap-4">
          {creating ? (
            <CreateSiteCard
              manager={manager}
              onCreated={(id) => {
                setSelectedId(id)
                setCreating(false)
              }}
              onCancel={() => setCreating(false)}
            />
          ) : null}
          {selected ? (
            <SiteDetail key={selected.id} site={selected} manager={manager} />
          ) : !creating ? (
            <EmptyState
              icon={<GlobeIcon className="size-6" />}
              title="No site selected"
              description="Add a site or pick one from the list."
            />
          ) : null}
        </div>
      </div>
    </div>
  )
}

function CreateSiteCard({
  manager,
  onCreated,
  onCancel,
}: {
  manager: SitesManager
  onCreated: (id: string) => void
  onCancel: () => void
}) {
  const [path, setPath] = useState("")
  const [detected, setDetected] = useState<{
    framework: string
    documentRoot: string
    kind: string
    pinned: string | null
  } | null>(null)
  const [detecting, setDetecting] = useState(false)
  const [saving, setSaving] = useState(false)

  async function detect() {
    if (!path.trim()) {
      return
    }

    setDetecting(true)

    try {
      setDetected(await manager.detect(path.trim()))
    } finally {
      setDetecting(false)
    }
  }

  async function submit() {
    if (!path.trim()) {
      return
    }

    setSaving(true)

    try {
      const id = await manager.addSite(path.trim())

      if (id) {
        onCreated(id)
      }
    } finally {
      setSaving(false)
    }
  }

  return (
    <SettingsSection
      title="New site"
      description="Lair detects the framework and document root from the folder."
      action={
        <Button variant="ghost" size="icon-sm" onClick={onCancel} aria-label="Cancel">
          <XIcon />
        </Button>
      }
    >
      <div className="flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1 space-y-1.5">
          <label className="text-xs font-medium" htmlFor="site-path">
            Path
          </label>
          <Input
            id="site-path"
            value={path}
            onChange={(event) => {
              setPath(event.target.value)
              setDetected(null)
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                void detect()
              }
            }}
            placeholder="~/Sites/acme"
            className="font-mono text-xs"
          />
        </div>
        <Button
          variant="outline"
          onClick={() => void detect()}
          disabled={!path.trim() || detecting}
        >
          <ScanSearchIcon />
          {detecting ? "Detecting…" : "Detect"}
        </Button>
      </div>

      {detected ? (
        <div className="mt-3 flex flex-wrap items-center gap-2 rounded-lg border p-3 text-xs">
          <Badge variant="secondary">{detected.framework}</Badge>
          <span className="text-muted-foreground">
            document root:{" "}
            <span className="font-mono">{detected.documentRoot}</span>
          </span>
          <span className="text-muted-foreground">
            runtime: <span className="font-mono">{detected.kind}</span>
          </span>
          {detected.pinned ? (
            <span className="text-muted-foreground">
              pinned in .flockrc: <span className="font-mono">{detected.pinned}</span>
            </span>
          ) : null}
        </div>
      ) : null}

      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button onClick={() => void submit()} disabled={!path.trim() || saving}>
          <PlusIcon />
          {saving ? "Creating…" : "Create site"}
        </Button>
      </div>
    </SettingsSection>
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

function SiteDetail({
  site,
  manager,
}: {
  site: Site
  manager: SitesManager
}) {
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
    toast.success("Proxy added")
  }

  async function detectRoot() {
    const detected = await manager.detect(site.path)

    if (detected) {
      patch({
        documentRoot: detected.documentRoot,
        framework: detected.framework,
        kind: detected.kind,
      })
      toast.success("Document root detected", {
        description: `${detected.framework} → ${detected.documentRoot}`,
      })
    }
  }

  return (
    <>
      <SettingsSection
        title={site.name}
        description="Site configuration"
        action={
          <Button
            variant="destructive"
            size="sm"
            onClick={() => {
              void manager.removeSite(site.id)
              toast.success("Site removed", { description: site.name })
            }}
          >
            <Trash2Icon />
            Remove
          </Button>
        }
      >
        <div className="mb-3 flex flex-wrap items-center gap-2">
          {site.framework ? (
            <Badge variant="secondary">{site.framework}</Badge>
          ) : null}
          {site.kind ? (
            <Badge variant="outline">{site.kind}</Badge>
          ) : null}
          <span className="truncate font-mono text-[11px] text-muted-foreground">
            {site.path}
          </span>
        </div>

        <FieldList>
          <TextField
            label="Address"
            description="Primary URL served by Lair."
            value={site.address}
            mono
            onCommit={(address) => patch({ address })}
          />

          <div className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
            <div className="min-w-0 space-y-0.5">
              <span className="block text-sm font-medium">Document root</span>
              <p className="text-xs text-muted-foreground">
                Folder the web server exposes, relative to the site.
              </p>
            </div>
            <div className="flex items-center gap-1.5">
              <Input
                value={site.documentRoot}
                onChange={(event) => patch({ documentRoot: event.target.value })}
                className="w-36 font-mono text-xs"
              />
              <Button
                size="icon-sm"
                variant="outline"
                aria-label="Detect document root"
                onClick={() => void detectRoot()}
              >
                <ScanSearchIcon />
              </Button>
            </div>
          </div>

          <div className="py-3">
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
              <div>
                <p className="text-sm font-medium">Domains</p>
                <p className="text-xs text-muted-foreground">
                  Every hostname the site answers on.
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
                  variant="outline"
                  onClick={addDomain}
                  disabled={!domain.trim()}
                  aria-label="Add domain"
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
                    aria-label={`Remove ${item}`}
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
            label="PHP version"
            description="Leaves the field empty to follow Lair's default."
          >
            <SettingsSelect
              value={site.phpVersion}
              onValueChange={(value) => patch({ phpVersion: value })}
              options={runtimeOptions(php.rows, site.phpVersion, "PHP")}
            />
          </FieldRow>

          <FieldRow label="Node version">
            <SettingsSelect
              value={site.nodeVersion}
              onValueChange={(value) => patch({ nodeVersion: value })}
              options={runtimeOptions(node.rows, site.nodeVersion, "Node")}
            />
          </FieldRow>

          <FieldRow
            label="Served by"
            description="PHP-FPM runs php-fpm pools; FrankenPHP serves PHP itself."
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
            label="Status"
            description="Whether the site should be served (the Caddy layer is next)."
          >
            <StatusDot
              tone={site.status === "running" ? "success" : "muted"}
            />
            <span className="text-sm">
              {site.status === "running" ? "Running" : "Stopped"}
            </span>
            <Switch
              checked={site.status === "running"}
              onCheckedChange={(checked) =>
                patch({ status: checked ? "running" : "stopped" })
              }
              aria-label={`Toggle ${site.name}`}
            />
          </FieldRow>

          <FieldRow
            label="Reverb"
            description="Run a websocket server for this site."
          >
            <Switch
              checked={site.reverb}
              onCheckedChange={(checked) => patch({ reverb: checked })}
              aria-label="Toggle Reverb"
            />
          </FieldRow>

          <FieldRow
            label="Share"
            description={
              site.share && site.shareUrl
                ? site.shareUrl
                : "Expose the site through a Cloudflare tunnel."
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
              aria-label="Toggle share"
            />
          </FieldRow>

          <FieldRow
            label="Laravel Boost"
            description="Expose Boost MCP tools to agents working on this site."
          >
            <Switch
              checked={site.laravelBoost}
              onCheckedChange={(checked) => patch({ laravelBoost: checked })}
              aria-label="Toggle Laravel Boost"
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection
        title="Proxies"
        description="Extra hostnames served from a local port or URL through Caddy's reverse_proxy, e.g. ws.acme.test → http://127.0.0.1:8080."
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
                variant="ghost"
                aria-label="Remove proxy"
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
              No proxies for this site.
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
              variant="outline"
              onClick={addProxyEntry}
              disabled={!proxyName.trim() || !proxyTarget.trim()}
            >
              <PlusIcon />
              Add proxy
            </Button>
          </div>
        </div>
      </SettingsSection>
    </>
  )
}
