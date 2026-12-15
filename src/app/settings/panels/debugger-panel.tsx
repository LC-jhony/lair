import { useState } from "react"
import {
  BugIcon,
  KeyRoundIcon,
  PlusIcon,
  SquareIcon,
  Trash2Icon,
  ZapIcon,
} from "lucide-react"
import { toast } from "sonner"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useDebugger } from "@/hooks/use-local-tools"
import { useDaemon } from "@/hooks/use-server"
import { useT } from "@/lib/i18n"

import { StatTile } from "../components/stat-tile"
import {
  DaemonOffline,
  FieldList,
  FieldRow,
  PanelHeader,
  SettingsSection,
  SettingsSelect,
  StatusDot,
} from "../components/settings-primitives"

const ideOptions = [
  { value: "PhpStorm", label: "PhpStorm" },
  { value: "VS Code", label: "VS Code" },
  { value: "Zed", label: "Zed" },
  { value: "Neovim", label: "Neovim" },
]

export function DebuggerPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const debuggerTool = useDebugger()
  const debuggerState = debuggerTool.state
  const [file, setFile] = useState("")
  const [line, setLine] = useState("")
  const [query, setQuery] = useState("")

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("debugger.title")}
          description={t("debugger.desc_offline")}
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  function add() {
    if (!file.trim() || !line.trim()) {
      return
    }

    debuggerTool.addBreakpoint(file.trim(), Number(line))
    setFile("")
    setLine("")
    toast.success(t("debugger.bp_added"))
  }

  const sessions = debuggerTool.status.sessions
  const visibleBreakpoints = debuggerState.breakpoints.filter(
    (breakpoint) =>
      !query || breakpoint.file.toLowerCase().includes(query.toLowerCase())
  )

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title={t("debugger.title")}
        description={t("debugger.desc")}
        actions={
          <Button
            variant={debuggerTool.status.listening ? "warning" : "success"}
            size="sm"
            onClick={() =>
              debuggerTool.status.listening
                ? void debuggerTool.unlisten()
                : void debuggerTool.listen()
            }
          >
            <ZapIcon />
            {debuggerTool.status.listening
              ? t("debugger.stop_listener")
              : t("debugger.listen")}
          </Button>
        }
      />

      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <StatTile
          label={t("debugger.xdebug")}
          value={
            debuggerState.xdebugVersion
              ? `PHP ${debuggerState.xdebugVersion}`
              : t("debugger.not_detected")
          }
        />
        <StatTile
          label={t("debugger.listener")}
          value={debuggerTool.status.listening ?? t("debugger.off")}
        />
        <StatTile label={t("debugger.sessions")} value={sessions.length} />
        <StatTile
          label={t("debugger.breakpoints")}
          value={debuggerState.breakpoints.length}
        />
      </div>

      <div className="grid items-start gap-4 xl:grid-cols-2">
        <SettingsSection
          title={t("debugger.xdebug")}
          description={t("debugger.xdebug_desc")}
        >
          {debuggerState.xdebugVersion ? (
            <FieldList>
              <FieldRow
                label={t("debugger.version")}
                description={t("debugger.version_desc")}
              >
                <Badge variant="secondary" className="font-mono">
                  {debuggerState.xdebugVersion}
                </Badge>
              </FieldRow>
              <FieldRow
                label={t("debugger.enabled")}
                description={t("debugger.enabled_desc")}
              >
                <Switch
                  checked={debuggerState.enabled}
                  onCheckedChange={(checked) => {
                    debuggerTool.patch({ enabled: checked })
                    toast.success(
                      checked
                        ? t("debugger.xdebug_enabled")
                        : t("debugger.xdebug_disabled")
                    )
                  }}
                  aria-label={t("debugger.toggle_xdebug")}
                />
              </FieldRow>
            </FieldList>
          ) : (
            <Alert variant="warning">
              <BugIcon />
              <AlertTitle>{t("debugger.not_detected_title")}</AlertTitle>
              <AlertDescription>
                {t("debugger.not_detected_text")}
              </AlertDescription>
            </Alert>
          )}
        </SettingsSection>

        <SettingsSection
          title={t("debugger.ide_connection")}
          description={t("debugger.ide_desc")}
        >
          <FieldList>
            <FieldRow label={t("debugger.ide")}>
              <SettingsSelect
                value={debuggerState.ide}
                onValueChange={(value) => debuggerTool.patch({ ide: value })}
                options={ideOptions}
              />
            </FieldRow>
            <FieldRow label={t("debugger.port")} htmlFor="xdebug-port">
              <Input
                id="xdebug-port"
                type="number"
                value={debuggerState.port}
                onChange={(event) =>
                  debuggerTool.patch({ port: Number(event.target.value) })
                }
                className="w-24 font-mono"
              />
            </FieldRow>
            <FieldRow
              label={t("debugger.status")}
              description={t("debugger.status_desc")}
            >
              <StatusDot
                tone={debuggerTool.status.listening ? "success" : "muted"}
              />
              <span className="font-mono text-sm">
                {debuggerTool.status.listening ?? t("debugger.not_listening")}
              </span>
            </FieldRow>
          </FieldList>

          {sessions.length > 0 ? (
            <div className="mt-3 flex flex-col gap-2">
              {sessions.map((session) => (
                <div key={session.id} className="rounded-lg border px-3 py-2">
                  <div className="flex items-center gap-2">
                    <StatusDot
                      tone={session.status === "break" ? "success" : "warning"}
                      pulse={session.status === "running"}
                    />
                    <span className="min-w-0 flex-1 truncate font-mono text-xs">
                      {session.file}
                    </span>
                    <Badge variant="secondary">{session.status}</Badge>
                    {session.line ? (
                      <span className="font-mono text-xs text-muted-foreground">
                        :{session.line}
                      </span>
                    ) : null}
                  </div>
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {[
                      ["run", t("debugger.run")],
                      ["step_over", t("debugger.step_over")],
                      ["step_into", t("debugger.step_into")],
                      ["step_out", t("debugger.step_out")],
                    ].map(([action, label]) => (
                      <Button
                        key={action}
                        size="sm"
                        variant={action === "run" ? "success" : "info"}
                        onClick={() =>
                          void debuggerTool.resume(session.id, action)
                        }
                      >
                        {label}
                      </Button>
                    ))}
                    <Button
                      size="sm"
                      variant="destructive"
                      onClick={() => void debuggerTool.resume(session.id, "stop")}
                    >
                      <SquareIcon />
                      {t("general.stop")}
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <p className="mt-3 text-xs text-muted-foreground">
              {t("debugger.no_session")}
            </p>
          )}
        </SettingsSection>
      </div>

      <SettingsSection
        title={t("debugger.breakpoints")}
        description={t("debugger.bp_desc")}
        action={
          <Input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("debugger.search_bp")}
            className="h-7 w-44 font-mono text-xs"
          />
        }
      >
        <div className="flex flex-col gap-2">
          {visibleBreakpoints.map((breakpoint) => (
            <div
              key={breakpoint.id}
              className="flex items-center gap-2 rounded-lg border px-3 py-2"
            >
              <KeyRoundIcon className="size-4 shrink-0 text-amber-500" />
              <span className="min-w-0 flex-1 truncate font-mono text-xs">
                {breakpoint.file}:{breakpoint.line}
              </span>
              <Switch
                checked={breakpoint.enabled}
                onCheckedChange={() =>
                  debuggerTool.toggleBreakpoint(breakpoint.id)
                }
                aria-label={t("debugger.toggle_bp")}
              />
              <Button
                size="icon-sm"
                variant="destructive"
                aria-label={t("debugger.remove_bp")}
                onClick={() => {
                  debuggerTool.removeBreakpoint(breakpoint.id)
                  toast.success(t("debugger.bp_removed"))
                }}
              >
                <Trash2Icon />
              </Button>
            </div>
          ))}
          {visibleBreakpoints.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {query ? t("debugger.no_bp_match") : t("debugger.no_bp")}
            </p>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Input
              value={file}
              onChange={(event) => setFile(event.target.value)}
              placeholder="app/Services/CartService.php"
              className="h-7 flex-1 font-mono text-xs"
            />
            <Input
              value={line}
              onChange={(event) => setLine(event.target.value)}
              placeholder="48"
              className="h-7 w-20 font-mono text-xs"
            />
            <Button
              size="sm"
              variant="success"
              onClick={add}
              disabled={!file.trim() || !line.trim()}
            >
              <PlusIcon />
              {t("general.add")}
            </Button>
          </div>
        </div>
      </SettingsSection>
    </div>
  )
}
