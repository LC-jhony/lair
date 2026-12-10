import { useCallback, useEffect, useMemo, useState } from "react"
import { toast } from "sonner"

import {
  fetchInstalledRuntimes,
  fetchRuntimeIni,
  fetchRuntimeVersions,
  installRuntimePackage,
  listenRuntimeProgress,
  openRuntimeIni,
  revealRuntimeIni,
  runningInTauri,
  saveRuntimeIni,
  setDefaultRuntimePackage,
  uninstallRuntimePackage,
  type RuntimeIni,
  type RuntimePackage,
  type RuntimeProgress,
} from "@/lib/lair/api"
import { useLair } from "@/lib/lair/store"
import type { RuntimeKind } from "@/lib/lair/types"

export type RuntimeRow = {
  version: string
  installed: boolean
  isDefault: boolean
  latest?: string
  build?: number
  size?: number
  published?: string
  lts?: boolean
  prerelease?: boolean
  yanked?: string | null
}

function runtimeError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

function runtimeLabel(kind: RuntimeKind) {
  if (kind === "php") {
    return "PHP"
  }

  if (kind === "node") {
    return "Node.js"
  }

  return "FrankenPHP"
}

function compareVersions(a: string, b: string) {
  const split = (value: string) => {
    const numeric = value.match(/^[\d.]*/)?.[0] ?? ""
    return {
      numbers: numeric.split(".").filter(Boolean).map(Number),
      suffix: value.slice(numeric.length).toLowerCase(),
    }
  }

  const left = split(a)
  const right = split(b)
  const length = Math.max(left.numbers.length, right.numbers.length)

  for (let index = 0; index < length; index += 1) {
    const difference =
      (left.numbers[index] ?? 0) - (right.numbers[index] ?? 0)
    if (difference !== 0) {
      return difference
    }
  }

  if (!left.suffix && !right.suffix) {
    return 0
  }

  if (!left.suffix) {
    return 1
  }

  if (!right.suffix) {
    return -1
  }

  return left.suffix.localeCompare(right.suffix)
}

function minorOf(version: string) {
  return version.split(".").slice(0, 2).join(".")
}

/**
 * Lists the runtime versions published in the signed manifest of the selected
 * channel and installs them through the Rust backend. Falls back to the mock
 * store when the UI runs in a plain browser.
 */
