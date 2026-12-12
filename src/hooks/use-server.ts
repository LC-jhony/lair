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
