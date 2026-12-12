import { Component, type ErrorInfo, type ReactNode } from "react"
import { AlertTriangleIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import { useT } from "@/lib/i18n"

type Props = {
  children: ReactNode
  resetKey: string
}

type BoundaryProps = Props & {
  title: string
  text: string
  retryLabel: string
}

type State = {
  error: Error | null
}

/**
 * Keeps a crashing panel from taking the whole settings window down.
 * Switching panels resets the boundary.
 */
class Boundary extends Component<BoundaryProps, State> {
  state: State = { error: null }

  static getDerivedStateFromError(error: Error): State {
    return { error }
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Panel crashed:", error, info.componentStack)
  }

  componentDidUpdate(previous: BoundaryProps) {
    if (previous.resetKey !== this.props.resetKey && this.state.error) {
      this.setState({ error: null })
    }
  }

  render() {
    if (this.state.error) {
      return (
        <div className="rounded-xl border border-destructive/30 bg-destructive/5 p-6">
          <div className="flex items-center gap-2 text-sm font-medium text-destructive">
            <AlertTriangleIcon className="size-4" />
            {this.props.title}
          </div>
          <p className="mt-1 text-sm text-muted-foreground">{this.props.text}</p>
          <pre className="mt-3 overflow-x-auto rounded-lg bg-muted p-3 font-mono text-xs whitespace-pre-wrap">
            {this.state.error.message}
          </pre>
          <Button
            className="mt-3"
            variant="warning"
            size="sm"
            onClick={() => this.setState({ error: null })}
          >
            {this.props.retryLabel}
          </Button>
        </div>
      )
    }

    return this.props.children
  }
}

export function PanelErrorBoundary(props: Props) {
  const t = useT()

  return (
    <Boundary
      {...props}
      title={t("boundary.title")}
      text={t("boundary.text")}
      retryLabel={t("welcome.retry")}
    />
  )
}
