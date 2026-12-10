import { useState } from "react"
import { BugIcon, PlusIcon, Trash2Icon, ZapIcon } from "lucide-react"
import { toast } from "sonner"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useDebugger } from "@/hooks/use-local-tools"
import { useLair } from "@/lib/lair/store"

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
  const { daemonRunning, setDaemonRunning } = useLair()
  const debuggerTool = useDebugger()
  const debuggerState = debuggerTool.state
  const [file, setFile] = useState("")
  const [line, setLine] = useState("")

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="Debugger"
          description="Xdebug detection, IDE connection and breakpoints."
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
    toast.success("Breakpoint added")
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title="Debugger"
        description="Xdebug stays off until you debug, so requests keep their normal speed."
      />

      <SettingsSection
        title="Xdebug"
        description="Detected from the selected PHP version."
      >
        {debuggerState.xdebugVersion ? (
          <FieldList>
            <FieldRow
              label="Version"
              description="Installed with the default PHP runtime."
            >
              <Badge variant="secondary" className="font-mono">
                Xdebug {debuggerState.xdebugVersion}
              </Badge>
            </FieldRow>
            <FieldRow
              label="Enabled"
              description="Xdebug slows every request, so Lair keeps it off until you turn it on."
            >
              <Switch
                checked={debuggerState.enabled}
                onCheckedChange={(checked) => {
                  debuggerTool.patch({ enabled: checked })
                  toast.success(
                    checked ? "Xdebug enabled" : "Xdebug disabled"
                  )
                }}
                aria-label="Toggle Xdebug"
              />
            </FieldRow>
          </FieldList>
        ) : (
          <Alert variant="warning">
            <BugIcon />
            <AlertTitle>Xdebug not detected</AlertTitle>
            <AlertDescription>
              Install Xdebug from the PHP panel to enable step debugging.
            </AlertDescription>
          </Alert>
        )}
      </SettingsSection>

      <SettingsSection
        title="IDE connection"
        description="Where Lair sends debug sessions."
      >
        <FieldList>
          <FieldRow label="IDE">
            <SettingsSelect
              value={debuggerState.ide}
              onValueChange={(value) => debuggerTool.patch({ ide: value })}
              options={ideOptions}
            />
          </FieldRow>
          <FieldRow label="Port" htmlFor="xdebug-port">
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
            label="Xdebug listener"
            description="Lair can receive Xdebug sessions itself: point Xdebug's client_port here."
          >
            <StatusDot
              tone={debuggerTool.status.listening ? "success" : "muted"}
            />
            <span className="font-mono text-sm">
              {debuggerTool.status.listening ?? "Not listening"}
            </span>
            <Button
              variant="outline"
              size="sm"
              onClick={() =>
                debuggerTool.status.listening
                  ? void debuggerTool.unlisten()
                  : void debuggerTool.listen()
              }
            >
              <ZapIcon />
              {debuggerTool.status.listening ? "Stop" : "Listen"}
            </Button>
          </FieldRow>
        </FieldList>

        {debuggerTool.status.sessions.length > 0 ? (
          <div className="mt-3 flex flex-col gap-2">
            {debuggerTool.status.sessions.map((session) => (
              <div key={session.id} className="rounded-lg border px-3 py-2">
                <div className="flex items-center gap-2">
                  <StatusDot
                    tone={session.status === "break" ? "success" : "warning"}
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
                  {["run", "step_over", "step_into", "step_out", "stop"].map(
                    (action) => (
                      <Button
                        key={action}
                        size="sm"
                        variant="outline"
                        onClick={() => void debuggerTool.resume(session.id, action)}
                      >
                        {action.replace("_", " ")}
                      </Button>
                    )
                  )}
                </div>
              </div>
            ))}
          </div>
        ) : null}
      </SettingsSection>

      <SettingsSection
        title="Breakpoints"
        description="Files and lines where execution pauses."
      >
        <div className="flex flex-col gap-2">
          {debuggerState.breakpoints.map((breakpoint) => (
            <div
              key={breakpoint.id}
              className="flex items-center gap-2 rounded-lg border px-3 py-2"
            >
              <BugIcon className="size-4 shrink-0 text-muted-foreground" />
              <span className="min-w-0 flex-1 truncate font-mono text-xs">
                {breakpoint.file}:{breakpoint.line}
              </span>
              <Switch
                checked={breakpoint.enabled}
                onCheckedChange={() =>
                  debuggerTool.toggleBreakpoint(breakpoint.id)
                }
                aria-label="Toggle breakpoint"
              />
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label="Remove breakpoint"
                onClick={() => {
                  debuggerTool.removeBreakpoint(breakpoint.id)
                  toast.success("Breakpoint removed")
                }}
              >
                <Trash2Icon />
              </Button>
            </div>
          ))}
          {debuggerState.breakpoints.length === 0 ? (
            <p className="text-xs text-muted-foreground">No breakpoints yet.</p>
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
              variant="outline"
              onClick={add}
              disabled={!file.trim() || !line.trim()}
            >
              <PlusIcon />
              Add
            </Button>
          </div>
        </div>
      </SettingsSection>
    </div>
  )
}
