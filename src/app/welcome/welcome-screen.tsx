import { useEffect, useRef, useState } from "react"
import {
  ServerIcon,
  ShieldCheckIcon,
  TerminalIcon,
  type LucideIcon,
} from "lucide-react"

import {
  SettingsSelect,
  StatusDot,
} from "@/app/settings/components/settings-primitives"
import { LairLogo } from "@/components/lair-logo"
import { Button } from "@/components/ui/button"
import { Progress } from "@/components/ui/progress"
import { Switch } from "@/components/ui/switch"
import { useTheme } from "@/components/theme-provider"
import {
  listenSetupProgress,
  resizeLairWindow,
  runRuntimeSetup,
  runningInTauri,
  type SetupStep,
} from "@/lib/lair/api"
import { LANGUAGES, useT, type TranslationKey } from "@/lib/i18n"
import type { LairConfig } from "@/lib/lair/types"

const STEP_IDS = [
  "php",
  "node",
  "composer",
  "laravel",
  "shims",
  "certificates",
  "server",
] as const

const STEP_LABELS: Record<(typeof STEP_IDS)[number], TranslationKey> = {
  php: "setup.step.php",
  node: "setup.step.node",
  composer: "setup.step.composer",
  laravel: "setup.step.laravel",
  shims: "setup.step.shims",
  certificates: "setup.step.certificates",
  server: "setup.step.server",
}

type Phase = "idle" | "running" | "review" | "failed"

