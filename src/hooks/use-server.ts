import { useCallback, useEffect, useState } from "react"
import { toast } from "sonner"

import {
  getServerStatus,
  runningInTauri,
  startServer,
  stopServer,
  type ServerStatus,
} from "@/lib/lair/api"
import { useT } from "@/lib/i18n"

function serverError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

/**
 * The web server (PHP-FPM + Caddy) that serves the sites: its status and the
 * start/stop actions. Kept per panel; every action refreshes the status.
 */
export function useServer() {
  const t = useT()
  const [status, setStatus] = useState<ServerStatus | null>(null)
  const [busy, setBusy] = useState(false)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setStatus(await getServerStatus())
    } catch {
      // The status stays unknown; the button still offers to start.
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const start = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("server.desktop_only"))
      return
    }

    setBusy(true)

    try {
      setStatus(await startServer())
    } catch (cause) {
      toast.error(t("server.start_failed"), {
        description: serverError(cause),
      })
    } finally {
      setBusy(false)
    }
  }, [t])

  const stop = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("server.desktop_only"))
      return
    }

    setBusy(true)

    try {
      setStatus(await stopServer())
    } catch (cause) {
      toast.error(t("server.stop_failed"), {
        description: serverError(cause),
      })
    } finally {
      setBusy(false)
    }
  }, [t])

  return { status, busy, start, stop, refresh, isLive: runningInTauri }
}

/**
 * Whether the local server is running, backed by the real status in the
 * desktop app. There is no server in the browser preview, so the panels keep
 * offering to start it and the toggle explains where it runs.
 */
export function useDaemon() {
  const t = useT()
  const [daemonRunning, setRunning] = useState(false)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (!runningInTauri) {
      return
    }

    let cancelled = false

    const refresh = () => {
      void getServerStatus()
        .then((status) => {
          if (!cancelled) {
            setRunning(status.running)
          }
        })
        .catch(() => {
          // Unknown status: the panels still offer to start it.
        })
    }

    refresh()

    // The server can be started or stopped from another panel or the tray.
    const timer = window.setInterval(refresh, 5000)

    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [])

  const setDaemonRunning = useCallback(
    async (next: boolean) => {
      if (!runningInTauri) {
        toast.info(t("server.desktop_only"))
        return
      }

      setBusy(true)

      try {
        const status = next ? await startServer() : await stopServer()
        setRunning(status.running)
      } catch (cause) {
        toast.error(next ? t("server.start_failed") : t("server.stop_failed"), {
          description: serverError(cause),
        })
      } finally {
        setBusy(false)
      }
    },
    [t]
  )

  return { daemonRunning, setDaemonRunning, busy }
}
