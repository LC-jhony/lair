import { LairLogo } from "@/components/lair-logo"
import { Switch } from "@/components/ui/switch"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  useSidebar,
} from "@/components/ui/sidebar"
import { useLair } from "@/lib/lair/store"
import type { PanelId } from "@/lib/lair/types"

import { settingsNav } from "./settings-nav"

export function SettingsSidebar({
  active,
  onSelect,
}: {
  active: PanelId
  onSelect: (id: PanelId) => void
}) {
  const { daemonRunning, setDaemonRunning, versions } = useLair()
  const { setOpenMobile } = useSidebar()

  return (
    <Sidebar variant="inset" collapsible="icon">
      <SidebarHeader>
        <div className="flex items-center gap-2 px-1 py-1 group-data-[collapsible=icon]:px-0">
          <LairLogo className="size-8" />
          <div className="grid min-w-0 flex-1 text-left text-sm leading-tight group-data-[collapsible=icon]:hidden">
            <span className="truncate font-semibold">Lair</span>
            <span className="truncate text-xs text-muted-foreground">
              v{versions.lair}
            </span>
          </div>
        </div>
      </SidebarHeader>

      <SidebarContent>
        {settingsNav.map((group) => (
          <SidebarGroup key={group.label}>
            <SidebarGroupLabel>{group.label}</SidebarGroupLabel>
            <SidebarGroupContent>
              <SidebarMenu>
                {group.items.map((item) => (
                  <SidebarMenuItem key={item.id}>
                    <SidebarMenuButton
                      isActive={active === item.id}
                      tooltip={item.label}
                      render={<a href={`#${item.id}`} />}
                      onClick={() => {
                        onSelect(item.id)
                        setOpenMobile(false)
                      }}
                    >
                      <item.icon />
                      <span>{item.label}</span>
                    </SidebarMenuButton>
                  </SidebarMenuItem>
                ))}
              </SidebarMenu>
            </SidebarGroupContent>
          </SidebarGroup>
        ))}
      </SidebarContent>

      <SidebarFooter>
        <div className="rounded-lg border bg-sidebar-accent/40 p-2.5 group-data-[collapsible=icon]:hidden">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-xs font-medium">
              <span
                className={
                  daemonRunning
                    ? "size-1.5 rounded-full bg-emerald-500"
                    : "size-1.5 rounded-full bg-muted-foreground/40"
                }
              />
              Lair {daemonRunning ? "running" : "stopped"}
            </div>
            <Switch
              checked={daemonRunning}
              onCheckedChange={setDaemonRunning}
              aria-label="Toggle Lair daemon"
            />
          </div>
          <p className="mt-1 text-[11px] leading-snug text-muted-foreground">
            {daemonRunning
              ? "The daemon is serving sites on demand."
              : "Start the daemon to manage sites and services."}
          </p>
        </div>
      </SidebarFooter>
      <SidebarRail />
    </Sidebar>
  )
}
