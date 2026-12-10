import { Component, type ErrorInfo, type ReactNode } from "react"
import { AlertTriangleIcon } from "lucide-react"

import { Button } from "@/components/ui/button"

type Props = {
  children: ReactNode
  resetKey: string
}

type State = {
  error: Error | null
}

/**
 * Keeps a crashing panel from taking the whole settings window down.
 * Switching panels resets the boundary.
 */
export class PanelErrorBoundary extends Component<Props, State> {
  state: State = { error: null }

  static getDerivedStateFromError(error: Error): State {
    return { error }
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Panel crashed:", error, info.componentStack)
  }

  componentDidUpdate(previous: Props) {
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
            This panel crashed
          </div>
          <p className="mt-1 text-sm text-muted-foreground">
            The rest of the window keeps working. You can switch to another
            panel or try again.
          </p>
          <pre className="mt-3 overflow-x-auto rounded-lg bg-muted p-3 font-mono text-xs whitespace-pre-wrap">
            {this.state.error.message}
          </pre>
          <Button
            className="mt-3"
            variant="outline"
            size="sm"
            onClick={() => this.setState({ error: null })}
          >
            Try again
          </Button>
        </div>
      )
    }

    return this.props.children
  }
}
