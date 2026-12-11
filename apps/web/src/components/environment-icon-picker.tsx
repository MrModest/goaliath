import { useRef, useState, type KeyboardEvent } from "react"
import { Button } from "@workspace/ui/components/button"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@workspace/ui/components/popover"
import type { Environment, EnvironmentColor } from "@/lib/api-types"
import { EnvironmentIcon, environmentColors } from "./environment-icon"

type Appearance = Pick<Environment, "icon" | "color">

const columns = 8
const limit = 120
const colors = Object.keys(environmentColors) as EnvironmentColor[]

export function EnvironmentIconPicker({
  value,
  onChange,
  disabled,
}: {
  value: Appearance
  onChange: (value: Appearance) => void
  disabled?: boolean
}) {
  const [names, setNames] = useState<string[]>()
  const [unavailable, setUnavailable] = useState(false)
  const [query, setQuery] = useState("")
  const [active, setActive] = useState(0)
  const search = useRef<HTMLInputElement>(null)
  const grid = useRef<HTMLDivElement>(null)

  const term = query.trim().toLowerCase()
  const matches = term
    ? names?.filter((name) => name.toLowerCase().includes(term))
    : names
  const visible = matches?.slice(0, limit) ?? []

  function focusIcon(index: number) {
    const button = grid.current?.querySelectorAll<HTMLButtonElement>("button")[index]
    if (button) {
      setActive(index)
      button.focus()
    }
  }

  function move(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const offset = {
      ArrowLeft: -1,
      ArrowRight: 1,
      ArrowUp: -columns,
      ArrowDown: columns,
    }[event.key]
    if (offset === undefined) return
    event.preventDefault()
    if (event.key === "ArrowUp" && index < columns) {
      search.current?.focus()
    } else {
      focusIcon(Math.max(0, Math.min(visible.length - 1, index + offset)))
    }
  }

  return (
    <Popover onOpenChange={(open) => {
      if (!open) return
      setQuery("")
      setActive(0)
      if (!names) {
        setUnavailable(false)
        void import("./environment-icon-loaders")
          .then(({ environmentIconNames }) => setNames(environmentIconNames()))
          .catch(() => setUnavailable(true))
      }
    }}>
      <PopoverTrigger
        type="button"
        aria-label="Choose environment icon and color"
        title="Choose environment icon and color"
        disabled={disabled}
        render={<Button variant="outline" size="icon-sm" className="[&_svg]:size-4!" />}
      >
        <EnvironmentIcon {...value} size={16} />
      </PopoverTrigger>
      <PopoverContent
        aria-label="Environment icon and color"
        initialFocus={search}
        className="w-72 max-w-[calc(100vw-16px)] max-h-[var(--available-height)] space-y-2 border border-border p-3"
      >
        <input
          ref={search}
          type="search"
          className="field-control w-full"
          aria-label="Search icons"
          placeholder="Search icons"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value)
            setActive(0)
          }}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown" || event.key === "Enter") {
              event.preventDefault()
              if (event.key === "ArrowDown") focusIcon(active)
              else if (visible[0]) onChange({ ...value, icon: visible[0] })
            }
          }}
        />
        {visible.length > 0 ? (
          <div
            ref={grid}
            role="group"
            aria-label="Icons"
            className="grid max-h-40 grid-cols-8 justify-items-center overflow-y-auto overscroll-contain [scrollbar-width:thin]"
          >
            {visible.map((icon, index) => (
              <Button
                key={icon}
                type="button"
                variant="ghost"
                size="icon-lg"
                className="aria-pressed:bg-accent [&_svg]:size-[18px]!"
                aria-label={icon}
                aria-pressed={value.icon === icon}
                title={icon}
                tabIndex={active === index ? 0 : -1}
                onFocus={() => setActive(index)}
                onKeyDown={(event) => move(event, index)}
                onClick={() => onChange({ ...value, icon })}
              >
                <EnvironmentIcon icon={icon} color={value.color} size={18} />
              </Button>
            ))}
          </div>
        ) : (
          <p className="text-muted-foreground" role="status">
            {unavailable ? "Icons unavailable" : names ? "No matching icons" : "Loading icons…"}
          </p>
        )}
        {matches && matches.length > limit && (
          <p className="text-muted-foreground">Keep typing to narrow the results.</p>
        )}
        <div role="group" aria-label="Icon color" className="flex flex-wrap gap-1">
          {[null, ...colors].map((color) => (
            <Button
              key={color ?? "default"}
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={color ?? "Default color"}
              aria-pressed={value.color === color}
              title={color ?? "Default color"}
              className="aria-pressed:bg-accent aria-pressed:ring-1 aria-pressed:ring-ring"
              onClick={() => onChange({ ...value, color })}
            >
              <span
                aria-hidden="true"
                className="size-3 rounded-full"
                style={{ backgroundColor: color ? environmentColors[color] : "var(--muted-foreground)" }}
              />
            </Button>
          ))}
        </div>
        {value.icon && (
          <Button type="button" size="xs" variant="ghost" onClick={() => onChange({ ...value, icon: null })}>
            Use default icon
          </Button>
        )}
      </PopoverContent>
    </Popover>
  )
}
