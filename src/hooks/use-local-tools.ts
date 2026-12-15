import { useCallback, useEffect, useState } from "react"
import { toast } from "sonner"

import {
  clearCapturedDumps,
  clearLog as clearLogFile,
  clearMail,
  debuggerStatus,
  getAppVersions,
  getDebugger,
  listCapturedDumps,
  listLogSources,
  listMail,
  listenDebugger,
  mailStatus,
  probeDebuggerPort,
  readLog,
  resumeDebugger,
  runningInTauri,
  saveDebugger,
  startMailServer,
  stopMailServer,
  unlistenDebugger,
  type AppVersionsInfo,
  type CapturedDump,
  type DebuggerInfo,
  type DebuggerStateInfo,
  type DebuggerStatus,
  type LogRecord,
  type LogSource,
  type MailMessage,
} from "@/lib/lair/api"
import { useT } from "@/lib/i18n"
import type { LogLevel } from "@/lib/lair/types"

function toolError(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause)
}

export type Inbox = { name: string; address: string; messages: number }

/** The SMTP catcher and the caught mail: real in the desktop app. */
export function useMail() {
  const t = useT()
  const [messages, setMessages] = useState<MailMessage[]>([])
  const [server, setServer] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setMessages(await listMail())
      setError(null)
    } catch (cause) {
      setError(toolError(cause))
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  useEffect(() => {
    if (!runningInTauri) {
      return
    }

    void (async () => {
      try {
        setServer(await mailStatus())
      } catch {
        // The panel can still start it by hand.
      }
    })()
  }, [])

  const start = useCallback(
    async (port: number) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      try {
        setServer(await startMailServer(port))
        toast.success("SMTP catcher started")
      } catch (cause) {
        toast.error("Could not start the mail server", {
          description: toolError(cause),
        })
      }
    },
    [t]
  )

  const stop = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("common.desktop_only"))
      return
    }

    try {
      await stopMailServer()
      setServer(null)
    } catch (cause) {
      toast.error("Could not stop the mail server", {
        description: toolError(cause),
      })
    }
  }, [t])

  const clear = useCallback(
    async (inbox: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      try {
        await clearMail(inbox)
        await refresh()
      } catch (cause) {
        toast.error("Could not clear mail", { description: toolError(cause) })
      }
    },
    [refresh, t]
  )

  const inboxes: Inbox[] = Object.entries(
    messages.reduce<Record<string, number>>((counts, message) => {
      counts[message.inbox] = (counts[message.inbox] ?? 0) + 1
      return counts
    }, {})
  ).map(([name, count]) => ({
    name,
    address: `${name}@lair.test`,
    messages: count,
  }))

  return {
    messages,
    inboxes,
    server,
    error,
    start,
    stop,
    clear,
    refresh,
    isLive: runningInTauri,
  }
}

/** Captured dumps, grouped by request: the JSON-lines store of the backend. */
export function useDumpsFeed() {
  const t = useT()
  const [requests, setRequests] = useState<CapturedDump[]>([])

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setRequests(await listCapturedDumps())
    } catch (cause) {
      toast.error("Could not read dumps", { description: toolError(cause) })
    }
  }, [])

  useEffect(() => {
    void refresh()

    if (!runningInTauri) {
      return
    }

    // Dumps arrive from web requests while the panel is open: keep it live.
    const timer = window.setInterval(() => {
      void (async () => {
        try {
          setRequests(await listCapturedDumps())
        } catch {
          // A failed poll keeps the last list.
        }
      })()
    }, 2000)

    return () => window.clearInterval(timer)
  }, [refresh])

  const clear = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("common.desktop_only"))
      return false
    }

    try {
      await clearCapturedDumps()
      await refresh()
      return true
    } catch (cause) {
      toast.error("Could not clear dumps", { description: toolError(cause) })
      return false
    }
  }, [refresh, t])

  return {
    requests,
    clear,
    refresh,
    isLive: runningInTauri,
  }
}

export type DebuggerView = {
  xdebugVersion: string | null
  enabled: boolean
  ide: string
  port: number
  connected: boolean
  breakpoints: { id: string; file: string; line: number; enabled: boolean }[]
}

