import { cn } from "cn"

/**
 * Lair brand mark: red-600 rounded square with a white L.
 * Drawn from the provided 200x200 SVG so it scales cleanly at any size.
 */
export function LairLogo({ className }: { className?: string }) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 200 200"
      role="img"
      aria-label="Lair"
      className={cn("size-8 shrink-0", className)}
    >
      <rect
        x="10"
        y="10"
        width="180"
        height="180"
        rx="45"
        ry="45"
        fill="#dc2626"
      />
      <path
        d="M 68 66
           Q 68 62 72 62
           L 84 62
           Q 88 62 88 66
           L 88 130
           L 128 130
           Q 132 130 132 134
           L 132 138
           Q 132 142 128 142
           L 72 142
           Q 68 142 68 138
           Z"
        fill="#ffffff"
      />
    </svg>
  )
}
