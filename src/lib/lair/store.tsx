import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react"

import { createInitialState } from "./mock-data"
import type {
  Breakpoint,
  DebuggerState,
  LairConfig,
  LairState,
  MailSettings,
  ManagedRuntime,
  Proxy,
  RuntimeKind,
  Service,
  Site,
  WorktreeDatabase,
} from "./types"

type SiteInput = {
  name: string
  path: string
}

type ProxyInput = {
  name: string
  target: string
}

type LairActions = {
  setDaemonRunning: (running: boolean) => void
  updateConfig: (patch: Partial<LairConfig>) => void
  addProjectFolder: (folder: string) => void
  removeProjectFolder: (folder: string) => void
  addSite: (input: SiteInput) => string
  removeSite: (id: string) => void
  updateSite: (id: string, patch: Partial<Site>) => void
  addWorktree: (siteId: string) => void
  removeWorktree: (siteId: string, worktreeId: string) => void
  setWorktreeDatabase: (
    siteId: string,
    worktreeId: string,
    database: WorktreeDatabase
  ) => void
  addProxy: (siteId: string, input: ProxyInput) => void
  removeProxy: (siteId: string, proxyId: string) => void
  installRuntime: (kind: RuntimeKind, version: string) => void
  uninstallRuntime: (kind: RuntimeKind, version: string) => void
  updateRuntime: (kind: RuntimeKind, version: string) => void
  setDefaultRuntime: (kind: RuntimeKind, version: string) => void
  toggleService: (id: string) => void
  updateService: (id: string) => void
  toggleServiceExtension: (serviceId: string, extension: string) => void
  updateMailSettings: (patch: Partial<MailSettings>) => void
  updateDebugger: (patch: Partial<DebuggerState>) => void
  toggleBreakpoint: (id: string) => void
  removeBreakpoint: (id: string) => void
  addBreakpoint: (file: string, line: number) => void
  clearDumps: () => void
  clearLogs: () => void
}

type LairContextValue = LairState & LairActions

const LairContext = createContext<LairContextValue | null>(null)

let idCounter = 0

function createId(prefix: string) {
  idCounter += 1
  return `${prefix}-${Date.now().toString(36)}-${idCounter}`
}

function slugify(value: string) {
  return (
    value
      .toLowerCase()
      .trim()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "") || "site"
  )
}

function mutateRuntimeList(
  list: ManagedRuntime[],
  version: string,
  mutate: (runtime: ManagedRuntime) => ManagedRuntime
) {
  return list.map((runtime) =>
    runtime.version === version ? mutate(runtime) : runtime
  )
}

