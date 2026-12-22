import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react"

import type { LairConfig } from "./types"

type LairContextValue = {
  config: LairConfig
  updateConfig: (patch: Partial<LairConfig>) => void
}

const LairContext = createContext<LairContextValue | null>(null)

/**
 * Defaults until the backend answers. They mirror `Settings::default()` in
 * `src-tauri/src/settings.rs`; nothing here stands in for real data.
 */
const DEFAULT_CONFIG: LairConfig = {
  domain: ".test",
  httpPort: 8080,
  httpsPort: 8443,
  dataDir: "~/.local/share/lair",
  openAtLogin: true,
  language: "en",
  updateChannel: "experimental",
  projectFolders: [],
  captureDumps: true,
  setupCompleted: false,
}

export function LairProvider({ children }: { children: ReactNode }) {
  const [config, setConfig] = useState<LairConfig>(DEFAULT_CONFIG)

  const updateConfig = useCallback((patch: Partial<LairConfig>) => {
    setConfig((current) => ({ ...current, ...patch }))
  }, [])

  const value = useMemo<LairContextValue>(
    () => ({ config, updateConfig }),
    [config, updateConfig]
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