const EMPTY_DEBUGGER: DebuggerStateInfo = {
  enabled: false,
  ide: "PhpStorm",
  port: 9003,
  breakpoints: [],
}

/** Xdebug detection and the saved debugger settings. */
export function useDebugger() {
  const t = useT()
  const [live, setLive] = useState<DebuggerInfo | null>(null)
  const [status, setStatus] = useState<DebuggerStatus>({
    listening: null,
    sessions: [],
  })

  const refresh = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setLive(await getDebugger())
    } catch (cause) {
      toast.error("Could not read the debugger", {
        description: toolError(cause),
      })
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const refreshStatus = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      setStatus(await debuggerStatus())
    } catch {
      // The panel keeps the last known state.
    }
  }, [])

  useEffect(() => {
    void refreshStatus()

    if (!runningInTauri) {
      return
    }

    const timer = window.setInterval(() => void refreshStatus(), 1500)
    return () => window.clearInterval(timer)
  }, [refreshStatus])

  const state: DebuggerView = runningInTauri
    ? {
        xdebugVersion: live?.xdebug[0] ?? null,
        enabled: live?.state.enabled ?? false,
        ide: live?.state.ide ?? EMPTY_DEBUGGER.ide,
        port: live?.state.port ?? EMPTY_DEBUGGER.port,
        connected: false,
        breakpoints: live?.state.breakpoints ?? [],
      }
    : { ...EMPTY_DEBUGGER, xdebugVersion: null, connected: false }

  const persist = useCallback(
    async (next: DebuggerStateInfo) => {
      try {
        await saveDebugger(next)
        await refresh()
      } catch (cause) {
        toast.error("Could not save the debugger", {
          description: toolError(cause),
        })
      }
    },
    [refresh]
  )

  const patch = useCallback(
    (values: Partial<DebuggerView>) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      const current = live?.state ?? EMPTY_DEBUGGER
      void persist({
        ...current,
        enabled: values.enabled ?? current.enabled,
        ide: values.ide ?? current.ide,
        port: values.port ?? current.port,
        breakpoints: values.breakpoints ?? current.breakpoints,
      })
    },
    [live, persist, t]
  )

  const addBreakpoint = useCallback(
    (file: string, line: number) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      const current = live?.state ?? EMPTY_DEBUGGER
      void persist({
        ...current,
        breakpoints: [
          ...current.breakpoints,
          { id: `bp-${Date.now()}`, file, line, enabled: true },
        ],
      })
    },
    [live, persist, t]
  )

  const removeBreakpoint = useCallback(
    (id: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      const current = live?.state ?? EMPTY_DEBUGGER
      void persist({
        ...current,
        breakpoints: current.breakpoints.filter((entry) => entry.id !== id),
      })
    },
    [live, persist, t]
  )

  const toggleBreakpoint = useCallback(
    (id: string) => {
      if (!runningInTauri) {
        toast.info(t("common.desktop_only"))
        return
      }

      const current = live?.state ?? EMPTY_DEBUGGER
      void persist({
        ...current,
        breakpoints: current.breakpoints.map((entry) =>
          entry.id === id ? { ...entry, enabled: !entry.enabled } : entry
        ),
      })
    },
    [live, persist, t]
  )

  const testConnection = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("common.desktop_only"))
      return
    }

    const port = live?.state.port ?? EMPTY_DEBUGGER.port
    const listening = await probeDebuggerPort(port)
    toast[listening ? "success" : "info"](
      listening
        ? `IDE listening on port ${port}`
        : `Nothing is listening on port ${port} yet`
    )
  }, [live, t])

  const listen = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("common.desktop_only"))
      return
    }

    try {
      const addr = await listenDebugger(live?.state.port ?? EMPTY_DEBUGGER.port)
      toast.success(`Listening for Xdebug on ${addr}`)
      await refreshStatus()
    } catch (cause) {
      toast.error("Could not listen for Xdebug", {
        description: toolError(cause),
      })
    }
  }, [live, refreshStatus, t])

  const unlisten = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("common.desktop_only"))
      return
    }

    try {
      await unlistenDebugger()
      await refreshStatus()
    } catch (cause) {
      toast.error("Could not stop listening", {
        description: toolError(cause),
      })
    }
  }, [refreshStatus, t])

  const resume = useCallback(
    async (session: string, action: string) => {
      try {
        await resumeDebugger(session, action)
        await refreshStatus()
      } catch (cause) {
        toast.error("Could not send the command", {
          description: toolError(cause),
        })
      }
    },
    [refreshStatus]
  )

  return {
    state,
    xdebug: live?.xdebug ?? [],
    patch,
    addBreakpoint,
    removeBreakpoint,
    toggleBreakpoint,
    testConnection,
    status,
    listen,
    unlisten,
    resume,
    refresh,
    isLive: runningInTauri,
  }
}

