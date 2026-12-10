import { isTauri } from "@/lib/tauri"

import type { Site } from "./types"

/**
 * Bridge to the Lair daemon.
 *
 * Native Lair clients talk to the daemon's local HTTP API. In this Tauri shell
 * the same calls will be exposed as Tauri commands registered in
 * `src-tauri/src/lib.rs`. Until that bridge exists the UI runs against the mock
 * snapshot in `mock-data.ts`.
 */
export const daemonTransport: "mock" | "tauri" = isTauri() ? "tauri" : "mock"

export async function invokeDaemon<T>(
  command: string,
  args?: Record<string, unknown>
): Promise<T> {
  if (!isTauri()) {
    throw new Error(`Lair daemon command "${command}" is unavailable in mock mode`)
  }

  const { trackedInvoke } = await import("@/lib/tauri")
  return trackedInvoke<T>(command, args)
}

export const runningInTauri = isTauri()

export type RuntimeKindArg = "php" | "node" | "frankenphp"

export type RuntimePackage = {
  version: string
  build: number
  size: number
  published: string
  lts: boolean
  prerelease: boolean
  yanked: string | null
}

export type InstalledRuntimes = {
  installed: string[]
  default: string | null
}

export type RuntimeProgress = {
  kind: RuntimeKindArg
  version: string
  downloaded: number
  total: number
}

export type RuntimeIni = {
  path: string
  directory: string
  memoryLimit: string
  maxExecutionTime: string
  uploadMaxFilesize: string
  postMaxSize: string
}

export const RUNTIME_PROGRESS_EVENT = "runtime://progress"

export function fetchRuntimeVersions(
  kind: RuntimeKindArg,
  channel: string
) {
  return invokeDaemon<RuntimePackage[]>("runtime_versions", { kind, channel })
}

export function fetchInstalledRuntimes(kind: RuntimeKindArg) {
  return invokeDaemon<InstalledRuntimes>("runtime_installed", { kind })
}

export function installRuntimePackage(
  kind: RuntimeKindArg,
  version: string,
  channel: string
) {
  return invokeDaemon<void>("runtime_install", { kind, version, channel })
}

export function uninstallRuntimePackage(
  kind: RuntimeKindArg,
  version: string
) {
  return invokeDaemon<void>("runtime_uninstall", { kind, version })
}

export function setDefaultRuntimePackage(
  kind: RuntimeKindArg,
  version: string
) {
  return invokeDaemon<void>("runtime_set_default", { kind, version })
}

export async function listenRuntimeProgress(
  handler: (progress: RuntimeProgress) => void
) {
  const { listen } = await import("@tauri-apps/api/event")

  return listen<RuntimeProgress>(RUNTIME_PROGRESS_EVENT, (event) =>
    handler(event.payload)
  )
}

export function fetchRuntimeIni(kind: RuntimeKindArg, version: string) {
  return invokeDaemon<RuntimeIni>("runtime_ini_get", { kind, version })
}

export function saveRuntimeIni(
  kind: RuntimeKindArg,
  version: string,
  memoryLimit: string,
  maxExecutionTime: string,
  uploadMaxFilesize: string,
  postMaxSize: string
) {
  return invokeDaemon<RuntimeIni>("runtime_ini_set", {
    kind,
    version,
    memoryLimit,
    maxExecutionTime,
    uploadMaxFilesize,
    postMaxSize,
  })
}

export async function openRuntimeIni(kind: RuntimeKindArg, version: string) {
  const ini = await fetchRuntimeIni(kind, version)
  const { openPath } = await import("@tauri-apps/plugin-opener")
  await openPath(ini.path)
}

export async function revealRuntimeIni(kind: RuntimeKindArg, version: string) {
  const ini = await fetchRuntimeIni(kind, version)
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener")
  await revealItemInDir(ini.path)
}

export type DetectedSite = {
  framework: string
  documentRoot: string
  kind: string
  pinned: string | null
}

export function listSites() {
  return invokeDaemon<Site[]>("sites_list")
}

export function detectSite(path: string) {
  return invokeDaemon<DetectedSite>("site_detect", { path })
}

export function addSite(path: string) {
  return invokeDaemon<Site>("site_add", { path })
}

export function updateSite(site: Site) {
  return invokeDaemon<Site>("site_update", { site })
}

export function removeSite(id: string) {
  return invokeDaemon<void>("site_remove", { id })
}

