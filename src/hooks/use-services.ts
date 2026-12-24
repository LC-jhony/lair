import { useCallback, useEffect, useState } from "react"
import { toast } from "sonner"

import {
  installService,
  listServices,
  runningInTauri,
  setServicePort,
  startService,
  stopService,
  uninstallService,
  type ServiceInfo,
} from "@/lib/lair/api"
import { useT } from "@/lib/i18n"
import { useLair } from "@/lib/lair/store"
import type { Service } from "@/lib/lair/types"

export type ManagedService = Service | ServiceInfo

function serviceError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

/**
 * The service registry: the Rust backend reads the signed manifest and the
 * saved choices in the desktop app. The browser preview lists nothing and
 * the actions explain where they work.
 */
export function useServices() {
  const t = useT()
  const { config } = useLair()
  const [live, setLive] = useState<ServiceInfo[] | null>(null)
  const [loading, setLoading] = useState(runningInTauri)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<string | null>(null)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    setLoading(true)

    try {
      setLive(await listServices(config.updateChannel))
      setError(null)
    } catch (cause) {
      setError(serviceError(cause))
    } finally {
      setLoading(false)
    }
  }, [config.updateChannel])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const services: ManagedService[] = live ?? []

  const install = useCallback(
    async (id: string, version?: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      setBusy(id)

      try {
        await installService(id, config.updateChannel, version)
        toast.success("Service installed")
        await refresh()
      } catch (cause) {
        toast.error("Install failed", { description: serviceError(cause) })
      } finally {
        setBusy(null)
      }
    },
    [config.updateChannel, refresh, t]
  )

  const uninstall = useCallback(
    async (id: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      setBusy(id)

      try {
        await uninstallService(id)
        toast.success("Service removed")
        await refresh()
      } catch (cause) {
        toast.error("Uninstall failed", { description: serviceError(cause) })
      } finally {
        setBusy(null)
      }
    },
    [refresh, t]
  )

  const setPort = useCallback(
    async (id: string, port: number) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      setBusy(id)

      try {
        await setServicePort(id, port)
        toast.success("Port saved")
        await refresh()
      } catch (cause) {
        toast.error("Could not save the port", {
          description: serviceError(cause),
        })
      } finally {
        setBusy(null)
      }
    },
    [refresh, t]
  )

  // Starts or stops one service: the Rust supervisor owns the process.
  const toggleRunning = useCallback(
    async (id: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      setBusy(id)

      try {
        const service = live?.find((entry) => entry.id === id)

        if (service?.status === "running") {
          await stopService(id)
        } else {
          await startService(id)
        }

        await refresh()
      } catch (cause) {
        toast.error("Could not change the service state", {
          description: serviceError(cause),
        })
      } finally {
        setBusy(null)
      }
    },
    [live, refresh, t]
  )

  return {
    services,
    loading,
    error,
    busy,
    refresh,
    install,
    uninstall,
    setPort,
    toggleRunning,
    isLive: runningInTauri,
  }
}
