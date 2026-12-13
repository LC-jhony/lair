import { useCallback, useEffect, useRef, useState } from "react"
import { check, type Update } from "@tauri-apps/plugin-updater"
import { RefreshCwIcon } from "lucide-react"
import { toast } from "sonner"

import { Button } from "@/components/ui/button"
import { Progress } from "@/components/ui/progress"
import { useT } from "@/lib/i18n"
import { restartApp, runningInTauri } from "@/lib/lair/api"

type Phase = "idle" | "checking" | "available" | "downloading" | "restarting"

/**
 * Checks Lair's release feed and installs the update it finds, restarting
 * the app once the new version is in place. Shared by General and About.
 */
export function UpdateButton({
  variant = "info",
  size = "sm",
}: {
  variant?: React.ComponentProps<typeof Button>["variant"]
  size?: React.ComponentProps<typeof Button>["size"]
}) {
  const t = useT()
  const [phase, setPhase] = useState<Phase>("idle")
  const [version, setVersion] = useState<string>()
  const [percent, setPercent] = useState(0)
  const pending = useRef<Update | null>(null)

  // The Update holds a backend resource: release it when the panel goes away.
  useEffect(() => {
    return () => {
      void pending.current?.close()
    }
  }, [])

  const checkNow = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("updates.desktop_only"))
      return
    }

    setPhase("checking")
    try {
      const update = await check()

      if (!update) {
        toast.success(t("updates.up_to_date"))
        setPhase("idle")
        return
      }

      await pending.current?.close()
      pending.current = update
      setVersion(update.version)
      setPercent(0)
      setPhase("available")
      toast.info(t("updates.available", { version: update.version }), {
        description: update.body?.slice(0, 200) || undefined,
      })
    } catch (cause) {
      setPhase("idle")
      toast.error(t("updates.check_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }, [t])

  const install = useCallback(async () => {
    const update = pending.current

    if (!update) {
      return
    }

    setPhase("downloading")
    setPercent(0)

    let total = 0
    let downloaded = 0

    try {
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength
          setPercent(total ? Math.min(100, Math.round((downloaded / total) * 100)) : 0)
        } else {
          setPercent(100)
        }
      })

      setPhase("restarting")
      toast.success(t("updates.installed"), {
        description: t("updates.restart_hint"),
      })

      // macOS/Linux install the package in place: a relaunch runs it.
      await restartApp()
    } catch (cause) {
      setPhase("available")
      toast.error(t("updates.install_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }, [t])

  const busy = phase === "checking" || phase === "downloading" || phase === "restarting"

  return (
    <div className="flex flex-col items-end gap-1.5">
      <Button
        variant={phase === "available" ? "success" : variant}
        size={size}
        disabled={busy}
        onClick={() => void (phase === "available" ? install() : checkNow())}
      >
        <RefreshCwIcon className={busy ? "animate-spin" : undefined} />
        {phase === "checking"
          ? t("updates.checking")
          : phase === "available"
            ? t("updates.update_to", { version: version ?? "" })
            : phase === "downloading"
              ? t("updates.downloading", { percent })
              : phase === "restarting"
                ? t("updates.restarting")
                : t("updates.check")}
      </Button>
      {phase === "downloading" ? (
        <Progress value={percent} className="h-1 w-32" />
      ) : null}
    </div>
  )
}
