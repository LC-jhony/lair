import { useState } from "react"
import {
  CheckIcon,
  CopyIcon,
  MailIcon,
  TerminalIcon,
  Trash2Icon,
  XIcon,
  type LucideIcon,
} from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { useMail } from "@/hooks/use-local-tools"
import { useT } from "@/lib/i18n"
import { readMail, type MailMessage } from "@/lib/lair/api"
import { useLair } from "@/lib/lair/store"

import { DaemonOffline, PanelHeader } from "../components/settings-primitives"

const readerTabs = ["body", "headers", "raw"] as const
type ReaderTab = (typeof readerTabs)[number]

function splitMessage(raw: string) {
  const crlf = raw.indexOf("\r\n\r\n")
  const lf = raw.indexOf("\n\n")

  if (crlf >= 0) {
    return { headers: raw.slice(0, crlf), body: raw.slice(crlf + 4) }
  }

  if (lf >= 0) {
    return { headers: raw.slice(0, lf), body: raw.slice(lf + 2) }
  }

  return { headers: raw, body: "" }
}

function formatDate(value: string) {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString()
}

/** One metric tile of the SMTP card: label and icon, then the value. */
function MailStat({
  label,
  value,
  icon: Icon,
  mono = false,
}: {
  label: string
  value: string | number
  icon: LucideIcon
  mono?: boolean
}) {
  return (
    <div className="rounded-xl border p-3.5">
      <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
        <span className="font-medium">{label}</span>
        <Icon className="size-4 opacity-60" />
      </div>
      <p
        title={String(value)}
        className={cn(
          "mt-3 font-semibold",
          mono
            ? "line-clamp-2 font-mono text-[11px] leading-5 break-all whitespace-pre-line"
            : "truncate text-2xl leading-7"
        )}
      >
        {value}
      </p>
    </div>
  )
}

/** The dashed placeholder both windows show when they have nothing. */
function MailEmpty({ title, text }: { title: string; text: string }) {
  return (
    <div className="flex min-h-48 flex-col items-center justify-center gap-1.5 rounded-lg border border-dashed px-6 py-10 text-center">
      <MailIcon className="size-6 text-muted-foreground/70" />
      <p className="text-sm font-medium">{title}</p>
      <p className="max-w-xs text-xs text-muted-foreground">{text}</p>
    </div>
  )
}

