import { useCallback, type ReactNode } from "react"
import {
  BugIcon,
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
  SquareIcon,
} from "lucide-react"
import { toast } from "sonner"

import { StatusDot } from "@/app/settings/components/settings-primitives"
import { LairLogo } from "@/components/lair-logo"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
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
 * The top bar's status menu: what Flock shows in its tray/menu bar app at a
 * glance (services, sites, Mail/Dumps/Logs counters, Xdebug and capture
 * toggles, start/stop/restart/quit), rendered inside the Lair window.
 */
export function StatusMenu({
  onSelect,
}: {
  onSelect: (panel: PanelId) => void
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
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={t("menu.aria")}
        className="flex items-center gap-2 rounded-md px-2 py-1.5 text-xs text-muted-foreground outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring aria-expanded:bg-accent"
      >
        <StatusDot tone={daemonRunning ? "success" : "muted"} />
        <span className="hidden sm:inline">
          {daemonRunning
            ? `Lair ${versions.lair}`
            : t("menu.daemon_stopped")}
        </span>
        <ChevronDownIcon className="size-3.5" />
      </DropdownMenuTrigger>

      <DropdownMenuContent align="end" sideOffset={6} className="w-80 p-0">
        <div className="flex items-center gap-3 border-b px-3 py-2.5">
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
        </div>

        {daemonRunning ? (
          <div className="px-1.5 py-2">
            <SectionLabel>{t("services.title")}</SectionLabel>
            <ul className="space-y-1">
              {services.map((service) => (
                <li
                  key={service.id}
                  className="flex items-center gap-2 px-1.5 text-xs"
                >
                  <StatusDot
                    tone={service.status === "running" ? "success" : "muted"}
                  />
                  <span className="min-w-0 flex-1 truncate">
                    {service.name}
                  </span>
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
          </div>
        ) : null}

        <DropdownMenuSeparator />

        {daemonRunning ? (
          <>
            <div className="px-1.5 pt-1">
              <SectionLabel>{t("sites.title")}</SectionLabel>
            </div>
            {sites.length === 0 ? (
              <DropdownMenuItem disabled>{t("menu.no_sites")}</DropdownMenuItem>
            ) : (
              sites.map((site) => (
                <DropdownMenuItem
                  key={site.id}
                  onClick={() => void openExternal(`https://${site.address}`)}
                >
                  {site.address.endsWith(config.domain) ? (
                    <LockIcon />
                  ) : (
                    <GlobeIcon />
                  )}
                  <span className="truncate">{site.address}</span>
                  <span className="ml-auto font-mono text-[11px] text-muted-foreground">
                    {site.phpVersion}
                  </span>
                </DropdownMenuItem>
              ))
            )}
            <DropdownMenuItem onClick={() => onSelect("sites")}>
              <Settings2Icon />
              {t("menu.manage_sites")}
            </DropdownMenuItem>

            <DropdownMenuSeparator />
          </>
        ) : null}

        <DropdownMenuItem onClick={() => onSelect("mail")}>
          <MailIcon />
          {t("mail.title")}
          <Count value={mailCount} />
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => onSelect("dumps")}>
          <LayersIcon />
          {t("dumps.title")}
          <Count value={dumpCount} />
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => onSelect("logs")}>
          <ScrollTextIcon />
          {t("logs.title")}
        </DropdownMenuItem>

        <DropdownMenuSeparator />

        <DropdownMenuCheckboxItem
          checked={debuggerView.state.enabled}
          onCheckedChange={(checked) =>
            debuggerView.patch({ enabled: Boolean(checked) })
          }
        >
          <BugIcon />
          Xdebug
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={config.captureDumps}
          onCheckedChange={(checked) =>
            void save({ captureDumps: Boolean(checked) })
          }
        >
          <DownloadIcon />
          {t("menu.capture")}
        </DropdownMenuCheckboxItem>

        <DropdownMenuSeparator />

        <DropdownMenuItem onClick={() => onSelect("general")}>
          <Settings2Icon />
          {t("menu.settings")}
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => void restart()}>
          <RotateCwIcon />
          {t("menu.restart")}
        </DropdownMenuItem>
        {daemonRunning ? (
          <DropdownMenuItem onClick={() => setDaemonRunning(false)}>
            <SquareIcon />
            {t("menu.stop")}
          </DropdownMenuItem>
        ) : (
          <DropdownMenuItem onClick={() => setDaemonRunning(true)}>
            <PlayIcon />
            {t("common.start_lair")}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem variant="destructive" onClick={() => void quit()}>
          <PowerIcon />
          {t("menu.quit")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