function errorText(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

function IntroItem({
  icon: Icon,
  title,
  text,
}: {
  icon: LucideIcon
  title: string
  text: string
}) {
  return (
    <li className="flex gap-3">
      <span className="mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-lg border bg-muted/40">
        <Icon className="size-4" />
      </span>
      <div className="space-y-0.5">
        <p className="text-sm font-medium">{title}</p>
        <p className="text-xs leading-relaxed text-muted-foreground">{text}</p>
      </div>
    </li>
  )
}

/** The result of a finished setup, one row per step. */
function SetupSteps({ steps }: { steps: SetupStep[] }) {
  const t = useT()

  return (
    <ul className="divide-y rounded-xl border bg-card px-4 py-1 shadow-sm">
      {STEP_IDS.map((id) => {
        const result = steps.find((step) => step.id === id)

        if (!result) {
          return null
        }

        return (
          <li key={id} className="flex items-start gap-3 py-2.5">
            <StatusDot
              tone={result.ok ? "success" : "danger"}
              className="mt-1.5"
            />
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-3">
                <span className="text-sm font-medium">
                  {t(STEP_LABELS[id])}
                </span>
                <span className="font-mono text-[11px] text-muted-foreground">
                  {result.ok ? t("setup.done") : t("setup.failed")}
                </span>
              </div>
              {result.ok ? null : (
                <p className="mt-1 whitespace-pre-wrap text-xs text-destructive">
                  {result.message}
                </p>
              )}
            </div>
          </li>
        )
      })}
    </ul>
  )
}

/**
 * The first run, like Flock's setup page: what Lair does, the login switch,
 * the language and the installation of the runtimes, Composer and the Laravel
 * installer, shown as one progress bar. Saved in `settings.json`, so it only
 * shows until it is completed.
 */
export function WelcomeScreen({
  config,
  onSave,
  onDone,
}: {
  config: LairConfig
  onSave: (patch: Partial<LairConfig>) => Promise<void>
  onDone: () => void
}) {
  const t = useT()
  const content = useRef<HTMLDivElement>(null)
  const [phase, setPhase] = useState<Phase>("idle")
  const [overall, setOverall] = useState(0)
  const [steps, setSteps] = useState<SetupStep[]>([])
  const [error, setError] = useState<string | null>(null)

  // The welcome follows the OS theme: a theme saved by an earlier session
  // must not override the system's dark/light mode here. The saved
  // preference comes back when the welcome closes.
  const { theme, setTheme } = useTheme()
  const savedTheme = useRef(theme)

  useEffect(() => {
    const saved = savedTheme.current

    setTheme("system")

    return () => setTheme(saved)
  }, [setTheme])

  const language = LANGUAGES.some((item) => item.value === config.language)
    ? config.language
    : "en"
  const running = phase === "running"

  // Fit the window to the welcome content: it is a small dialog, not the full
  // Lair window. Re-measured as the content grows, after the fonts load.
  useEffect(() => {
    let cancelled = false

    void (async () => {
      await document.fonts?.ready

      const element = content.current

      if (cancelled || !element) {
        return
      }

      // px-6 around the column, py-10 above and below, plus a small margin so
      // rounding never clips the last row.
      await resizeLairWindow(
        Math.ceil(element.offsetWidth + 48),
        Math.ceil(element.offsetHeight + 80 + 8),
        false
      )
    })()

    return () => {
      cancelled = true
    }
  }, [phase, steps, error])

  useEffect(() => {
    if (!running) {
      return
    }

    let active = true
    let stop: (() => void) | undefined

    void listenSetupProgress((event) => {
      setOverall(Math.round(Math.min(1, event.fraction) * 100))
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
  }, [running])

  async function setUp() {
    if (!runningInTauri) {
      // No backend in the browser preview: nothing to install.
      onDone()
      return
    }

    setPhase("running")
    setOverall(0)
    setSteps([])
    setError(null)

    try {
      const report = await runRuntimeSetup(config.updateChannel)
      setOverall(100)
      setSteps(report.steps)

      // Enter Lair only when everything worked; a failed optional step (the
      // Laravel installer) is shown for review instead.
      if (report.ok && report.steps.every((step) => step.ok)) {
        onDone()
      } else {
        setPhase(report.ok ? "review" : "failed")
      }
    } catch (cause) {
      setError(errorText(cause))
      setPhase("failed")
    }
  }

  const intro = t("welcome.intro")
  const [beforeDomain, afterDomain] = intro.split("*.test")

  return (
    <div className="flex min-h-svh items-center justify-center bg-background px-6 py-10">
      <div ref={content} className="w-full max-w-lg space-y-8">
        <div className="space-y-3">
          <LairLogo className="size-14" />
          <h1 className="font-heading text-2xl font-semibold tracking-tight">
            {t("welcome.title")}
          </h1>
          <p className="text-sm leading-relaxed text-muted-foreground">
            {beforeDomain}
            <code className="font-mono">*.test</code>
            {afterDomain}
          </p>
        </div>

        <ul className="space-y-4">
          <IntroItem
            icon={ServerIcon}
            title={t("welcome.background.title")}
            text={t("welcome.background.text")}
          />
          <IntroItem
            icon={TerminalIcon}
            title={t("welcome.terminal.title")}
            text={t("welcome.terminal.text")}
          />
          <IntroItem
            icon={ShieldCheckIcon}
            title={t("welcome.https.title")}
            text={t("welcome.https.text")}
          />
        </ul>

        <div className="space-y-4 rounded-xl border bg-card p-4 shadow-sm">
          <div className="flex items-center justify-between gap-4">
            <div className="space-y-0.5">
              <p className="text-sm font-medium">
                {t("welcome.open_at_login.title")}
              </p>
              <p className="text-xs text-muted-foreground">
                {t("welcome.open_at_login.text")}
              </p>
            </div>
            <Switch
              checked={config.openAtLogin}
              disabled={running}
              onCheckedChange={(checked) =>
                void onSave({ openAtLogin: checked })
              }
              aria-label={t("welcome.open_at_login.title")}
            />
          </div>
          <div className="flex items-center justify-between gap-4">
            <div className="space-y-0.5">
              <p className="text-sm font-medium">
                {t("welcome.language.title")}
              </p>
              <p className="text-xs text-muted-foreground">
                {t("welcome.language.text")}
              </p>
            </div>
            <SettingsSelect
              value={language}
              onValueChange={(value) => void onSave({ language: value })}
              options={[...LANGUAGES]}
            />
          </div>
        </div>

        {running ? (
          <div className="space-y-2.5">
            <div className="flex items-center justify-between gap-3">
              <p className="text-sm font-medium">{t("welcome.setup_title")}</p>
              <span className="font-mono text-[11px] text-muted-foreground">
                {overall}%
              </span>
            </div>
            <Progress value={overall} />
          </div>
        ) : null}

        {phase === "failed" || phase === "review" ? (
          <div className="space-y-3">
            <p className="text-sm font-medium">{t("welcome.setup_title")}</p>
            <SetupSteps steps={steps} />
            {error ? (
              <p className="whitespace-pre-wrap text-xs text-destructive">
                {error}
              </p>
            ) : null}
            <p className="text-xs text-muted-foreground">
              {t("welcome.required_hint")}
            </p>
          </div>
        ) : null}

        <div className="flex items-center justify-between gap-4">
          <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
            {phase === "idle" ? (
              <>
                <StatusDot tone="success" />
                {t("welcome.change_later")}
              </>
            ) : null}
            {phase === "failed" ? t("welcome.setup_failed") : null}
          </p>
          <div className="flex items-center gap-2">
            {phase === "review" ? (
              <Button variant="success" onClick={onDone}>
                {t("welcome.continue")}
              </Button>
            ) : (
              <Button
                variant={phase === "failed" ? "warning" : "success"}
                disabled={running}
                onClick={() => void setUp()}
              >
                {running
                  ? t("welcome.installing")
                  : phase === "failed"
                    ? t("welcome.retry")
                    : t("welcome.setup")}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
