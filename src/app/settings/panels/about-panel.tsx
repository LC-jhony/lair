import { useState } from "react"
import {
  AlertTriangleIcon,
  CheckIcon,
  CircleIcon,
  ExternalLinkIcon,
  LoaderCircleIcon,
  Trash2Icon,
} from "lucide-react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { LairLogo } from "@/components/lair-logo"
import { Progress } from "@/components/ui/progress"
import { useAppVersions } from "@/hooks/use-local-tools"
import { useT } from "@/lib/i18n"
import {
  listenUninstallProgress,
  quitApp,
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
import { UpdateButton } from "../components/update-button"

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

const uninstallSteps = [
  "about.uninstall_step_stop",
  "about.uninstall_step_shims",
  "about.uninstall_step_login",
  "about.uninstall_step_certs",
  "about.uninstall_step_data",
  "about.uninstall_step_system",
] as const

type Phase = "confirm" | "running" | "done"

export function AboutPanel() {
  const t = useT()
  const versions = useAppVersions()
  const [open, setOpen] = useState(false)
  const [phase, setPhase] = useState<Phase>("confirm")
  const [overall, setOverall] = useState(0)
  const [step, setStep] = useState(0)
  const [removeSystem, setRemoveSystem] = useState(true)
  const [warnings, setWarnings] = useState<string[]>([])
  const [systemRemoved, setSystemRemoved] = useState<string | null>(null)

  // The backend reports its steps while it removes everything.
  function openUninstall() {
    setPhase("confirm")
    setOverall(0)
    setStep(0)
    setWarnings([])
    setSystemRemoved(null)
    setOpen(true)
  }

  async function runUninstall() {
    if (!runningInTauri) {
      toast.info(t("about.uninstall_desktop_only"))
      return
    }

    setPhase("running")
    setOverall(0)
    setStep(0)

    // Listen before invoking: the first steps are fast and their events
    // would otherwise be missed.
    let stop: (() => void) | undefined

    try {
      stop = await listenUninstallProgress((progress) => {
        setOverall(Math.round(Math.min(1, progress.fraction) * 100))
        setStep(progress.step)
      })

      const report = await uninstallLair(removeSystem)

      setOverall(100)
      setStep(uninstallSteps.length)
      setWarnings(report.warnings)
      setSystemRemoved(report.systemRemoved)
      setPhase("done")
    } catch (cause) {
      setPhase("confirm")
      toast.error(t("about.uninstall_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    } finally {
      stop?.()
    }
  }

  function finish() {
    if (systemRemoved) {
      // The binary was removed from the system: there is nothing to go back to.
      void quitApp()
      return
    }

    // The backend reset its state: a reload shows the welcome again.
    window.location.reload()
  }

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
        <UpdateButton />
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
              className="flex items-center justify-between gap-3 py-2.5 text-sm first:pt-0 last:pb-0 hover:text-primary hover:underline"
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
        <FieldRow
          label={t("about.uninstall_lair")}
          description={t("about.uninstall_available")}
        >
          <Button variant="destructive" onClick={openUninstall}>
            <Trash2Icon />
            {t("about.uninstall_button")}
          </Button>
        </FieldRow>
      </SettingsSection>

      <Dialog
        open={open}
        onOpenChange={(next) => {
          // Nothing can cancel the middle of the removal.
          if (phase !== "running") {
            setOpen(next)
          }
        }}
      >
        <DialogContent showCloseButton={phase !== "running"}>
          {phase === "confirm" ? (
            <>
              <DialogHeader>
                <DialogTitle>{t("about.uninstall_title")}</DialogTitle>
                <DialogDescription>
                  {t("about.uninstall_modal_desc")}
                </DialogDescription>
              </DialogHeader>

              <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-destructive/30 bg-destructive/5 p-3">
                <Checkbox
                  checked={removeSystem}
                  onCheckedChange={(checked) => setRemoveSystem(Boolean(checked))}
                  className="mt-0.5"
                />
                <span className="min-w-0">
                  <span className="block text-sm font-medium">
                    {t("about.uninstall_remove_system")}
                  </span>
                  <span className="block text-xs text-muted-foreground">
                    {t("about.uninstall_remove_system_desc")}
                  </span>
                </span>
              </label>

              <DialogFooter>
                <Button variant="ghost" onClick={() => setOpen(false)}>
                  {t("about.cancel")}
                </Button>
                <Button variant="destructive" onClick={() => void runUninstall()}>
                  <Trash2Icon />
                  {t("about.uninstall_confirm_button")}
                </Button>
              </DialogFooter>
            </>
          ) : phase === "running" ? (
            <>
              <DialogHeader>
                <DialogTitle>{t("about.uninstall_running")}</DialogTitle>
                <DialogDescription>
                  {t("about.uninstall_running_desc")}
                </DialogDescription>
              </DialogHeader>

              <div className="space-y-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="text-muted-foreground">
                    {t(uninstallSteps[Math.min(step, uninstallSteps.length - 1)])}
                  </span>
                  <span className="font-mono tabular-nums">{overall}%</span>
                </div>
                <Progress value={overall} className="h-2" />
              </div>

              <ul className="space-y-1.5 text-sm">
                {uninstallSteps.map((key, index) => (
                  <li
                    key={key}
                    className={
                      index < step
                        ? "flex items-center gap-2 text-muted-foreground"
                        : index === step
                          ? "flex items-center gap-2 font-medium"
                          : "flex items-center gap-2 text-muted-foreground/50"
                    }
                  >
                    {index < step ? (
                      <CheckIcon className="size-3.5 text-emerald-500" />
                    ) : index === step ? (
                      <LoaderCircleIcon className="size-3.5 animate-spin" />
                    ) : (
                      <CircleIcon className="size-3.5" />
                    )}
                    {t(key)}
                  </li>
                ))}
              </ul>
            </>
          ) : (
            <>
              <DialogHeader>
                <div className="flex items-center gap-2 text-emerald-600 dark:text-emerald-400">
                  <CheckIcon className="size-5" />
                  <DialogTitle>{t("about.uninstall_done")}</DialogTitle>
                </div>
                <DialogDescription>
                  {systemRemoved
                    ? t("about.uninstall_system_removed", { what: systemRemoved })
                    : t("about.uninstall_done_desc")}
                </DialogDescription>
              </DialogHeader>

              <Progress value={100} className="h-2" />

              {warnings.length ? (
                <div className="rounded-lg border border-amber-500/30 bg-amber-500/5 p-3 text-xs">
                  <p className="flex items-center gap-1.5 font-medium text-amber-700 dark:text-amber-400">
                    <AlertTriangleIcon className="size-3.5" />
                    {t("about.uninstall_warnings")}
                  </p>
                  <ul className="mt-1.5 list-disc space-y-1 pl-4 text-muted-foreground">
                    {warnings.map((warning) => (
                      <li key={warning}>{warning}</li>
                    ))}
                  </ul>
                </div>
              ) : null}

              <DialogFooter>
                <Button variant={systemRemoved ? "destructive" : "default"} onClick={finish}>
                  {systemRemoved
                    ? t("about.uninstall_close")
                    : t("about.uninstall_continue")}
                </Button>
              </DialogFooter>
            </>
          )}
        </DialogContent>
      </Dialog>
    </div>
  )
}