export function MailPanel() {
  const t = useT()
  const { mail, daemonRunning, setDaemonRunning } = useLair()
  const catcher = useMail()
  const [opened, setOpened] = useState<{
    message: MailMessage
    content: string
  } | null>(null)
  const [readerTab, setReaderTab] = useState<ReaderTab>("body")
  const [copied, setCopied] = useState(false)

  if (!daemonRunning) {
    return (
      <div className="flex flex-col gap-6">
        <PanelHeader
          title={t("mail.title")}
          description={t("mail.desc_offline")}
        />
        <DaemonOffline onStart={() => setDaemonRunning(true)} />
      </div>
    )
  }

  // In the browser preview the mock daemon counts as running; in the desktop
  // app the pill follows the real catcher.
  const serverRunning = catcher.isLive ? Boolean(catcher.server) : true
  const listeningPort =
    catcher.server?.split(":").pop() ?? String(mail.settings.port)
  const totalMessages = catcher.inboxes.reduce(
    (total, app) => total + app.messages,
    0
  )

  const envSnippet = `MAIL_MAILER=smtp
MAIL_HOST=${mail.settings.host}
MAIL_PORT=${listeningPort}
MAIL_USERNAME=${mail.settings.username}
MAIL_PASSWORD=${mail.settings.password || "null"}
MAIL_SCHEME=null
MAIL_FROM_ADDRESS=no-reply@lair.test`

  const rows: {
    id: string
    inbox: string
    from: string
    subject: string
    date: string
    message?: MailMessage
  }[] = catcher.isLive
    ? catcher.messages.map((message) => ({
        id: message.id,
        inbox: message.inbox,
        from: message.from,
        subject: message.subject || t("mail.no_subject"),
        date: message.date,
        message,
      }))
    : catcher.inboxes.map((inbox) => ({
        id: inbox.name,
        inbox: inbox.name,
        from: inbox.address,
        subject:
          inbox.messages === 1
            ? t("mail.count_one", { count: inbox.messages })
            : t("mail.count_other", { count: inbox.messages }),
        date: "",
      }))

  async function open(row: (typeof rows)[number]) {
    if (!row.message) {
      toast.info(
        catcher.isLive
          ? t("mail.no_messages_inbox")
          : t("mail.open_desktop_only")
      )
      return
    }

    try {
      setOpened({
        message: row.message,
        content: await readMail(row.message.path),
      })
      setReaderTab("body")
    } catch (cause) {
      toast.error(t("mail.open_failed"), {
        description: cause instanceof Error ? cause.message : String(cause),
      })
    }
  }

  async function clearAll() {
    if (!catcher.isLive) {
      toast.info(t("mail.clear_desktop_only"))
      return
    }

    await catcher.clear("")
    setOpened(null)
  }

  async function copyEnv() {
    try {
      await navigator.clipboard.writeText(envSnippet)
      setCopied(true)
      toast.success(t("common.copied"))
      window.setTimeout(() => setCopied(false), 1500)
    } catch {
      toast.error(t("common.copy_failed"))
    }
  }

  const split = opened ? splitMessage(opened.content) : null

  return (
    <div className="flex flex-col gap-6">
      <Card>
        <CardContent className="space-y-4">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex items-start gap-3">
              <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-muted text-foreground">
                <MailIcon className="size-5" />
              </span>
              <div className="space-y-1">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="font-heading text-base font-semibold">SMTP</h2>
                  <span
                    className={cn(
                      "inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium",
                      serverRunning
                        ? "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
                        : "bg-muted text-muted-foreground"
                    )}
                  >
                    <span
                      className={cn(
                        "size-1.5 rounded-full",
                        serverRunning
                          ? "bg-emerald-500"
                          : "bg-muted-foreground/50"
                      )}
                    />
                    {serverRunning
                      ? t("general.running")
                      : t("general.stopped")}
                  </span>
                </div>
                <p className="text-sm text-muted-foreground">
                  {t("mail.smtp_desc")}
                </p>
              </div>
            </div>
          </div>

          <div className="grid gap-3 sm:grid-cols-3">
            <MailStat
              label={t("mail.smtp_port")}
              value={listeningPort}
              icon={MailIcon}
            />
            <MailStat
              label={t("mail.messages")}
              value={totalMessages}
              icon={MailIcon}
            />
            <MailStat
              label={t("mail.environment")}
              value={envSnippet.split("\n").slice(0, 2).join("\n")}
              icon={TerminalIcon}
              mono
            />
          </div>

          <div className="relative rounded-lg border bg-muted/30">
            <pre className="overflow-x-auto p-3.5 pr-24 font-mono text-[11px] leading-relaxed">
              {envSnippet}
            </pre>
            <Button
              variant="ghost"
              size="sm"
              className="absolute top-2 right-2"
              onClick={() => void copyEnv()}
            >
              {copied ? <CheckIcon /> : <CopyIcon />}
              {t("common.copy")}
            </Button>
          </div>

          <div className="space-y-1 text-xs text-muted-foreground">
            <p>{t("mail.smtp_help")}</p>
            <p className="font-mono">
              {t("mail.catching_on", {
                address: catcher.server ?? `127.0.0.1:${mail.settings.port}`,
              })}
            </p>
          </div>
        </CardContent>
      </Card>

      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.6fr)]">
        <Card>
          <CardHeader>
            <CardTitle>{t("mail.inbox")}</CardTitle>
            <CardAction>
              <Button variant="ghost" size="sm" onClick={() => void clearAll()}>
                <Trash2Icon />
                {t("mail.clear_all")}
              </Button>
            </CardAction>
          </CardHeader>
          <CardContent>
            {rows.length > 0 ? (
              <ul className="max-h-[420px] divide-y overflow-y-auto rounded-lg border">
                {rows.map((row) => (
                  <li key={row.id}>
                    <button
                      onClick={() => void open(row)}
                      className={cn(
                        "flex w-full flex-col gap-1 px-3 py-2.5 text-left transition-colors hover:bg-muted/50",
                        opened?.message.id === row.id && "bg-muted/60"
                      )}
                    >
                      <span className="flex items-center gap-2">
                        <span className="min-w-0 flex-1 truncate text-[13px] font-medium">
                          {row.subject}
                        </span>
                        <Badge variant="secondary" className="shrink-0">
                          {row.inbox}
                        </Badge>
                      </span>
                      <span className="flex items-center gap-2 text-[11px] text-muted-foreground">
                        <span className="min-w-0 flex-1 truncate font-mono">
                          {row.from}
                        </span>
                        {row.date ? (
                          <span className="shrink-0">
                            {formatDate(row.date)}
                          </span>
                        ) : null}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <MailEmpty
                title={t("mail.no_messages")}
                text={t("mail.no_messages_text")}
              />
            )}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>{t("mail.detail")}</CardTitle>
            <CardDescription>{t("mail.detail_desc")}</CardDescription>
          </CardHeader>
          <CardContent>
            {opened && split ? (
              <div className="flex flex-col gap-3">
                <div className="flex items-start gap-2">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-semibold">
                      {opened.message.subject || t("mail.no_subject")}
                    </p>
                    <p className="truncate font-mono text-[11px] text-muted-foreground">
                      {opened.message.from} → {opened.message.to.join(", ")}
                    </p>
                  </div>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={t("mail.close")}
                    onClick={() => setOpened(null)}
                  >
                    <XIcon />
                  </Button>
                </div>
                <div className="flex gap-1">
                  {readerTabs.map((tab) => (
                    <Button
                      key={tab}
                      size="sm"
                      variant={readerTab === tab ? "secondary" : "ghost"}
                      className="capitalize"
                      onClick={() => setReaderTab(tab)}
                    >
                      {tab}
                    </Button>
                  ))}
                </div>
                <pre className="max-h-[360px] overflow-auto rounded-lg border bg-muted/30 p-3 font-mono text-[11px] leading-relaxed">
                  {readerTab === "raw"
                    ? opened.content
                    : readerTab === "headers"
                      ? split.headers
                      : split.body}
                </pre>
              </div>
            ) : (
              <MailEmpty
                title={t("mail.no_selected")}
                text={t("mail.no_selected_text")}
              />
            )}
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
