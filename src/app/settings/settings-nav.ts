import {
  BugIcon,
  DatabaseIcon,
  FileCode2Icon,
  GlobeIcon,
  HexagonIcon,
  InfoIcon,
  LayersIcon,
  MailIcon,
  ScrollTextIcon,
  Settings2Icon,
  type LucideIcon,
} from "lucide-react"

import type { PanelId } from "@/lib/lair/types"

export type SettingsNavItem = {
  id: PanelId
  label: string
  description: string
  icon: LucideIcon
}

export type SettingsNavGroup = {
  label: string
  items: SettingsNavItem[]
}

export const settingsNav: SettingsNavGroup[] = [
  {
    label: "Workspace",
    items: [
      {
        id: "general",
        label: "General",
        description: "Daemon, domain, data folder, updates and language",
        icon: Settings2Icon,
      },
      {
        id: "sites",
        label: "Sites",
        description: "Local sites, domains, worktrees and proxies",
        icon: GlobeIcon,
      },
    ],
  },
  {
    label: "Toolchain",
    items: [
      {
        id: "php",
        label: "PHP",
        description: "PHP-FPM and FrankenPHP builds",
        icon: FileCode2Icon,
      },
      {
        id: "node",
        label: "Node",
        description: "Node.js versions and npm",
        icon: HexagonIcon,
      },
      {
        id: "services",
        label: "Services",
        description: "Databases, caches, search and storage",
        icon: DatabaseIcon,
      },
    ],
  },
  {
    label: "Developer",
    items: [
      {
        id: "mail",
        label: "Mail",
        description: "Local SMTP server and mailboxes",
        icon: MailIcon,
      },
      {
        id: "dumps",
        label: "Dumps",
        description: "Captured dumps, queries and logs",
        icon: LayersIcon,
      },
      {
        id: "debugger",
        label: "Debugger",
        description: "Xdebug, IDE connection and breakpoints",
        icon: BugIcon,
      },
      {
        id: "logs",
        label: "Logs",
        description: "Daemon and application logs",
        icon: ScrollTextIcon,
      },
    ],
  },
  {
    label: "Application",
    items: [
      {
        id: "about",
        label: "About",
        description: "Versions, links and uninstall",
        icon: InfoIcon,
      },
    ],
  },
]

export const settingsNavItems = settingsNav.flatMap((group) => group.items)

export function getNavItem(id: PanelId) {
  return settingsNavItems.find((item) => item.id === id) ?? settingsNavItems[0]
}
