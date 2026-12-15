import { useCallback, useEffect, useState } from "react"
import { toast } from "sonner"

import {
  addSite as addSiteCommand,
  detectSite,
  listSites,
  removeSite as removeSiteCommand,
  runningInTauri,
  syncSites,
  updateSite as updateSiteCommand,
  type DetectedSite,
} from "@/lib/lair/api"
import { useT } from "@/lib/i18n"
import type { Site } from "@/lib/lair/types"

function siteError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

/**
 * The site registry: the Rust backend owns it in the desktop app (sites.json
 * under the data folder). The browser preview has no backend, so it lists
 * nothing and the actions explain where they work.
 */
export function useSites() {
  const t = useT()
  const [liveSites, setLiveSites] = useState<Site[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setLiveSites(await listSites())
      setError(null)
    } catch (cause) {
      setError(siteError(cause))
    }
  }, [])

  // Every project under ~/Lair becomes a site on its own; scanning again is
  // harmless because the backend matches them by path.
  const scan = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      await syncSites()
      setError(null)
    } catch (cause) {
      setError(siteError(cause))
    }

    await refresh()
  }, [refresh])

  useEffect(() => {
    void scan()
  }, [scan])

  const sites = liveSites ?? []

  const detect = useCallback(
    async (path: string): Promise<DetectedSite | null> => {
      if (!runningInTauri) {
        return null
      }

      try {
        const detected = await detectSite(path)
        setError(null)
        return detected
      } catch (cause) {
        setError(siteError(cause))
        return null
      }
    },
    []
  )

  const addSite = useCallback(
    async (path: string): Promise<string | null> => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return null
      }

      try {
        const site = await addSiteCommand(path)
        toast.success("Site added", { description: site.name })
        await refresh()
        return site.id
      } catch (cause) {
        toast.error("Could not add the site", {
          description: siteError(cause),
        })
        return null
      }
    },
    [refresh, t]
  )

  const updateSite = useCallback(
    async (site: Site) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      try {
        await updateSiteCommand(site)
        await refresh()
      } catch (cause) {
        toast.error("Could not save the site", {
          description: siteError(cause),
        })
        // The backend keeps the previous configuration: show what it kept.
        await refresh()
      }
    },
    [refresh, t]
  )

  const removeSite = useCallback(
    async (id: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return false
      }

      try {
        await removeSiteCommand(id)
        await refresh()
        return true
      } catch (cause) {
        toast.error("Could not remove the site", {
          description: siteError(cause),
        })
        return false
      }
    },
    [refresh, t]
  )

  return {
    sites,
    error,
    refresh,
    scan,
    detect,
    addSite,
    updateSite,
    removeSite,
    isLive: runningInTauri,
  }
}
