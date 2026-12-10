import { useCallback, useEffect, useState } from "react"
import { toast } from "sonner"

import {
  addSite as addSiteCommand,
  detectSite,
  listSites,
  removeSite as removeSiteCommand,
  runningInTauri,
  updateSite as updateSiteCommand,
  type DetectedSite,
} from "@/lib/lair/api"
import { useLair } from "@/lib/lair/store"
import type { Site } from "@/lib/lair/types"

function siteError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

function folderName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? "site"
}

/**
 * The site registry: the Rust backend owns it in the desktop app (sites.json
 * under the data folder), and the mock store keeps the browser preview
 * working.
 */
export function useSites() {
  const {
    sites: mockSites,
    addSite: addMockSite,
    updateSite: updateMockSite,
    removeSite: removeMockSite,
  } = useLair()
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

  useEffect(() => {
    void refresh()
  }, [refresh])

  const sites = runningInTauri ? (liveSites ?? []) : mockSites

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
        return addMockSite({ name: folderName(path).toLowerCase(), path })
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
    [addMockSite, refresh]
  )

  const updateSite = useCallback(
    async (site: Site) => {
      if (!runningInTauri) {
        updateMockSite(site.id, site)
        return
      }

      try {
        await updateSiteCommand(site)
        await refresh()
      } catch (cause) {
        toast.error("Could not save the site", {
          description: siteError(cause),
        })
      }
    },
    [refresh, updateMockSite]
  )

  const removeSite = useCallback(
    async (id: string) => {
      if (!runningInTauri) {
        removeMockSite(id)
        return
      }

      try {
        await removeSiteCommand(id)
        await refresh()
      } catch (cause) {
        toast.error("Could not remove the site", {
          description: siteError(cause),
        })
      }
    },
    [refresh, removeMockSite]
  )

  return {
    sites,
    error,
    refresh,
    detect,
    addSite,
    updateSite,
    removeSite,
    isLive: runningInTauri,
  }
}
