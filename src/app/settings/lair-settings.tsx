import { useEffect, useState, type CSSProperties, type ReactNode } from "react"
import { ChevronRightIcon } from "lucide-react"

import { Separator } from "@/components/ui/separator"
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
} from "@/components/ui/sidebar"
import { useLair } from "@/lib/lair/store"
import type { PanelId } from "@/lib/lair/types"

import { StatusDot } from "./components/settings-primitives"
import { PanelErrorBoundary } from "./components/panel-error-boundary"
import { AboutPanel } from "./panels/about-panel"
import { DebuggerPanel } from "./panels/debugger-panel"
import { DumpsPanel } from "./panels/dumps-panel"
import { GeneralPanel } from "./panels/general-panel"
import { LogsPanel } from "./panels/logs-panel"
import { MailPanel } from "./panels/mail-panel"
import { PhpPanel, NodePanel } from "./panels/runtimes-panel"
import { ServicesPanel } from "./panels/services-panel"
import { SitesPanel } from "./panels/sites-panel"
import { getNavItem, settingsNavItems } from "./settings-nav"
import { SettingsSidebar } from "./settings-sidebar"

const panels: Record<PanelId, () => ReactNode> = {
  general: () => <GeneralPanel />,
  sites: () => <SitesPanel />,
  php: () => <PhpPanel />,
  node: () => <NodePanel />,
  services: () => <ServicesPanel />,
  mail: () => <MailPanel />,
  dumps: () => <DumpsPanel />,
  debugger: () => <DebuggerPanel />,
  logs: () => <LogsPanel />,
  about: () => <AboutPanel />,
}

function panelFromHash(): PanelId {
  const hash = window.location.hash.replace("#", "")
  const match = settingsNavItems.find((item) => item.id === hash)
  return match?.id ?? "general"
}

export function LairSettings() {
  const [panel, setPanel] = useState<PanelId>(panelFromHash)
  const { daemonRunning, versions } = useLair()
  const item = getNavItem(panel)

  // Keep the panel in sync with the URL hash, so #php works from a link,
  // a reload, or the back/forward buttons.
  useEffect(() => {
    const sync = () => setPanel(panelFromHash())
    window.addEventListener("hashchange", sync)
    window.addEventListener("popstate", sync)
    return () => {
      window.removeEventListener("hashchange", sync)
      window.removeEventListener("popstate", sync)
    }
  }, [])

  function selectPanel(id: PanelId) {
    setPanel(id)
    if (window.location.hash !== `#${id}`) {
      window.history.pushState(null, "", `#${id}`)
    }
  }

  return (
    <SidebarProvider
      style={
        {
          "--sidebar-width": "calc(var(--spacing) * 64)",
          "--header-height": "calc(var(--spacing) * 14)",
        } as CSSProperties
      }
    >
      <SettingsSidebar active={panel} onSelect={selectPanel} />
      <SidebarInset className="min-h-0 min-w-0 overflow-hidden">
        <header className="flex h-(--header-height) shrink-0 items-center gap-2 border-b px-4">
          <SidebarTrigger className="-ml-1" />
          <Separator
            orientation="vertical"
            className="mr-1 data-[orientation=vertical]:h-4"
          />
          <div className="flex min-w-0 items-center gap-1.5 text-sm">
            <span className="text-muted-foreground">Settings</span>
            <ChevronRightIcon className="size-3.5 text-muted-foreground" />
            <span className="truncate font-medium">{item.label}</span>
          </div>
          <div className="ml-auto flex items-center gap-2 text-xs text-muted-foreground">
            <StatusDot tone={daemonRunning ? "success" : "muted"} />
            <span className="hidden sm:inline">
              {daemonRunning
                ? `Lair ${versions.daemon}`
                : "Daemon stopped"}
            </span>
          </div>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-5xl px-4 py-6 md:px-8 md:py-8">
            <PanelErrorBoundary resetKey={panel}>
              {panels[panel]()}
            </PanelErrorBoundary>
          </div>
        </div>
      </SidebarInset>
    </SidebarProvider>
  )
}