export function useRuntimeManager(kind: RuntimeKind) {
  const {
    config,
    php,
    node,
    frankenphp,
    installRuntime,
    uninstallRuntime,
    updateRuntime,
    setDefaultRuntime,
  } = useLair()

  const mockRuntimes = kind === "php" ? php : kind === "node" ? node : frankenphp
  const label = runtimeLabel(kind)

  const [versions, setVersions] = useState<RuntimePackage[]>([])
  const [installed, setInstalled] = useState<string[]>([])
  const [defaultVersion, setDefaultVersion] = useState<string | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  const [progress, setProgress] = useState<RuntimeProgress | null>(null)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    setLoading(true)

    try {
      const [list, state] = await Promise.all([
        fetchRuntimeVersions(kind, config.updateChannel),
        fetchInstalledRuntimes(kind),
      ])
      setVersions(list)
      setInstalled(state.installed)
      setDefaultVersion(state.default)
      setError(null)
    } catch (cause) {
      setError(runtimeError(cause))
    } finally {
      setLoading(false)
    }
  }, [config.updateChannel, kind])

  useEffect(() => {
    if (!runningInTauri) {
      return
    }

    let cancelled = false

    void (async () => {
      try {
        const [list, state] = await Promise.all([
          fetchRuntimeVersions(kind, config.updateChannel),
          fetchInstalledRuntimes(kind),
        ])

        if (cancelled) {
          return
        }

        setVersions(list)
        setInstalled(state.installed)
        setDefaultVersion(state.default)
        setError(null)
      } catch (cause) {
        if (!cancelled) {
          setError(runtimeError(cause))
        }
      }
    })()

    return () => {
      cancelled = true
    }
  }, [config.updateChannel, kind])

  useEffect(() => {
    if (!runningInTauri) {
      return
    }

    let active = true
    let unlisten: (() => void) | undefined

    void listenRuntimeProgress((event) => {
      if (event.kind === kind) {
        setProgress(event)
      }
    }).then((stop) => {
      if (active) {
        unlisten = stop
      } else {
        stop()
      }
    })

    return () => {
      active = false
      unlisten?.()
    }
  }, [kind])

  const rows = useMemo<RuntimeRow[]>(() => {
    if (!runningInTauri) {
      return mockRuntimes.map((runtime) => ({
        version: runtime.version,
        installed: runtime.installed,
        isDefault: runtime.isDefault,
        latest: runtime.latest,
        build: runtime.build,
        size: runtime.size,
        published: runtime.published,
        lts: runtime.lts,
        prerelease: runtime.prerelease,
        yanked: runtime.yanked,
      }))
    }

    const newestByMinor = new Map<string, string>()

    for (const entry of versions) {
      const minor = minorOf(entry.version)
      const current = newestByMinor.get(minor)

      if (!current || compareVersions(entry.version, current) > 0) {
        newestByMinor.set(minor, entry.version)
      }
    }

    return versions.map((entry) => {
      const newest = newestByMinor.get(minorOf(entry.version))
      const latest =
        installed.includes(entry.version) &&
        newest &&
        compareVersions(newest, entry.version) > 0
          ? newest
          : undefined

      return {
        version: entry.version,
        installed: installed.includes(entry.version),
        isDefault: defaultVersion === entry.version,
        latest,
        build: entry.build,
        size: entry.size,
        published: entry.published,
        lts: entry.lts,
        prerelease: entry.prerelease,
        yanked: entry.yanked,
      }
    })
  }, [defaultVersion, installed, mockRuntimes, versions])

  const install = useCallback(
    async (version: string) => {
      if (!runningInTauri) {
        installRuntime(kind, version)
        toast.success(`${label} ${version} installed`)
        return
      }

      setBusy(version)

      try {
        await installRuntimePackage(kind, version, config.updateChannel)
        toast.success(`${label} ${version} installed`)
        await refresh()
      } catch (cause) {
        toast.error("Install failed", { description: runtimeError(cause) })
      } finally {
        setBusy(null)
        setProgress(null)
      }
    },
    [config.updateChannel, installRuntime, kind, label, refresh]
  )

  const uninstall = useCallback(
    async (version: string) => {
      if (!runningInTauri) {
        uninstallRuntime(kind, version)
        toast.success(`${label} ${version} uninstalled`)
        return
      }

      setBusy(version)

      try {
        await uninstallRuntimePackage(kind, version)
        toast.success(`${label} ${version} uninstalled`)
        await refresh()
      } catch (cause) {
        toast.error("Uninstall failed", { description: runtimeError(cause) })
      } finally {
        setBusy(null)
      }
    },
    [kind, label, refresh, uninstallRuntime]
  )

  const makeDefault = useCallback(
    async (version: string) => {
      if (!runningInTauri) {
        setDefaultRuntime(kind, version)
        toast.success(`${label} ${version} is now the default`)
        return
      }

      setBusy(version)

      try {
        await setDefaultRuntimePackage(kind, version)
        toast.success(`${label} ${version} is now the default`)
        await refresh()
      } catch (cause) {
        toast.error("Could not set default", {
          description: runtimeError(cause),
        })
      } finally {
        setBusy(null)
      }
    },
    [kind, label, refresh, setDefaultRuntime]
  )

  const update = useCallback(
    async (version: string, latest: string) => {
      if (!runningInTauri) {
        updateRuntime(kind, version)
        toast.success(`${label} updated`, {
          description: `${version} → ${latest}`,
        })
        return
      }

      setBusy(version)

      try {
        await installRuntimePackage(kind, latest, config.updateChannel)

        if (defaultVersion === version) {
          await setDefaultRuntimePackage(kind, latest)
        }

        await uninstallRuntimePackage(kind, version)
        toast.success(`${label} updated`, {
          description: `${version} → ${latest}`,
        })
        await refresh()
      } catch (cause) {
        toast.error("Update failed", { description: runtimeError(cause) })
      } finally {
        setBusy(null)
        setProgress(null)
      }
    },
    [
      config.updateChannel,
      defaultVersion,
      kind,
      label,
      refresh,
      updateRuntime,
    ]
  )

  const defaultRow = rows.find((row) => row.isDefault)

  return {
    rows,
    defaultVersion: defaultRow?.version ?? null,
    loading,
    error,
    busy,
    progress,
    refresh,
    install,
    uninstall,
    makeDefault,
    update,
    isLive: runningInTauri,
  }
}

/**
 * Reads and edits one installed runtime's php.ini (kept under the app's
 * config folder, so it survives reinstalls) and opens it with the system
 * editor.
 */
export function useRuntimeIni(kind: RuntimeKind, version: string | null) {
  const [ini, setIni] = useState<RuntimeIni | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)

  const reload = useCallback(async () => {
    if (!runningInTauri || !version) {
      setIni(null)
      return
    }

    try {
      setIni(await fetchRuntimeIni(kind, version))
      setError(null)
    } catch (cause) {
      setError(runtimeError(cause))
    }
  }, [kind, version])

  useEffect(() => {
    void reload()
  }, [reload])

  const save = useCallback(
    async (
      memoryLimit: string,
      maxExecutionTime: string,
      uploadMaxFilesize: string,
      postMaxSize: string
    ) => {
      if (!version) {
        return
      }

      setSaving(true)

      try {
        setIni(
          await saveRuntimeIni(
            kind,
            version,
            memoryLimit,
            maxExecutionTime,
            uploadMaxFilesize,
            postMaxSize
          )
        )
        setError(null)
      } catch (cause) {
        setError(runtimeError(cause))
      } finally {
        setSaving(false)
      }
    },
    [kind, version]
  )

  const openFile = useCallback(async () => {
    if (!version) {
      return
    }

    try {
      await openRuntimeIni(kind, version)
    } catch (cause) {
      setError(runtimeError(cause))
    }
  }, [kind, version])

  const openFolder = useCallback(async () => {
    if (!version) {
      return
    }

    try {
      await revealRuntimeIni(kind, version)
    } catch (cause) {
      setError(runtimeError(cause))
    }
  }, [kind, version])

  return { ini, error, saving, save, openFile, openFolder, reload }
}