export type ServiceInfo = {
  id: string
  name: string
  category: string
  description: string
  port: number
  version: string
  latestVersion: string | null
  versions: string[]
  status: "running" | "stopped" | "not-installed"
  size: number
  connection: string
  database: string
}

export function listServices(channel: string) {
  return invokeDaemon<ServiceInfo[]>("services_list", { channel })
}

export function installService(id: string, channel: string, version?: string) {
  return invokeDaemon<void>("service_install", {
    id,
    channel,
    version: version ?? null,
  })
}

export function uninstallService(id: string) {
  return invokeDaemon<void>("service_uninstall", { id })
}

export function setServicePort(id: string, port: number) {
  return invokeDaemon<void>("service_set_port", { id, port })
}

export function startService(id: string) {
  return invokeDaemon<void>("service_start", { id })
}

export function stopService(id: string) {
  return invokeDaemon<void>("service_stop", { id })
}

export type PostgresExtension = {
  name: string
  package: string
  latest: string | null
  installed: string
}

export function listPostgresExtensions(channel: string) {
  return invokeDaemon<PostgresExtension[]>("postgres_extensions", { channel })
}

export function installPostgresExtension(name: string, channel: string) {
  return invokeDaemon<void>("postgres_extension_install", { name, channel })
}

export function removePostgresExtension(name: string) {
  return invokeDaemon<void>("postgres_extension_remove", { name })
}

export type MailMessage = {
  id: string
  inbox: string
  from: string
  to: string[]
  subject: string
  date: string
  size: number
  path: string
}

export function startMailServer(port?: number) {
  return invokeDaemon<string>("mail_start", { port: port ?? null })
}

export function stopMailServer() {
  return invokeDaemon<void>("mail_stop")
}

export function mailStatus() {
  return invokeDaemon<string | null>("mail_status")
}

export function listMail() {
  return invokeDaemon<MailMessage[]>("mail_list")
}

export function readMail(path: string) {
  return invokeDaemon<string>("mail_read", { path })
}

export function clearMail(inbox: string) {
  return invokeDaemon<void>("mail_clear", { inbox })
}

export type CapturedDump = {
  id: string
  method: string
  path: string
  at: string
  durationMs: number
  entries: {
    id: string
    kind: string
    label: string
    content: string
  }[]
}

export function listCapturedDumps() {
  return invokeDaemon<CapturedDump[]>("dumps_list")
}

export function clearCapturedDumps() {
  return invokeDaemon<void>("dumps_clear")
}

export type BreakpointInfo = {
  id: string
  file: string
  line: number
  enabled: boolean
}

export type DebuggerStateInfo = {
  enabled: boolean
  ide: string
  port: number
  breakpoints: BreakpointInfo[]
}

export type DebuggerInfo = {
  state: DebuggerStateInfo
  xdebug: string[]
}

export function getDebugger() {
  return invokeDaemon<DebuggerInfo>("debugger_get")
}

export function saveDebugger(next: DebuggerStateInfo) {
  return invokeDaemon<DebuggerStateInfo>("debugger_save", { next })
}

export function probeDebuggerPort(port: number) {
  return invokeDaemon<boolean>("debugger_probe", { port })
}

export type DebuggerSession = {
  id: string
  file: string
  status: string
  line: number
}

export type DebuggerStatus = {
  listening: string | null
  sessions: DebuggerSession[]
}

export function listenDebugger(port?: number) {
  return invokeDaemon<string>("debugger_listen", { port: port ?? null })
}

export function unlistenDebugger() {
  return invokeDaemon<void>("debugger_unlisten")
}

export function debuggerStatus() {
  return invokeDaemon<DebuggerStatus>("debugger_status")
}

export function resumeDebugger(session: string, action: string) {
  return invokeDaemon<void>("debugger_resume", { session, action })
}

export type LogSource = {
  id: string
  label: string
  path: string
  kind: "lair" | "laravel"
  modified: string | null
}

export type LogRecord = {
  time: string
  env: string
  level: string
  message: string
  details: string
}

export function listLogSources() {
  return invokeDaemon<LogSource[]>("logs_sources")
}

export function readLog(path: string, limit?: number) {
  return invokeDaemon<LogRecord[]>("logs_read", {
    path,
    limit: limit ?? null,
  })
}

export function clearLog(path: string) {
  return invokeDaemon<void>("logs_clear", { path })
}

export type AppVersionsInfo = {
  lair: string
  tauri: string
  php: string
  node: string
  frankenphp: string
  os: string
  dataDir: string
}

export function getAppVersions() {
  return invokeDaemon<AppVersionsInfo>("app_versions")
}
