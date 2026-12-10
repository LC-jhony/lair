import { useState } from "react"
import {
  BirdIcon,
  ExternalLinkIcon,
  RefreshCwIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { useAppVersions } from "@/hooks/use-local-tools"

import {
  FieldList,
  FieldRow,
  Mono,
  PanelHeader,
  SettingsSection,
} from "../components/settings-primitives"

// Upstream project this settings UI is modelled on:
// https://github.com/flock-php/flock
const links = [
  { label: "GitHub repository", href: "https://github.com/LC-jhony/binaries" },
  {
    label: "Releases & changelog",
    href: "https://github.com/LC-jhony/binaries/releases",
  },
  {
    label: "Report an issue",
    href: "https://github.com/LC-jhony/binaries/issues",
  },
]

export function AboutPanel() {
  const versions = useAppVersions()
  const [confirming, setConfirming] = useState(false)

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader title="About" description="Versions, links and uninstall." />

      <div className="flex flex-col gap-4 rounded-xl border bg-card p-5 sm:flex-row sm:items-center">
        <div className="flex size-12 shrink-0 items-center justify-center rounded-xl bg-primary text-primary-foreground">
          <BirdIcon className="size-6" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <h2 className="font-heading text-lg font-semibold">Lair</h2>
            <Badge variant="secondary">v{versions.lair}</Badge>
          </div>
          <p className="text-sm text-muted-foreground">
            A local PHP and Laravel development environment without Docker or a
            virtual machine.
          </p>
        </div>
        <Button
          variant="outline"
          size="sm"
          onClick={() => toast.success("Lair is up to date")}
        >
          <RefreshCwIcon />
          Check for updates
        </Button>
      </div>

      <SettingsSection title="Versions">
        <FieldList>
          <FieldRow label="Lair">
            <Mono>{versions.lair}</Mono>
          </FieldRow>
          <FieldRow label="Daemon">
            <Mono>{versions.daemon}</Mono>
          </FieldRow>
          <FieldRow label="Default PHP">
            <Mono>{versions.php}</Mono>
          </FieldRow>
          <FieldRow label="Default Node.js">
            <Mono>{versions.node}</Mono>
          </FieldRow>
          <FieldRow label="Tauri">
            <Mono>{versions.tauri}</Mono>
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection title="Links">
        <div className="divide-y">
          {links.map((link) => (
            <a
              key={link.href}
              href={link.href}
              className="flex items-center justify-between gap-3 py-2.5 text-sm first:pt-0 last:pb-0 hover:text-primary"
            >
              {link.label}
              <ExternalLinkIcon className="size-3.5 text-muted-foreground" />
            </a>
          ))}
        </div>
      </SettingsSection>

      <SettingsSection
        title="Uninstall"
        description="Removes the app, its data folder and every installed runtime."
      >
        {confirming ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/5 p-3">
            <p className="text-sm">
              This deletes sites and local databases. Are you sure?
            </p>
            <div className="flex gap-2">
              <Button variant="ghost" onClick={() => setConfirming(false)}>
                Cancel
              </Button>
              <Button
                variant="destructive"
                onClick={() => {
                  setConfirming(false)
                  toast.error("Uninstall is disabled in this build")
                }}
              >
                <Trash2Icon />
                Yes, uninstall
              </Button>
            </div>
          </div>
        ) : (
          <FieldRow
            label="Uninstall Lair"
            description="Available even when the daemon is not running."
          >
            <Button variant="destructive" onClick={() => setConfirming(true)}>
              <Trash2Icon />
              Uninstall
            </Button>
          </FieldRow>
        )}
      </SettingsSection>
    </div>
  )
}
