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
  reverbPort?: number
  share: boolean
  shareUrl?: string
  laravelBoost: boolean
  https?: boolean
  http?: boolean
  handlers?: string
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

export type LairConfig = {
  domain: string
  httpPort: number
  httpsPort: number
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

export type LogLevel = "debug" | "info" | "warn" | "error"
