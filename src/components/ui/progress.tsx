import { cn } from "cn"

// The fill runs red → yellow → green over the whole track: the gradient is
// sized against the track, not the filled part, so a half-full bar is red to
// yellow and only a completed one reaches green.
const GRADIENT =
  "linear-gradient(90deg, #ef4444 0%, #f59e0b 50%, #22c55e 100%)"

function Progress({
  value = 0,
  className,
  indicatorClassName,
}: {
  value?: number
  className?: string
  indicatorClassName?: string
}) {
  const clamped = Math.min(100, Math.max(0, value))
  // background-size is relative to the indicator: 100 / fraction keeps the
  // gradient pinned to the track whatever the fill is.
  const gradientSize = clamped > 0 ? 10000 / clamped : 100

  return (
    <div
      data-slot="progress"
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={clamped}
      className={cn(
        "h-1.5 w-full overflow-hidden rounded-full bg-muted",
        className
      )}
    >
      <div
        data-slot="progress-indicator"
        className={cn(
          "h-full rounded-full transition-[width,background-size] duration-500 ease-out",
          indicatorClassName
        )}
        style={{
          width: `${clamped}%`,
          backgroundImage: GRADIENT,
          backgroundSize: `${gradientSize}% 100%`,
          backgroundRepeat: "no-repeat",
        }}
      />
    </div>
  )
}

export { Progress }
