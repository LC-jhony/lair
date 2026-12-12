import { useEffect, useState } from "react"
import {
  ExternalLinkIcon,
  RefreshCwIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { LairLogo } from "@/components/lair-logo"
import { Progress } from "@/components/ui/progress"
import { useAppVersions } from "@/hooks/use-local-tools"
import { useT } from "@/lib/i18n"
import {
  listenUninstallProgress,
  runningInTauri,
  uninstallLair,
} from "@/lib/lair/api"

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
  {
    labelKey: "about.link.repository",
    href: "https://github.com/LC-jhony/binaries",
  },
  {
    labelKey: "about.link.releases",
    href: "https://github.com/LC-jhony/binaries/releases",
  },
  {
    labelKey: "about.link.issue",
    href: "https://github.com/LC-jhony/binaries/issues",
  },
] as const

export function AboutPanel() {
  const t = useT()
  const versions = useAppVersions()
  const [confirming, setConfirming] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const [overall, setOverall] = useState(0)

  // The backend reports its steps while it removes everything.
  useEffect(() => {
    if (!uninstalling) {
      return
    }

    let active = true
    let stop: (() => void) | undefined

    void listenUninstallProgress((progress) => {
      setOverall(Math.round(Math.min(1, progress.fraction) * 100))
    }).then((unlisten) => {
      if (active) {
        stop = unlisten
      } else {
        unlisten()
      }
    })

    return () => {
      active = false
      stop?.()
    }
  }, [uninstalling])

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title={t("about.title")}
        description={t("about.description")}
      />

      <div className="flex flex-col gap-4 rounded-xl border bg-card p-5 sm:flex-row sm:items-center">
        <LairLogo className="size-12 shrink-0" />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <h2 className="font-heading text-lg font-semibold">Lair</h2>
            <Badge variant="secondary">v{versions.lair}</Badge>
          </div>
          <p className="text-sm text-muted-foreground">{t("about.tagline")}</p>
        </div>
        <Button
          variant="info"
          size="sm"
          onClick={() => toast.success(t("about.up_to_date"))}
        >
          <RefreshCwIcon />
          {t("about.check_updates")}
        </Button>
      </div>

      <SettingsSection title={t("about.versions")}>
        <FieldList>
          <FieldRow label={t("about.lair")}>
            <Mono>{versions.lair}</Mono>
          </FieldRow>
          <FieldRow label={t("about.daemon")}>
            <Mono>{versions.daemon}</Mono>
          </FieldRow>
          <FieldRow label={t("about.default_php")}>
            <Mono>{versions.php}</Mono>
          </FieldRow>
          <FieldRow label={t("about.default_node")}>
            <Mono>{versions.node}</Mono>
          </FieldRow>
          <FieldRow label={t("about.tauri")}>
            <Mono>{versions.tauri}</Mono>
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection title={t("about.links")}>
        <div className="divide-y">
          {links.map((link) => (
            <a
              key={link.href}
              href={link.href}
              className="flex items-center justify-between gap-3 py-2.5 text-sm first:pt-0 last:pb-0 hover:text-primary"
            >
              {t(link.labelKey)}
              <ExternalLinkIcon className="size-3.5 text-muted-foreground" />
            </a>
          ))}
        </div>
      </SettingsSection>

      <SettingsSection
        title={t("about.uninstall")}
        description={t("about.uninstall_desc")}
      >
        {uninstalling ? (
          <div className="space-y-2.5 py-1">
            <div className="flex items-center justify-between gap-3 text-xs">
              <span className="text-muted-foreground">
                {t("about.uninstalling")}
              </span>
              <span className="font-mono">{overall}%</span>
            </div>
            <Progress value={overall} />
          </div>
        ) : confirming ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/5 p-3">
            <p className="text-sm">{t("about.uninstall_confirm")}</p>
            <div className="flex gap-2">
              <Button variant="ghost" onClick={() => setConfirming(false)}>
                {t("about.cancel")}
              </Button>
              <Button
                variant="destructive"
                disabled={uninstalling}
                onClick={() => {
                  setConfirming(false)

                  if (!runningInTauri) {
                    toast.info(t("about.uninstall_desktop_only"))
                    return
                  }

                  setUninstalling(true)
                  void uninstallLair()
                    .then(() => {
                      // The backend reset its state: a reload shows the
                      // welcome again.
                      window.location.reload()
                    })
                    .catch((cause) => {
                      setUninstalling(false)
                      toast.error(t("about.uninstall_failed"), {
                        description:
                          cause instanceof Error
                            ? cause.message
                            : String(cause),
                      })
                    })
                }}
              >
                <Trash2Icon />
                {uninstalling
                  ? t("about.uninstalling")
                  : t("about.yes_uninstall")}
              </Button>
            </div>
          </div>
        ) : (
          <FieldRow
            label={t("about.uninstall_lair")}
            description={t("about.uninstall_available")}
          >
            <Button
              variant="destructive"
              disabled={uninstalling}
              onClick={() => setConfirming(true)}
            >
              <Trash2Icon />
              {t("about.uninstall_button")}
            </Button>
          </FieldRow>
        )}
      </SettingsSection>
    </div>
  )
}
