import { useCallback, useEffect, useRef, useState } from "react"
import { toast } from "sonner"

import { getSettings, runningInTauri, saveSettings } from "@/lib/lair/api"
import { useLair } from "@/lib/lair/store"
import type { LairConfig } from "@/lib/lair/types"

function settingsError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

/**
 * The global settings: persisted in the Rust backend (`settings.json`) in
 * the desktop app, kept in the shared store in the browser. Every change also
 * updates the store, so the other panels follow the selected channel.
 */
export function useSettings() {
  const { config, updateConfig } = useLair()
  const initial = useRef(config)
  const [loaded, setLoaded] = useState(!runningInTauri)

  useEffect(() => {
    if (!runningInTauri) {
      return
    }

    void (async () => {
      try {
        const live = await getSettings()
        const next: LairConfig = {
          ...initial.current,
          domain: live.domain,
          httpPort: live.httpPort,
          httpsPort: live.httpsPort,
          openAtLogin: live.openAtLogin,
          language: live.language,
          updateChannel: live.updateChannel as LairConfig["updateChannel"],
          projectFolders: live.projectFolders,
          captureDumps: live.captureDumps,
          setupCompleted: live.setupCompleted,
          dataDir: live.dataDir || initial.current.dataDir,
        }

        updateConfig(next)
      } catch {
        // Keep the in-memory defaults when the backend is not reachable.
      } finally {
        setLoaded(true)
      }
    })()
  }, [updateConfig])

  const save = useCallback(
    async (patch: Partial<LairConfig>) => {
      const next = { ...config, ...patch }
      updateConfig(patch)

      if (!runningInTauri) {
        return
      }

      try {
        await saveSettings({
          domain: next.domain,
          httpPort: next.httpPort,
          httpsPort: next.httpsPort,
          openAtLogin: next.openAtLogin,
          language: next.language,
          updateChannel: next.updateChannel,
          projectFolders: next.projectFolders,
          captureDumps: next.captureDumps,
          setupCompleted: next.setupCompleted,
          dataDir: next.dataDir,
        })
      } catch (cause) {
        toast.error("Could not save the settings", {
          description: settingsError(cause),
        })
      }
    },
    [config, updateConfig]
  )

  return { config, save, isLive: runningInTauri, loaded }
}
