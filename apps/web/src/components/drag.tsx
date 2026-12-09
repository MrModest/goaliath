import type { Active, Over } from "@dnd-kit/core"

export type Edge = "top" | "bottom"

/** Which half of the hovered row the dragged row's centre is in. */
export function edgeOf(active: Active, over: Over): Edge {
  const rect = active.rect.current.translated
  return rect && rect.top + rect.height / 2 > over.rect.top + over.rect.height / 2
    ? "bottom"
    : "top"
}

// Keyboard moves target a row, so the insertion edge follows the move's direction.
export function sortableEdge(active: Active, over: Over, activatorEvent: Event, from: number, target: number): Edge {
  if (activatorEvent instanceof KeyboardEvent) return from < target ? "bottom" : "top"
  return edgeOf(active, over)
}

/** Final index after removing the item at `from` and inserting it at gap `slot` of the original list. */
export const finalIndex = (from: number, slot: number) =>
  slot - Number(from >= 0 && from < slot)

export function DropLine({ edge }: { edge?: Edge | false }) {
  return edge ? <span className="drop-line" data-edge={edge} aria-hidden="true" /> : null
}
