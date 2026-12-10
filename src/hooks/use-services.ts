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
import { useLair } from "@/lib/lair/store"
import type { Service } from "@/lib/lair/types"

export type ManagedService = Service | ServiceInfo

function serviceError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

/**
 * The service registry: the Rust backend reads the signed manifest and the
 * saved choices in the desktop app; the mock store keeps the browser preview
 * working.
 */
export function useServices() {
  const { services: mockServices, config, toggleService } = useLair()
  const [live, setLive] = useState<ServiceInfo[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<string | null>(null)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setLive(await listServices(config.updateChannel))
      setError(null)
    } catch (cause) {
      setError(serviceError(cause))
    }
  }, [config.updateChannel])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const services: ManagedService[] = runningInTauri
    ? (live ?? [])
    : mockServices

  const install = useCallback(
    async (id: string, version?: string) => {
      if (!runningInTauri) {
        toggleService(id)
        toast.success("Service installed")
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
    [config.updateChannel, refresh, toggleService]
  )

  const uninstall = useCallback(
    async (id: string) => {
      if (!runningInTauri) {
        toggleService(id)
        toast.success("Service removed")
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
    [refresh, toggleService]
  )

  const setPort = useCallback(
    async (id: string, port: number) => {
      if (!runningInTauri) {
        toast.success("Port saved")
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
    [refresh]
  )

  // Starts or stops one service: the Rust supervisor owns the process.
  const toggleRunning = useCallback(
    async (id: string) => {
      if (!runningInTauri) {
        toggleService(id)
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
    [live, refresh, toggleService]
  )

  return {
    services,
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
