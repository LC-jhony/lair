import { useCallback, useState, type ReactNode } from "react"
import {
  BugIcon,
  CheckIcon,
  ChevronDownIcon,
  DownloadIcon,
  GlobeIcon,
  LayersIcon,
  LockIcon,
  MailIcon,
  PlayIcon,
  PowerIcon,
  RotateCwIcon,
  ScrollTextIcon,
  Settings2Icon,
  Share2Icon,
  SquareIcon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { StatusDot } from "@/app/settings/components/settings-primitives"
import { LairLogo } from "@/components/lair-logo"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  useAppVersions,
  useDebugger,
  useDumpsFeed,
  useMail,
} from "@/hooks/use-local-tools"
import { useDaemon } from "@/hooks/use-server"
import { useServices } from "@/hooks/use-services"
import { useSettings } from "@/hooks/use-settings"
import { useSites } from "@/hooks/use-sites"
import { openExternal, quitApp, restartApp, runningInTauri } from "@/lib/lair/api"
import { siteUrl } from "@/lib/lair/site-url"
import { useT } from "@/lib/i18n"
import type { PanelId } from "@/lib/lair/types"

function Count({ value }: { value: number }) {
  if (value <= 0) {
    return null
  }

  return (
    <span className="ml-auto rounded-full bg-primary/10 px-1.5 text-[11px] font-medium text-primary tabular-nums">
      {value}
    </span>
  )
}

function SectionLabel({ children }: { children: ReactNode }) {
  return (
    <p className="px-1.5 pb-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
      {children}
    </p>
  )
}

/**
 * The hairline between groups, and one row of the menu: plain elements that
 * keep the dropdown's look without depending on its menu primitives.
 */
function Divider() {
  return <div className="my-1 h-px shrink-0 bg-border" />
}

function Row({
  icon,
  children,
  onClick,
  checked,
  disabled,
  destructive,
  className,
}: {
  icon: ReactNode
  children: ReactNode
  onClick?: () => void
  /** Present on toggle rows: draws the check on the right when true. */
  checked?: boolean
  disabled?: boolean
  destructive?: boolean
  className?: string
}) {
  const toggle = checked !== undefined

  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={cn(
        "relative flex w-full cursor-pointer items-center gap-1.5 rounded-md py-1 pl-1.5 text-left text-sm outline-hidden select-none",
        "hover:bg-accent focus-visible:bg-accent hover:text-accent-foreground focus-visible:text-accent-foreground",
        "disabled:pointer-events-none disabled:opacity-50",
        "[&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
        toggle ? "pr-8" : "pr-1.5",
        destructive &&
          "text-destructive hover:bg-destructive/10 focus-visible:bg-destructive/10 hover:text-destructive focus-visible:text-destructive [&_svg]:text-destructive",
        className
      )}
    >
      {icon}
      {children}
      {toggle ? (
        <CheckIcon
          className={cn(
            "absolute right-2",
            checked ? "opacity-100" : "opacity-0"
          )}
        />
      ) : null}
    </button>
  )
}

/**
 * The status menu itself: what the tray app shows at a glance (services,
 * sites, Mail/Dumps/Logs counters, Xdebug and capture toggles,
 * start/stop/restart/quit), rendered in the header's dropdown.
 */
