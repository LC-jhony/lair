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
  ServerIcon,
  SlidersHorizontalIcon,
  type LucideIcon,
} from "lucide-react"

import type { TranslationKey } from "@/lib/i18n"
import type { PanelId } from "@/lib/lair/types"

export type SettingsNavItem = {
  id: PanelId
  labelKey: TranslationKey
  descriptionKey: TranslationKey
  icon: LucideIcon
  /** Colour of the icon in the sidebar, so each pane is recognisable at a glance. */
  iconClassName: string
}

export type SettingsNavGroup = {
  labelKey: TranslationKey
  items: SettingsNavItem[]
}

export const settingsNav: SettingsNavGroup[] = [
  {
    labelKey: "nav.group.workspace",
    items: [
      {
        id: "general",
        labelKey: "nav.general.label",
        descriptionKey: "nav.general.description",
        icon: SlidersHorizontalIcon,
        iconClassName: "text-slate-500 dark:text-slate-400",
      },
      {
        id: "sites",
        labelKey: "nav.sites.label",
        descriptionKey: "nav.sites.description",
        icon: GlobeIcon,
        iconClassName: "text-sky-500",
      },
    ],
  },
  {
    labelKey: "nav.group.toolchain",
    items: [
      {
        id: "php",
        labelKey: "nav.php.label",
        descriptionKey: "nav.php.description",
        icon: FileCode2Icon,
        iconClassName: "text-violet-500",
      },
      {
        id: "node",
        labelKey: "nav.node.label",
        descriptionKey: "nav.node.description",
        icon: HexagonIcon,
        iconClassName: "text-emerald-500",
      },
      {
        id: "services",
        labelKey: "nav.services.label",
        descriptionKey: "nav.services.description",
        icon: ServerIcon,
        iconClassName: "text-orange-500",
      },
      {
        id: "database",
        labelKey: "nav.database.label",
        descriptionKey: "nav.database.description",
        icon: DatabaseIcon,
        iconClassName: "text-cyan-500",
      },
    ],
  },
  {
    labelKey: "nav.group.developer",
    items: [
      {
        id: "mail",
        labelKey: "nav.mail.label",
        descriptionKey: "nav.mail.description",
        icon: MailIcon,
        iconClassName: "text-blue-500",
      },
      {
        id: "dumps",
        labelKey: "nav.dumps.label",
        descriptionKey: "nav.dumps.description",
        icon: LayersIcon,
        iconClassName: "text-rose-500",
      },
      {
        id: "debugger",
        labelKey: "nav.debugger.label",
        descriptionKey: "nav.debugger.description",
        icon: BugIcon,
        iconClassName: "text-red-500",
      },
      {
        id: "logs",
        labelKey: "nav.logs.label",
        descriptionKey: "nav.logs.description",
        icon: ScrollTextIcon,
        iconClassName: "text-amber-500",
      },
    ],
  },
  {
    labelKey: "nav.group.application",
    items: [
      {
        id: "about",
        labelKey: "nav.about.label",
        descriptionKey: "nav.about.description",
        icon: InfoIcon,
        iconClassName: "text-muted-foreground",
      },
    ],
  },
]

export const settingsNavItems = settingsNav.flatMap((group) => group.items)

export function getNavItem(id: PanelId) {
  return settingsNavItems.find((item) => item.id === id) ?? settingsNavItems[0]
}
