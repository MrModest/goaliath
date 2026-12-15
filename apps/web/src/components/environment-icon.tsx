import { lazy, Suspense, type LazyExoticComponent } from "react"
import type { Icon } from "@phosphor-icons/react"
import { MapPinIcon } from "@phosphor-icons/react/dist/csr/MapPin"
import type { Environment } from "@/lib/api-types"

export const environmentColors = {
  orange: "light-dark(#93431e, #ffae83)",
  blue: "light-dark(#2856a3, #9abcff)",
  teal: "light-dark(#0d6856, #82dbbd)",
  violet: "light-dark(#6543aa, #c4abff)",
  slate: "light-dark(#31586a, #a7cfdf)",
  amber: "light-dark(#80500f, #ffd07b)",
  rose: "light-dark(#a03553, #ff9fba)",
  green: "light-dark(#3c6527, #b0d98a)",
}

const muted = "var(--muted-foreground)"
const icons = new Map<string, LazyExoticComponent<Icon>>()

function getIcon(name: string) {
  if (name === "MapPin") return MapPinIcon
  let icon = icons.get(name)
  if (!icon) {
    icon = lazy(async () => {
      try {
        const { loadEnvironmentIcon } = await import("./environment-icon-loaders")
        return { default: (await loadEnvironmentIcon(name)) ?? MapPinIcon }
      } catch {
        return { default: MapPinIcon }
      }
    })
    icons.set(name, icon)
  }
  return icon
}

export function EnvironmentIcon({
  icon,
  color,
  size = 14,
}: Pick<Environment, "icon" | "color"> & { size?: number }) {
  const props = {
    "aria-hidden": true,
    className: "shrink-0",
    size,
    weight: "duotone",
    style: { color: (color && environmentColors[color]) || muted },
  } as const
  if (!icon) return <MapPinIcon {...props} />

  const SelectedIcon = getIcon(icon)
  return (
    <Suspense fallback={<MapPinIcon {...props} />}>
      {/* eslint-disable-next-line react-hooks/static-components -- getIcon caches a lazy component per icon name. */}
      <SelectedIcon {...props} />
    </Suspense>
  )
}