export function LairProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<LairState>(createInitialState)

  const setDaemonRunning = useCallback((running: boolean) => {
    setState((current) => ({ ...current, daemonRunning: running }))
  }, [])

  const updateConfig = useCallback((patch: Partial<LairConfig>) => {
    setState((current) => ({
      ...current,
      config: { ...current.config, ...patch },
    }))
  }, [])

  const addProjectFolder = useCallback((folder: string) => {
    setState((current) =>
      current.config.projectFolders.includes(folder)
        ? current
        : {
            ...current,
            config: {
              ...current.config,
              projectFolders: [...current.config.projectFolders, folder],
            },
          }
    )
  }, [])

  const removeProjectFolder = useCallback((folder: string) => {
    setState((current) => ({
      ...current,
      config: {
        ...current.config,
        projectFolders: current.config.projectFolders.filter(
          (item) => item !== folder
        ),
      },
    }))
  }, [])

  const addSite = useCallback((input: SiteInput) => {
    const id = createId("site")
    const slug = slugify(input.name)
    const phpVersion = "8.4.7"
    const nodeVersion = "22.14.0"

    setState((current) => {
      const defaultPhp =
        current.php.find((runtime) => runtime.isDefault)?.version ?? phpVersion
      const defaultNode =
        current.node.find((runtime) => runtime.isDefault)?.version ?? nodeVersion
      const address = `${slug}${current.config.domain}`

      return {
        ...current,
        sites: [
          ...current.sites,
          {
            id,
            name: input.name,
            path: input.path,
            address,
            domains: [address],
            documentRoot: `${input.path}/public`,
            phpVersion: defaultPhp,
            nodeVersion: defaultNode,
            servedBy: "FrankenPHP",
            reverb: false,
            share: false,
            laravelBoost: false,
            status: "running",
            worktrees: [],
            proxies: [],
          },
        ],
      }
    })

    return id
  }, [])

  const removeSite = useCallback((id: string) => {
    setState((current) => ({
      ...current,
      sites: current.sites.filter((site) => site.id !== id),
    }))
  }, [])

  const updateSite = useCallback((id: string, patch: Partial<Site>) => {
    setState((current) => ({
      ...current,
      sites: current.sites.map((site) =>
        site.id === id ? { ...site, ...patch } : site
      ),
    }))
  }, [])

  const addWorktree = useCallback((siteId: string) => {
    setState((current) => ({
      ...current,
      sites: current.sites.map((site) => {
        if (site.id !== siteId) {
          return site
        }

        const index = site.worktrees.length + 1

        return {
          ...site,
          worktrees: [
            ...site.worktrees,
            {
              id: createId("wt"),
              branch: `feature/worktree-${index}`,
              path: `${site.path}/.worktrees/worktree-${index}`,
              database: "shared",
              status: "stopped",
            },
          ],
        }
      }),
    }))
  }, [])

  const removeWorktree = useCallback((siteId: string, worktreeId: string) => {
    setState((current) => ({
      ...current,
      sites: current.sites.map((site) =>
        site.id === siteId
          ? {
              ...site,
              worktrees: site.worktrees.filter(
                (worktree) => worktree.id !== worktreeId
              ),
            }
          : site
      ),
    }))
  }, [])

  const setWorktreeDatabase = useCallback(
    (siteId: string, worktreeId: string, database: WorktreeDatabase) => {
      setState((current) => ({
        ...current,
        sites: current.sites.map((site) =>
          site.id === siteId
            ? {
                ...site,
                worktrees: site.worktrees.map((worktree) =>
                  worktree.id === worktreeId ? { ...worktree, database } : worktree
                ),
              }
            : site
        ),
      }))
    },
    []
  )

  const addProxy = useCallback((siteId: string, input: ProxyInput) => {
    const proxy: Proxy = {
      id: createId("proxy"),
      name: input.name,
      target: input.target,
    }

    setState((current) => ({
      ...current,
      sites: current.sites.map((site) =>
        site.id === siteId
          ? { ...site, proxies: [...site.proxies, proxy] }
          : site
      ),
    }))
  }, [])

  const removeProxy = useCallback((siteId: string, proxyId: string) => {
    setState((current) => ({
      ...current,
      sites: current.sites.map((site) =>
        site.id === siteId
          ? {
              ...site,
              proxies: site.proxies.filter((proxy) => proxy.id !== proxyId),
            }
          : site
      ),
    }))
  }, [])

  const mutateRuntimes = useCallback(
    (kind: RuntimeKind, mutate: (list: ManagedRuntime[]) => ManagedRuntime[]) => {
      setState((current) => {
        if (kind === "php") {
          return { ...current, php: mutate(current.php) }
        }

        if (kind === "node") {
          return { ...current, node: mutate(current.node) }
        }

        return { ...current, frankenphp: mutate(current.frankenphp) }
      })
    },
    []
  )

  const installRuntime = useCallback(
    (kind: RuntimeKind, version: string) => {
      mutateRuntimes(kind, (list) =>
        mutateRuntimeList(list, version, (runtime) => ({
          ...runtime,
          installed: true,
        }))
      )
    },
    [mutateRuntimes]
  )

  const uninstallRuntime = useCallback(
    (kind: RuntimeKind, version: string) => {
      mutateRuntimes(kind, (list) =>
        mutateRuntimeList(list, version, (runtime) =>
          runtime.isDefault
            ? runtime
            : { ...runtime, installed: false, latest: undefined }
        )
      )
    },
    [mutateRuntimes]
  )

  const updateRuntime = useCallback(
    (kind: RuntimeKind, version: string) => {
      mutateRuntimes(kind, (list) =>
        mutateRuntimeList(list, version, (runtime) =>
          runtime.latest
            ? { ...runtime, version: runtime.latest, latest: undefined }
            : runtime
        )
      )
    },
    [mutateRuntimes]
  )

  const setDefaultRuntime = useCallback(
    (kind: RuntimeKind, version: string) => {
      mutateRuntimes(kind, (list) =>
        list.map((runtime) => ({
          ...runtime,
          isDefault: runtime.version === version && runtime.installed,
        }))
      )
    },
    [mutateRuntimes]
  )

  const toggleService = useCallback((id: string) => {
    setState((current) => ({
      ...current,
      services: current.services.map((service) => {
        if (service.id !== id) {
          return service
        }

        return {
          ...service,
          status: service.status === "running" ? "stopped" : "running",
        } satisfies Service
      }),
    }))
  }, [])

  const updateService = useCallback((id: string) => {
    setState((current) => ({
      ...current,
      services: current.services.map((service) =>
        service.id === id && service.latestVersion
          ? {
              ...service,
              version: service.latestVersion,
              latestVersion: undefined,
            }
          : service
      ),
    }))
  }, [])

  const toggleServiceExtension = useCallback(
    (serviceId: string, extension: string) => {
      setState((current) => ({
        ...current,
        services: current.services.map((service) =>
          service.id === serviceId && service.extensions
            ? {
                ...service,
                extensions: service.extensions.map((item) =>
                  item.name === extension
                    ? { ...item, enabled: !item.enabled }
                    : item
                ),
              }
            : service
        ),
      }))
    },
    []
  )

  const updateMailSettings = useCallback((patch: Partial<MailSettings>) => {
    setState((current) => ({
      ...current,
      mail: {
        ...current.mail,
        settings: { ...current.mail.settings, ...patch },
      },
    }))
  }, [])

  const updateDebugger = useCallback((patch: Partial<DebuggerState>) => {
    setState((current) => ({
      ...current,
      debugger: { ...current.debugger, ...patch },
    }))
  }, [])

  const toggleBreakpoint = useCallback((id: string) => {
    setState((current) => ({
      ...current,
      debugger: {
        ...current.debugger,
        breakpoints: current.debugger.breakpoints.map((breakpoint) =>
          breakpoint.id === id
            ? { ...breakpoint, enabled: !breakpoint.enabled }
            : breakpoint
        ),
      },
    }))
  }, [])

  const removeBreakpoint = useCallback((id: string) => {
    setState((current) => ({
      ...current,
      debugger: {
        ...current.debugger,
        breakpoints: current.debugger.breakpoints.filter(
          (breakpoint) => breakpoint.id !== id
        ),
      },
    }))
  }, [])

  const addBreakpoint = useCallback((file: string, line: number) => {
    const breakpoint: Breakpoint = {
      id: createId("bp"),
      file,
      line,
      enabled: true,
    }

    setState((current) => ({
      ...current,
      debugger: {
        ...current.debugger,
        breakpoints: [...current.debugger.breakpoints, breakpoint],
      },
    }))
  }, [])

  const clearDumps = useCallback(() => {
    setState((current) => ({ ...current, dumps: [] }))
  }, [])

  const clearLogs = useCallback(() => {
    setState((current) => ({ ...current, logs: [] }))
  }, [])

  const value = useMemo<LairContextValue>(
    () => ({
      ...state,
      setDaemonRunning,
      updateConfig,
      addProjectFolder,
      removeProjectFolder,
      addSite,
      removeSite,
      updateSite,
      addWorktree,
      removeWorktree,
      setWorktreeDatabase,
      addProxy,
      removeProxy,
      installRuntime,
      uninstallRuntime,
      updateRuntime,
      setDefaultRuntime,
      toggleService,
      updateService,
      toggleServiceExtension,
      updateMailSettings,
      updateDebugger,
      toggleBreakpoint,
      removeBreakpoint,
      addBreakpoint,
      clearDumps,
      clearLogs,
    }),
    [
      state,
      setDaemonRunning,
      updateConfig,
      addProjectFolder,
      removeProjectFolder,
      addSite,
      removeSite,
      updateSite,
      addWorktree,
      removeWorktree,
      setWorktreeDatabase,
      addProxy,
      removeProxy,
      installRuntime,
      uninstallRuntime,
      updateRuntime,
      setDefaultRuntime,
      toggleService,
      updateService,
      toggleServiceExtension,
      updateMailSettings,
      updateDebugger,
      toggleBreakpoint,
      removeBreakpoint,
      addBreakpoint,
      clearDumps,
      clearLogs,
    ]
  )

  return <LairContext.Provider value={value}>{children}</LairContext.Provider>
}

export function useLair() {
  const context = useContext(LairContext)

  if (!context) {
    throw new Error("useLair must be used within a LairProvider")
  }

  return context
}
