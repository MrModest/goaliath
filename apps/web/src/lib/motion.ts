import { useAutoAnimate } from "@formkit/auto-animate/react"

const reduce = window.matchMedia("(prefers-reduced-motion: reduce)")
export const reducedMotion = () => reduce.matches

/** A quick 150ms pop on a user action (check, tick, pin). */
export function pop(element: Element | null | undefined, peak = "scale(1.1)") {
  if (!element || reduce.matches) return
  element.animate(
    [{ transform: "none" }, { transform: peak }, { transform: "none" }],
    { duration: 150, easing: "ease-out" }
  )
}

/** Animates a list parent's direct children on insert, remove and reorder. Off under reduced motion. */
export const useListMotion = () =>
  useAutoAnimate<HTMLElement>({ duration: 160, easing: "ease-out" })
