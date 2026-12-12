export type PanelId =
  | "general"
  | "sites"
  | "php"
  | "node"
  | "services"
  | "database"
  | "mail"
  | "dumps"
  | "debugger"
  | "logs"
  | "about"

export type DaemonStatus = "running" | "stopped"

export type RuntimeKind = "php" | "node" | "frankenphp"

export type ManagedRuntime = {
  version: string
  latest?: string
  installed: boolean
  isDefault: boolean
  kind: RuntimeKind
  build?: number
  size?: number
  published?: string
  lts?: boolean
  prerelease?: boolean
  yanked?: string | null
}

export type WorktreeDatabase = "shared" | "copy" | "empty"

export type Worktree = {
  id: string
  branch: string
  path: string
  database: WorktreeDatabase
  status: DaemonStatus
}

export type Proxy = {
  id: string
  name: string
  target: string
}

export type Site = {
  id: string
  name: string
  path: string
  framework?: string
  kind?: string
  address: string
  domains: string[]
  documentRoot: string
  phpVersion: string
  nodeVersion: string
  servedBy: "FrankenPHP" | "PHP-FPM"
  reverb: boolean
  share: boolean
  shareUrl?: string
  laravelBoost: boolean
  https?: boolean
  http?: boolean
  status: DaemonStatus
  worktrees: Worktree[]
  proxies: Proxy[]
}

export type ServiceCategory =
  | "Core"
  | "Database"
  | "Cache & Queue"
  | "Search"
  | "Storage"
  | "Mail"
  | "Debugging"

export type ServiceStatus = "running" | "stopped" | "not-installed"

export type ServiceExtension = {
  name: string
  enabled: boolean
}

export type Service = {
  id: string
  name: string
  category: ServiceCategory
  description: string
  version: string
  latestVersion?: string
  versions?: string[]
  size?: number
  connection?: string
  database?: string
  status: ServiceStatus
  port?: number
  extensions?: ServiceExtension[]
}

export type MailApp = {
  id: string
  name: string
  address: string
  messages: number
}

export type MailSettings = {
  host: string
  port: number
  username: string
  password: string
}

export type LairConfig = {
  domain: string
  dataDir: string
  openAtLogin: boolean
  language: string
  updateChannel: "stable" | "beta" | "experimental"
  projectFolders: string[]
  captureDumps: boolean
  setupCompleted: boolean
}

export type DumpEntryKind = "dump" | "query" | "log" | "view" | "job"

export type DumpEntry = {
  id: string
  kind: DumpEntryKind
  label: string
  content: string
  file?: string
  line?: number
  durationMs?: number
}

export type DumpRequest = {
  id: string
  method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE"
  path: string
  at: string
  durationMs: number
  entries: DumpEntry[]
}

export type Breakpoint = {
  id: string
  file: string
  line: number
  enabled: boolean
}

export type DebuggerState = {
  xdebugVersion: string | null
  enabled: boolean
  ide: string
  port: number
  connected: boolean
  breakpoints: Breakpoint[]
}

export type LogLevel = "debug" | "info" | "warn" | "error"

export type LogEntry = {
  id: string
  at: string
  level: LogLevel
  source: string
  message: string
}

export type AppVersions = {
  lair: string
  daemon: string
  php: string
  node: string
  tauri: string
}

export type LairState = {
  daemonRunning: boolean
  config: LairConfig
  sites: Site[]
  php: ManagedRuntime[]
  node: ManagedRuntime[]
  frankenphp: ManagedRuntime[]
  services: Service[]
  mail: {
    settings: MailSettings
    apps: MailApp[]
  }
  dumps: DumpRequest[]
  debugger: DebuggerState
  logs: LogEntry[]
  versions: AppVersions
}