export function StatusMenuContent({
  onSelect,
  className,
}: {
  onSelect: (panel: PanelId) => void
  className?: string
}) {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const { config, save } = useSettings()
  const { sites } = useSites()
  const { services } = useServices()
  const { inboxes } = useMail()
  const { requests } = useDumpsFeed()
  const debuggerView = useDebugger()
  const versions = useAppVersions()

  const mailCount = inboxes.reduce((count, inbox) => count + inbox.messages, 0)
  const dumpCount = requests.length

  const restart = useCallback(async () => {
    if (!runningInTauri) {
      window.location.reload()
      return
    }

    try {
      await restartApp()
    } catch (cause) {
      toast.error(t("menu.restart_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }, [t])

  const quit = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("menu.quit_desktop_only"))
      return
    }

    try {
      await quitApp()
    } catch (cause) {
      toast.error(t("menu.quit_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }, [t])

  return (
    <div className={cn("flex flex-col text-popover-foreground", className)}>
      <header className="flex items-center gap-3 border-b px-3 py-2.5">
        <LairLogo className="size-8" />
        <div className="min-w-0">
          <p className="text-sm font-semibold">Lair</p>
          <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <StatusDot tone={daemonRunning ? "success" : "muted"} />
            {daemonRunning
              ? t("menu.running_version", { version: versions.lair })
              : t("general.stopped")}
          </p>
        </div>
      </header>

      {daemonRunning ? (
        <section className="px-1.5 py-2">
          <SectionLabel>{t("services.title")}</SectionLabel>
          <ul className="space-y-0.5">
            {services.map((service) => (
              <li
                key={service.id}
                className="flex items-center gap-2 px-1.5 text-xs"
              >
                <StatusDot
                  tone={service.status === "running" ? "success" : "muted"}
                />
                <span className="min-w-0 flex-1 truncate">{service.name}</span>
                <span className="max-w-28 truncate font-mono text-[11px] text-muted-foreground">
                  {service.port ? `:${service.port}` : service.status}
                </span>
              </li>
            ))}
            {services.length === 0 ? (
              <li className="px-1.5 text-xs text-muted-foreground">
                {t("menu.no_services")}
              </li>
            ) : null}
          </ul>
        </section>
      ) : null}

      <Divider />

      {daemonRunning ? (
        <>
          <div className="px-1.5 pt-1">
            <SectionLabel>{t("sites.title")}</SectionLabel>
          </div>
          {sites.length === 0 ? (
            <Row icon={null} disabled>
              {t("menu.no_sites")}
            </Row>
          ) : (
            sites.map((site) => (
              <Row
                key={site.id}
                icon={
                  site.address.endsWith(config.domain) ? (
                    <LockIcon />
                  ) : (
                    <GlobeIcon />
                  )
                }
                onClick={() => void openExternal(siteUrl(site.address, config))}
              >
                <span className="truncate">{site.address}</span>
                <span className="ml-auto font-mono text-[11px] text-muted-foreground">
                  {site.phpVersion}
                </span>
              </Row>
            ))
          )}
          <Row icon={<Share2Icon />} onClick={() => onSelect("sites")}>
            {t("menu.manage_sites")}
          </Row>

          <Divider />
        </>
      ) : null}

      <Row icon={<MailIcon />} onClick={() => onSelect("mail")}>
        {t("mail.title")}
        <Count value={mailCount} />
      </Row>
      <Row icon={<LayersIcon />} onClick={() => onSelect("dumps")}>
        {t("dumps.title")}
        <Count value={dumpCount} />
      </Row>
      <Row icon={<ScrollTextIcon />} onClick={() => onSelect("logs")}>
        {t("logs.title")}
      </Row>

      <Divider />

      <Row
        icon={<BugIcon />}
        checked={debuggerView.state.enabled}
        onClick={() =>
          debuggerView.patch({ enabled: !debuggerView.state.enabled })
        }
      >
        Xdebug
      </Row>
      <Row
        icon={<DownloadIcon />}
        checked={config.captureDumps}
        onClick={() => void save({ captureDumps: !config.captureDumps })}
      >
        {t("menu.capture")}
      </Row>

      <Divider />

      <Row icon={<Settings2Icon />} onClick={() => onSelect("general")}>
        {t("menu.settings")}
      </Row>
      <Row icon={<RotateCwIcon />} onClick={() => void restart()}>
        {t("menu.restart")}
      </Row>
      {daemonRunning ? (
        <Row icon={<SquareIcon />} onClick={() => void setDaemonRunning(false)}>
          {t("menu.stop")}
        </Row>
      ) : (
        <Row icon={<PlayIcon />} onClick={() => void setDaemonRunning(true)}>
          {t("common.start_lair")}
        </Row>
      )}
      <Row
        icon={<PowerIcon />}
        destructive
        onClick={() => void quit()}
      >
        {t("menu.quit")}
      </Row>
    </div>
  )
}

/**
 * The header's status dropdown: the tray's menu design, inside the Lair
 * window.
 */
export function StatusMenu({
  onSelect,
}: {
  onSelect: (panel: PanelId) => void
}) {
  const t = useT()
  const { daemonRunning } = useDaemon()
  const versions = useAppVersions()
  // The rows are plain buttons, so the dropdown closes when one navigates
  // (a menu item would close itself).
  const [open, setOpen] = useState(false)

  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger
        aria-label={t("menu.aria")}
        className="flex items-center gap-2 rounded-md px-2 py-1.5 text-xs text-muted-foreground outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring aria-expanded:bg-accent"
      >
        <StatusDot tone={daemonRunning ? "success" : "muted"} />
        <span className="hidden sm:inline">
          {daemonRunning ? `Lair ${versions.lair}` : t("menu.daemon_stopped")}
        </span>
        <ChevronDownIcon className="size-3.5" />
      </DropdownMenuTrigger>

      <DropdownMenuContent align="end" sideOffset={6} className="w-80 p-0">
        <StatusMenuContent
          onSelect={(panel) => {
            setOpen(false)
            onSelect(panel)
          }}
        />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