export type LogView = {
  id: string
  at: string
  level: LogLevel | string
  source: string
  message: string
  details?: string
}

/** The daemon's and sites' log files, read from disk in the desktop app. */
export function useLogs() {
  const t = useT()
  const [sources, setSources] = useState<LogSource[]>([])
  const [selected, setSelected] = useState<string | null>(null)
  const [records, setRecords] = useState<LogRecord[]>([])

  const refreshSources = useCallback(async () => {
    if (!runningInTauri) {
      return
    }

    try {
      const list = await listLogSources()
      setSources(list)
      setSelected((current) =>
        current && list.some((source) => source.path === current)
          ? current
          : (list[0]?.path ?? null)
      )
    } catch (cause) {
      toast.error("Could not read the logs", { description: toolError(cause) })
    }
  }, [])

  useEffect(() => {
    void refreshSources()
  }, [refreshSources])

  // Re-reads the selected file: the panel calls it on a timer to follow it.
  const reload = useCallback(async () => {
    if (!runningInTauri || !selected) {
      return
    }

    try {
      setRecords(await readLog(selected))
    } catch (cause) {
      toast.error("Could not read the log", {
        description: toolError(cause),
      })
    }
  }, [selected])

  useEffect(() => {
    void reload()
  }, [reload])

  const clear = useCallback(async () => {
    if (!runningInTauri) {
      toast.info(t("common.desktop_only"))
      return false
    }

    if (!selected) {
      return false
    }

    try {
      await clearLogFile(selected)
      setRecords(await readLog(selected))
      return true
    } catch (cause) {
      toast.error("Could not clear the log", { description: toolError(cause) })
      return false
    }
  }, [selected, t])

  const entries: LogView[] = records.map((record, index) => ({
    id: `${index}`,
    at: record.time,
    level: record.level,
    source: sources.find((source) => source.path === selected)?.label ?? "lair",
    message: record.message,
    details: record.details,
  }))

  return {
    sources,
    selected,
    setSelected,
    entries,
    clear,
    reload,
    refresh: refreshSources,
    isLive: runningInTauri,
  }
}

/** Real versions of the app and the default runtimes. */
export function useAppVersions() {
  const [live, setLive] = useState<AppVersionsInfo | null>(null)

  useEffect(() => {
    if (!runningInTauri) {
      return
    }

    // Re-read on focus so the panel never shows a version from before an
    // update or a runtime change.
    const refresh = () => {
      void (async () => {
        try {
          setLive(await getAppVersions())
        } catch {
          // The panel still shows what it knows.
        }
      })()
    }

    refresh()
    window.addEventListener("focus", refresh)
    return () => window.removeEventListener("focus", refresh)
  }, [])

  if (!runningInTauri) {
    // The frontend version is known here; the rest comes from the backend.
    return {
      lair: __APP_VERSION__,
      daemon: "…",
      php: "…",
      node: "…",
      tauri: "…",
    }
  }

  // Nothing version-shaped until the backend answers: a placeholder beats a
  // stale number.
  return {
    lair: live?.lair ?? "…",
    daemon: live ? "embedded" : "…",
    php: live?.php ?? "…",
    node: live?.node ?? "…",
    tauri: live?.tauri ?? "…",
  }
}
