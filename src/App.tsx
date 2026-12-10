import { LairSettings } from "@/app/settings/lair-settings"
import { TooltipProvider } from "@/components/ui/tooltip"
import { LairProvider } from "@/lib/lair/store"

export default function App() {
  return (
    <LairProvider>
      <TooltipProvider>
        <LairSettings />
      </TooltipProvider>
    </LairProvider>
  )
}
