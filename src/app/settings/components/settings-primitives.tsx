import { useState, type ReactNode } from "react"
import { CheckIcon, CopyIcon, PowerIcon } from "lucide-react"
import { toast } from "sonner"
import { cn } from "cn"

import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { useT } from "@/lib/i18n"

export function PanelHeader({
  title,
  description,
  actions,
}: {
  title: string
  description?: string
  actions?: ReactNode
}) {
  return (
    <header className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
      <div className="space-y-1">
        <h1 className="font-heading text-2xl font-semibold tracking-tight">
          {title}
        </h1>
        {description ? (
          <p className="max-w-2xl text-sm text-muted-foreground">
            {description}
          </p>
        ) : null}
      </div>
      {actions ? (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      ) : null}
    </header>
  )
}

export function SettingsSection({
  title,
  description,
  action,
  children,
  className,
  contentClassName,
}: {
  title: string
  description?: string
  action?: ReactNode
  children: ReactNode
  className?: string
  contentClassName?: string
}) {
  return (
    <Card className={cn("gap-0", className)}>
      <CardHeader className="border-b pb-4">
        <CardTitle>{title}</CardTitle>
        {description ? <CardDescription>{description}</CardDescription> : null}
        {action ? <CardAction>{action}</CardAction> : null}
      </CardHeader>
      <CardContent className={cn("pt-4", contentClassName)}>
        {children}
      </CardContent>
    </Card>
  )
}

export function FieldList({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return <div className={cn("divide-y", className)}>{children}</div>
}

export function FieldRow({
  label,
  description,
  htmlFor,
  children,
  className,
}: {
  label: ReactNode
  description?: ReactNode
  htmlFor?: string
  children: ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        "flex flex-col gap-2 py-3 first:pt-0 last:pb-0 sm:flex-row sm:items-center sm:justify-between sm:gap-6",
        className
      )}
    >
      <div className="min-w-0 space-y-0.5">
        {htmlFor ? (
          <label htmlFor={htmlFor} className="block text-sm font-medium">
            {label}
          </label>
        ) : (
          <span className="block text-sm font-medium">{label}</span>
        )}
        {description ? (
          <p className="text-xs text-muted-foreground">{description}</p>
        ) : null}
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        {children}
      </div>
    </div>
  )
}

const dotTones = {
  success: "bg-emerald-500",
  warning: "bg-amber-500",
  danger: "bg-red-500",
  muted: "bg-muted-foreground/40",
} as const

export function StatusDot({
  tone = "muted",
  pulse = false,
  className,
}: {
  tone?: keyof typeof dotTones
  pulse?: boolean
  className?: string
}) {
  return (
    <span
      aria-hidden
      className={cn(
        "inline-block size-1.5 shrink-0 rounded-full",
        dotTones[tone],
        pulse && "animate-pulse",
        className
      )}
    />
  )
}

export function DaemonOffline({ onStart }: { onStart: () => void }) {
  const t = useT()

  return (
    <div className="flex min-h-80 flex-col items-center justify-center gap-3 rounded-xl border border-dashed p-10 text-center">
      <div className="flex size-10 items-center justify-center rounded-full bg-muted">
        <PowerIcon className="size-5 text-muted-foreground" />
      </div>
      <div className="space-y-1">
        <p className="font-medium">{t("common.daemon_offline_title")}</p>
        <p className="max-w-sm text-sm text-muted-foreground">
          {t("common.daemon_offline_text")}
        </p>
      </div>
      <Button variant="success" onClick={onStart}>
        {t("common.start_lair")}
      </Button>
    </div>
  )
}

export function EmptyState({
  icon,
  title,
  description,
  action,
}: {
  icon?: ReactNode
  title: string
  description?: string
  action?: ReactNode
}) {
  return (
    <div className="flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed px-6 py-10 text-center">
      {icon ? <div className="text-muted-foreground">{icon}</div> : null}
      <p className="text-sm font-medium">{title}</p>
      {description ? (
        <p className="max-w-sm text-xs text-muted-foreground">{description}</p>
      ) : null}
      {action}
    </div>
  )
}

export function CopyButton({
  value,
  label,
  size = "sm",
}: {
  value: string
  label?: string
  size?: "sm" | "default"
}) {
  const t = useT()
  const [copied, setCopied] = useState(false)

  async function copy() {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
      toast.success(t("common.copied"))
      window.setTimeout(() => setCopied(false), 1500)
    } catch {
      toast.error(t("common.copy_failed"))
    }
  }

  return (
    <Button variant="outline" size={size} onClick={copy}>
      {copied ? <CheckIcon /> : <CopyIcon />}
      {label ?? t("common.copy")}
    </Button>
  )
}

export function Mono({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <code
      className={cn(
        "rounded bg-muted px-1.5 py-0.5 font-mono text-[0.8rem] text-foreground",
        className
      )}
    >
      {children}
    </code>
  )
}

export function SettingsSelect({
  value,
  onValueChange,
  options,
  className,
  placeholder,
  id,
}: {
  value: string
  onValueChange: (value: string) => void
  options: { value: string; label: string }[]
  className?: string
  placeholder?: string
  id?: string
}) {
  return (
    <Select
      value={value}
      items={options}
      onValueChange={(next) => onValueChange(String(next))}
    >
      <SelectTrigger id={id} className={cn("w-44", className)}>
        <SelectValue placeholder={placeholder} />
      </SelectTrigger>
      <SelectContent>
        {options.map((option) => (
          <SelectItem key={option.value} value={option.value}>
            {option.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

export function CodeBlock({
  code,
  label,
  className,
}: {
  code: string
  label?: string
  className?: string
}) {
  return (
    <div
      className={cn("overflow-hidden rounded-lg border bg-muted/40", className)}
    >
      <div className="flex items-center justify-between gap-2 border-b px-3 py-1.5">
        <span className="font-mono text-xs text-muted-foreground">
          {label ?? "code"}
        </span>
        <CopyButton value={code} />
      </div>
      <pre className="overflow-x-auto p-3 font-mono text-xs leading-relaxed">
        {code}
      </pre>
    </div>
  )
}
