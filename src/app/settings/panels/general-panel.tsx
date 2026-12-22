import { useEffect, useState } from "react"
import {
  AlertTriangleIcon,
  FolderOpenIcon,
} from "lucide-react"
import { toast } from "sonner"

import { useTheme } from "@/components/theme-provider"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useAppVersions } from "@/hooks/use-local-tools"
import { useDaemon } from "@/hooks/use-server"
import { useSettings } from "@/hooks/use-settings"

import {
  FieldList,
  FieldRow,
  PanelHeader,
  SettingsSection,
  SettingsSelect,
  StatusDot,
} from "../components/settings-primitives"
import { UpdateButton } from "../components/update-button"

import { LANGUAGES, useT } from "@/lib/i18n"

const languageOptions = [...LANGUAGES]

export function GeneralPanel() {
  const t = useT()
  const { daemonRunning, setDaemonRunning } = useDaemon()
  const { config, save } = useSettings()
  const versions = useAppVersions()
  const { theme, setTheme } = useTheme()
  const [domain, setDomain] = useState(config.domain)
  const [httpPort, setHttpPort] = useState(String(config.httpPort))
  const [httpsPort, setHttpsPort] = useState(String(config.httpsPort))

  const themeOptions = [
    { value: "system", label: t("general.theme.system") },
    { value: "light", label: t("general.theme.light") },
    { value: "dark", label: t("general.theme.dark") },
  ]

  const channelOptions = [
    { value: "stable", label: t("general.channel.stable") },
    { value: "beta", label: t("general.channel.beta") },
    { value: "experimental", label: t("general.channel.experimental") },
  ]

  useEffect(() => {
    setDomain(config.domain)
  }, [config.domain])

  useEffect(() => {
    setHttpPort(String(config.httpPort))
  }, [config.httpPort])

  useEffect(() => {
    setHttpsPort(String(config.httpsPort))
  }, [config.httpsPort])

  function savePort(which: "httpPort" | "httpsPort", raw: string) {
    const port = Number.parseInt(raw, 10)

    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      toast.error(t("general.invalid_port"))
      setHttpPort(String(config.httpPort))
      setHttpsPort(String(config.httpsPort))
      return
    }

    if (port !== config[which]) {
      void save(which === "httpPort" ? { httpPort: port } : { httpsPort: port })
    }
  }

  async function revealDataDir() {
    try {
      const { revealItemInDir } = await import("@tauri-apps/plugin-opener")
      await revealItemInDir(config.dataDir)
    } catch (cause) {
      toast.error(t("general.open_folder_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title={t("general.title")}
        description={t("general.description")}
      />

      {!daemonRunning ? (
        <Alert variant="warning">
          <AlertTriangleIcon />
          <AlertTitle>{t("general.daemon_stopped")}</AlertTitle>
          <AlertDescription>
            {t("general.daemon_stopped_text")}{" "}
            <button
              className="font-medium underline underline-offset-2"
              onClick={() => setDaemonRunning(true)}
            >
              {t("general.start_lair")}
            </button>
          </AlertDescription>
        </Alert>
      ) : null}

      <SettingsSection
        title={t("general.section.daemon")}
        description={t("general.section.daemon_desc")}
      >
        <FieldList>
          <FieldRow
            label={t("general.status")}
            description={
              daemonRunning
                ? t("general.status_running_desc")
                : t("general.status_stopped_desc")
            }
          >
            <StatusDot tone={daemonRunning ? "success" : "muted"} />
            <span className="text-sm">
              {daemonRunning ? t("general.running") : t("general.stopped")}
            </span>
            <Button
              variant={daemonRunning ? "warning" : "success"}
              size="sm"
              onClick={() => setDaemonRunning(!daemonRunning)}
            >
              {daemonRunning ? t("general.stop") : t("general.start")}
            </Button>
          </FieldRow>
          <FieldRow
            label={t("general.domain")}
            description={t("general.domain_desc", { domain: config.domain })}
            htmlFor="lair-domain"
          >
            <Input
              id="lair-domain"
              value={domain}
              onChange={(event) => setDomain(event.target.value)}
              onBlur={() => {
                if (domain.trim() !== config.domain) {
                  void save({ domain: domain.trim() || ".test" })
                }
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.currentTarget.blur()
                }
              }}
              className="w-24 text-center font-mono"
            />
            <span className="font-mono text-xs text-muted-foreground">
              acme{config.domain}
            </span>
          </FieldRow>
          <FieldRow
            label={t("general.http_port")}
            description={t("general.http_port_desc")}
            htmlFor="lair-http-port"
          >
            <Input
              id="lair-http-port"
              type="number"
              min={1}
              max={65535}
              value={httpPort}
              onChange={(event) => setHttpPort(event.target.value)}
              onBlur={() => savePort("httpPort", httpPort)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.currentTarget.blur()
                }
              }}
              className="w-24 text-center font-mono"
            />
          </FieldRow>
          <FieldRow
            label={t("general.https_port")}
            description={t("general.https_port_desc")}
            htmlFor="lair-https-port"
          >
            <Input
              id="lair-https-port"
              type="number"
              min={1}
              max={65535}
              value={httpsPort}
              onChange={(event) => setHttpsPort(event.target.value)}
              onBlur={() => savePort("httpsPort", httpsPort)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.currentTarget.blur()
                }
              }}
              className="w-24 text-center font-mono"
            />
          </FieldRow>
          <FieldRow
            label={t("general.data_folder")}
            description={t("general.data_folder_desc")}
          >
            <span className="max-w-64 truncate font-mono text-xs text-muted-foreground">
              {config.dataDir}
            </span>
            <Button
              variant="info"
              size="sm"
              onClick={() => void revealDataDir()}
            >
              <FolderOpenIcon />
              {t("general.reveal")}
            </Button>
          </FieldRow>
          <FieldRow
            label={t("general.open_at_login")}
            description={t("general.open_at_login_desc")}
            htmlFor="lair-login"
          >
            <Switch
              id="lair-login"
              checked={config.openAtLogin}
              onCheckedChange={(checked) => void save({ openAtLogin: checked })}
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection
        title={t("general.section.updates")}
        description={t("general.installed", { version: versions.lair })}
        action={<UpdateButton />}
      >
        <FieldList>
          <FieldRow
            label={t("general.update_channel")}
            description={t("general.update_channel_desc")}
          >
            <SettingsSelect
              value={config.updateChannel}
              onValueChange={(value) =>
                void save({
                  updateChannel: value as "stable" | "beta" | "experimental",
                })
              }
              options={channelOptions}
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>

      <SettingsSection title={t("general.appearance")}>
        <FieldList>
          <FieldRow label={t("general.theme")} htmlFor="lair-theme">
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
            label={t("general.language")}
            description={t("general.language_desc")}
            htmlFor="lair-language"
          >
            <SettingsSelect
              id="lair-language"
              value={config.language}
              onValueChange={(value) => void save({ language: value })}
              options={languageOptions}
            />
          </FieldRow>
        </FieldList>
      </SettingsSection>
    </div>
  )
}
