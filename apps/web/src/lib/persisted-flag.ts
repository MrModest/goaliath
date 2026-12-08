import { useState } from "react"

/** A boolean kept in localStorage (read once on mount; storage may be blocked). */
export function usePersistedFlag(key: string) {
  const [value, set] = useState(() => {
    try {
      return localStorage.getItem(key) === "1"
    } catch {
      return false
    }
  })
  const setValue = (next: boolean) => {
    set(next)
    try {
      localStorage.setItem(key, next ? "1" : "0")
    } catch {
      // storage unavailable: the flag lasts for this session only
    }
  }
  return [value, setValue] as const
}
