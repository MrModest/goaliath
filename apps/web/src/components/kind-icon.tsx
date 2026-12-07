import { ClipboardList, RefreshCw, Rocket, Target } from "lucide-react"
import { cn } from "@workspace/ui/lib/utils"

const icons = {
  goal: Target,
  project: Rocket,
  task: ClipboardList,
  routine: RefreshCw,
}
const colors = {
  goal: "text-[var(--kind-goal)]",
  project: "text-[var(--kind-project)]",
  task: "text-[var(--kind-task)]",
  routine: "text-[var(--kind-routine)]",
}
export type ItemKind = keyof typeof icons

export function KindIcon({ kind, size = 15, className }: {
  kind: ItemKind
  size?: number
  className?: string
}) {
  const Icon = icons[kind]
  return <Icon size={size} aria-hidden="true" className={cn("shrink-0", colors[kind], className)} data-kind={kind} />
}
