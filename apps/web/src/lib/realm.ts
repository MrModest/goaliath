import { useSyncExternalStore } from "react"
import type { RealmColor } from "./api-types"

const storageKey = "goaliath.realm"
const listeners = new Set<() => void>()

function read(): string | null {
  try {
    const value = localStorage.getItem(storageKey)
    return value && value !== "all" ? value : null
  } catch {
    return null
  }
}

let current = read()

/** Switch the app to a realm by prefix, or to All realms with null. */
export function setRealm(prefix: string | null) {
  current = prefix
  try {
    localStorage.setItem(storageKey, prefix ?? "all")
  } catch {
    // storage unavailable: the choice lasts for this session only
  }
  for (const listener of listeners) listener()
}

/** The current realm's prefix, or null for All realms. Every list read is filtered by it. */
export function useRealm() {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => current
  )
}

/** The palette a realm's colour names, as in the realm mark. */
export const realmColors: Record<RealmColor, string> = {
  lavender: "oklch(0.74 0.09 295)",
  blue: "oklch(0.75 0.11 230)",
  green: "oklch(0.78 0.11 160)",
  amber: "oklch(0.8 0.1 70)",
  red: "oklch(0.72 0.13 20)",
  teal: "oklch(0.76 0.09 195)",
  pink: "oklch(0.76 0.12 350)",
  slate: "oklch(0.7 0.02 260)",
}

export const reservedPrefixes = ["G", "T", "R", "P"]

/** A prefix from a realm name: its letters when 4 or fewer, else the first letter and the consonants after it, up to 4. */
export function suggestPrefix(name: string) {
  const word = name.toUpperCase().replace(/[^A-Z]/g, "")
  if (word.length <= 4) return word
  const squeezed = word[0] + word.slice(1).replace(/[AEIOUY]/g, "")
  return (squeezed.length >= 3 ? squeezed : word).slice(0, 4)
}
