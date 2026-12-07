import { ClipboardList, RefreshCw, Rocket, Target } from "lucide-react"
import { cn } from "@workspace/ui/lib/utils"
import type { GoalColor } from "@/lib/api-types"

export const goalColors: GoalColor[] = [
  "red",
  "orange",
  "yellow",
  "green",
  "teal",
  "blue",
  "violet",
  "pink",
]

const icons = {
  goal: Target,
  project: Rocket,
  task: ClipboardList,
  routine: RefreshCw,
}
export type ItemKind = keyof typeof icons

export function KindIcon({
  kind,
  color,
  size = 15,
  className,
}: {
  kind: ItemKind
  color?: GoalColor
  size?: number
  className?: string
}) {
  const Icon = icons[kind]
  return (
    <Icon
      size={size}
      aria-hidden="true"
      className={cn("kind-icon", className)}
      data-kind={kind}
      data-color={kind === "goal" ? color : undefined}
    />
  )
}

export const colorOptions = goalColors.map((color) => ({
  value: color,
  label: color[0].toUpperCase() + color.slice(1),
  icon: <span className="color-dot" data-color={color} aria-hidden="true" />,
}))
