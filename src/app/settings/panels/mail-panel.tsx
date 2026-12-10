import { useState } from "react"
import { MailIcon, Trash2Icon } from "lucide-react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { readMail } from "@/lib/lair/api"
import { useMail } from "@/hooks/use-local-tools"
import { useLair } from "@/lib/lair/store"

import {
  CodeBlock,
  CopyButton,
  DaemonOffline,
  FieldList,
  FieldRow,
  PanelHeader,
  SettingsSection,
} from "../components/settings-primitives"

export function MailPanel() {
  const { mail, daemonRunning, setDaemonRunning, updateMailSettings } =
    useLair()
  const catcher = useMail()
  const [opened, setOpened] = useState<{ path: string; content: string } | null>(
    null
  )

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title="Mail"
          description="The local SMTP server and the mailbox of every app."
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  const envSnippet = `MAIL_MAILER=smtp
MAIL_HOST=${mail.settings.host}
MAIL_PORT=${mail.settings.port}
MAIL_USERNAME=${mail.settings.username}
MAIL_PASSWORD=${mail.settings.password}
MAIL_FROM_ADDRESS="hello@lair.test"`

  async function open(inbox: string) {
    const message = catcher.messages.find((entry) => entry.inbox === inbox)

    if (!message) {
      toast.info("No messages in this inbox yet")
      return
    }

    if (!catcher.isLive) {
      toast.info(`Opening ${inbox}…`)
      return
    }

    try {
      setOpened({ path: message.path, content: await readMail(message.path) })
    } catch (cause) {
      toast.error("Could not open the message", {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <PanelHeader
        title="Mail"
        description="Lair's SMTP server and how a Laravel app sends mail to it."
      />

      <SettingsSection
        title="SMTP server"
        description="Point any app's mailer at this address."
        action={<CopyButton value={envSnippet} label="Copy .env" />}
      >
        <FieldList>
          <FieldRow label="Host" htmlFor="mail-host">
            <Input
              id="mail-host"
              value={mail.settings.host}
              onChange={(event) =>
                updateMailSettings({ host: event.target.value })
              }
              className="w-44 font-mono"
            />
          </FieldRow>
          <FieldRow label="Port" htmlFor="mail-port">
            <Input
              id="mail-port"
              type="number"
              value={mail.settings.port}
              onChange={(event) =>
                updateMailSettings({ port: Number(event.target.value) })
              }
              className="w-24 font-mono"
            />
          </FieldRow>
          <FieldRow label="Username" htmlFor="mail-username">
            <Input
              id="mail-username"
              value={mail.settings.username}
              onChange={(event) =>
                updateMailSettings({ username: event.target.value })
              }
              className="w-44 font-mono"
            />
          </FieldRow>
          <FieldRow label="Password" htmlFor="mail-password">
            <Input
              id="mail-password"
              type="password"
              value={mail.settings.password}
              onChange={(event) =>
                updateMailSettings({ password: event.target.value })
              }
              className="w-44 font-mono"
            />
          </FieldRow>
        </FieldList>
        <div className="mt-4">
          <CodeBlock label=".env" code={envSnippet} />
        </div>

        {catcher.isLive ? (
          <div className="mt-4 flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3">
            <div>
              <p className="text-sm font-medium">Catcher</p>
              <p className="font-mono text-xs text-muted-foreground">
                {catcher.server
                  ? `Listening on ${catcher.server}`
                  : "Not running: start it to catch mail."}
              </p>
            </div>
            <Button
              size="sm"
              variant="outline"
              onClick={() =>
                catcher.server
                  ? void catcher.stop()
                  : void catcher.start(mail.settings.port)
              }
            >
              {catcher.server ? "Stop" : "Start"}
            </Button>
          </div>
        ) : null}
      </SettingsSection>

      <SettingsSection
        title="Mailboxes"
        description="One inbox per app (the SMTP username), created on the first send."
      >
        <div className="divide-y">
          {catcher.inboxes.map((app) => (
            <div
              key={app.name}
              className="flex items-center gap-3 py-2.5 first:pt-0 last:pb-0"
            >
              <MailIcon className="size-4 shrink-0 text-muted-foreground" />
              <div className="min-w-0 flex-1">
                <p className="text-sm font-medium">{app.name}</p>
                <p className="truncate font-mono text-xs text-muted-foreground">
                  {app.address}
                </p>
              </div>
              <Badge variant="secondary">{app.messages} messages</Badge>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void open(app.name)}
              >
                Open
              </Button>
              {catcher.isLive ? (
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={`Clear ${app.name}`}
                  onClick={() => void catcher.clear(app.name)}
                >
                  <Trash2Icon />
                </Button>
              ) : null}
            </div>
          ))}
          {catcher.inboxes.length === 0 ? (
            <p className="py-2 text-xs text-muted-foreground">
              No mail caught yet.
            </p>
          ) : null}
        </div>

        {opened ? (
          <pre className="mt-3 max-h-96 overflow-auto rounded bg-muted/50 p-2 font-mono text-[11px] leading-relaxed">
            {opened.content}
          </pre>
        ) : null}
      </SettingsSection>
    </div>
  )
}
