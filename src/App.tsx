import { useState, type ReactNode } from "react"

import { LairSettings } from "@/app/settings/lair-settings"
import { WelcomeScreen } from "@/app/welcome/welcome-screen"
import { TooltipProvider } from "@/components/ui/tooltip"
import { useSettings } from "@/hooks/use-settings"
import { restoreLairWindow } from "@/lib/lair/api"
import { LairProvider } from "@/lib/lair/store"
import { I18nProvider } from "@/lib/i18n"

function LairApp() {
  const { config, save, loaded } = useSettings()
  // The welcome screen is done once settings.json says so; dismissing it in
  // this session avoids a flash while the save is in flight.
  const [dismissed, setDismissed] = useState(false)

  let content: ReactNode

  if (!loaded) {
    content = (
      <div className="flex min-h-svh items-center justify-center text-sm text-muted-foreground">
        Loading Lair…
      </div>
    )
  } else if (!config.setupCompleted && !dismissed) {
    content = (
      <WelcomeScreen
        config={config}
        onSave={save}
        onDone={() => {
          setDismissed(true)
          void restoreLairWindow()
          void save({ setupCompleted: true })
        }}
      />
    )
  } else {
    content = <LairSettings />
  }

  return <I18nProvider language={config.language}>{content}</I18nProvider>
}

export default function App() {
  return (
    <LairProvider>
      <TooltipProvider>
        <LairApp />
      </TooltipProvider>
    </LairProvider>
  )
}
