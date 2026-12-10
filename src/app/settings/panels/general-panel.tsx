import { useState } from "react"
import {
  AlertTriangleIcon,
  FolderIcon,
  PlusIcon,
  RefreshCwIcon,
  XIcon,
} from "lucide-react"
import { toast } from "sonner"

import { useTheme } from "@/components/theme-provider"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useLair } from "@/lib/lair/store"

import {
  FieldList,
  FieldRow,
  PanelHeader,
  SettingsSection,
  SettingsSelect,
  StatusDot,
} from "../components/settings-primitives"

const languageOptions = [
  { value: "en", label: "English" },
  { value: "es", label: "Español" },
  { value: "pt", label: "Português" },
  { value: "de", label: "Deutsch" },
  { value: "ja", label: "日本語" },
]

const themeOptions = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
]

const channelOptions = [
  { value: "stable", label: "Stable" },
  { value: "beta", label: "Beta" },
  { value: "experimental", label: "Experimental" },
]

export function GeneralPanel() {
  const {
    config,
    updateConfig,
    daemonRunning,
    setDaemonRunning,
    addProjectFolder,
    removeProjectFolder,
    versions,
  } = useLair()
  const { theme, setTheme } = useTheme()
  const [folder, setFolder] = useState("")

  function handleAddFolder() {
    const value = folder.trim()

    if (!value) {
      return
    }

    addProjectFolder(value)
    setFolder("")
    toast.success("Project folder added", { description: value })
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title="General"
        description="Global daemon settings, updates, project folders and language."
      />

      {!daemonRunning ? (
        <Alert variant="warning">
          <AlertTriangleIcon />
          <AlertTitle>Lair daemon is stopped</AlertTitle>
          <AlertDescription>
            Most panels stay disabled until the daemon runs.{" "}
            <button
              className="font-medium underline underline-offset-2"
              onClick={() => setDaemonRunning(true)}
            >
              Start Lair
            </button>
          </AlertDescription>
        </Alert>
      ) : null}

      <SettingsSection
        title="Daemon"
        description="How Lair runs on this machine."
      >
        <FieldList>
          <FieldRow
            label="Status"
            description={
              daemonRunning
                ? "Serving sites, services and mail."
                : "Nothing is being served."
            }
          >
            <StatusDot tone={daemonRunning ? "success" : "muted"} />
            <span className="text-sm">
              {daemonRunning ? "Running" : "Stopped"}
            </span>
            <Button
              variant="outline"
              size="sm"
              onClick={() => setDaemonRunning(!daemonRunning)}
            >
              {daemonRunning ? "Stop" : "Start"}
            </Button>
          </FieldRow>
          <FieldRow
            label="Domain"
            description={`Sites are reached at <name>${config.domain}.`}
            htmlFor="lair-domain"
          >
            <Input
              id="lair-domain"
              value={config.domain}
              onChange={(event) => updateConfig({ domain: event.target.value })}
              className="w-24 text-center font-mono"
            />
            <span className="font-mono text-xs text-muted-foreground">
              acme{config.domain}
            </span>
          </FieldRow>
          <FieldRow
            label="Data folder"
            description="Sites, databases, runtimes and certificates live here."
          >
            <span className="max-w-64 truncate font-mono text-xs text-muted-foreground">
              {config.dataDir}
            </span>
            <Button
              variant="outline"
              size="sm"
              onClick={() =>
                toast.info("The folder picker is not wired in this build")
              }
            >
              Change
            </Button>
          </FieldRow>
          <FieldRow
            label="Open at login"
            description="Start Lair when you sign in to this machine."
            htmlFor="lair-login"
          >
            <Switch
              id="lair-login"
              checked={config.openAtLogin}
              onCheckedChange={(checked) =>
                updateConfig({ openAtLogin: checked })
              }
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection
        title="Updates"
        description={`Lair ${versions.lair} is installed.`}
        action={
          <Button
            variant="outline"
            size="sm"
            onClick={() =>
              toast.success("Lair is up to date", {
                description: `You are on the latest ${config.updateChannel} build.`,
              })
            }
          >
            <RefreshCwIcon />
            Check
          </Button>
        }
      >
        <FieldList>
          <FieldRow
            label="Update channel"
            description="Beta receives builds earlier, with more risk."
          >
            <SettingsSelect
              value={config.updateChannel}
              onValueChange={(value) =>
                updateConfig({ updateChannel: value as "stable" | "beta" | "experimental" })
              }
              options={channelOptions}
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection
        title="Projects"
        description="Folders Lair scans when you add sites."
      >
        <div className="flex flex-col gap-3">
          <ul className="flex flex-col gap-2">
            {config.projectFolders.map((projectFolder) => (
              <li
                key={projectFolder}
                className="flex items-center gap-2 rounded-lg border px-3 py-2"
              >
                <FolderIcon className="size-4 shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1 truncate font-mono text-xs">
                  {projectFolder}
                </span>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={`Remove ${projectFolder}`}
                  onClick={() => {
                    removeProjectFolder(projectFolder)
                    toast.success("Project folder removed")
                  }}
                >
                  <XIcon />
                </Button>
              </li>
            ))}
            {config.projectFolders.length === 0 ? (
              <li className="rounded-lg border border-dashed px-3 py-4 text-center text-xs text-muted-foreground">
                No project folders yet.
              </li>
            ) : null}
          </ul>
          <div className="flex gap-2">
            <Input
              value={folder}
              onChange={(event) => setFolder(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  handleAddFolder()
                }
              }}
              placeholder="~/Code/project"
              className="font-mono text-xs"
            />
            <Button
              variant="outline"
              onClick={handleAddFolder}
              disabled={!folder.trim()}
            >
              <PlusIcon />
              Add
            </Button>
          </div>
        </div>
      </SettingsSection>

      <SettingsSection title="Appearance & language">
        <FieldList>
          <FieldRow label="Theme" htmlFor="lair-theme">
            <SettingsSelect
              id="lair-theme"
              value={theme}
              onValueChange={(value) =>
                setTheme(value as "light" | "dark" | "system")
              }
              options={themeOptions}
            />
          </FieldRow>
          <FieldRow
            label="Language"
            description="Used across the app and CLI messages."
            htmlFor="lair-language"
          >
            <SettingsSelect
              id="lair-language"
              value={config.language}
              onValueChange={(value) => updateConfig({ language: value })}
              options={languageOptions}
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>
    </div>
  )
}
