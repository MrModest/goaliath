import { useRef, useState, type ReactNode } from "react"
import { CalendarDays, Clock } from "lucide-react"
import { cn } from "@workspace/ui/lib/utils"
import { Calendar } from "@workspace/ui/components/calendar"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@workspace/ui/components/popover"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
} from "@workspace/ui/components/select"
import type { DateStr, Environment, Uuid } from "@/lib/api-types"
import { DueChip } from "./chips"
import { EnvironmentIcon } from "./environment-icon"

// ---------- dates ----------

function toDate(value: DateStr) {
  const [year, month, day] = value.split("-").map(Number)
  return new Date(year, month - 1, day)
}
function toDateStr(date: Date) {
  const pad = (n: number) => String(n).padStart(2, "0")
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}
function addDays(value: DateStr, days: number) {
  const date = toDate(value)
  date.setDate(date.getDate() + days)
  return toDateStr(date)
}

const longDate = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  year: "numeric",
})
const shortDay = new Intl.DateTimeFormat(undefined, {
  weekday: "short",
  month: "short",
  day: "numeric",
})

/** A trigger chip + popover with quick picks, a Monday-first calendar and Clear. `today` comes from the server. */
export function DatePicker({
  value,
  onChange,
  today,
  label,
  variant = "field",
  placeholder = "None",
}: {
  value: DateStr | null
  onChange: (value: DateStr | null) => void
  today: DateStr
  label: string
  variant?: "field" | "chip"
  placeholder?: string
}) {
  const [open, setOpen] = useState(false)
  const nextMonday = addDays(today, 8 - (toDate(today).getDay() || 7))
  const picks = [
    ["Today", today],
    ["Tomorrow", addDays(today, 1)],
    ["Next week", nextMonday],
  ] as const
  const pick = (next: DateStr | null) => {
    setOpen(false)
    if (next !== value) onChange(next)
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={`${label}: ${value ? longDate.format(toDate(value)) : placeholder}`}
        className={
          variant === "field"
            ? "ui-control"
            : "picker-chip"
        }
        data-empty={!value || undefined}
      >
        {variant === "field" ? (
          <>
            <CalendarDays size={14} aria-hidden="true" className="text-muted-foreground" />
            {value ? (
              <span>{longDate.format(toDate(value))}</span>
            ) : (
              <span data-placeholder>{placeholder}</span>
            )}
          </>
        ) : value ? (
          <DueChip due={value} today={today} />
        ) : (
          <CalendarDays size={14} aria-hidden="true" />
        )}
      </PopoverTrigger>
      <PopoverContent aria-label={label} className="w-auto">
        <div className="py-1">
          {picks.map(([name, date]) => (
            <button
              key={name}
              type="button"
              className="ui-menu-item w-full"
              data-selected={value === date || undefined}
              onClick={() => pick(date)}
            >
              {name}
              <span className="ml-auto text-xs text-muted-foreground">
                {shortDay.format(toDate(date))}
              </span>
            </button>
          ))}
        </div>
        <div className="border-y border-border">
          <Calendar
            mode="single"
            weekStartsOn={1}
            today={toDate(today)}
            selected={value ? toDate(value) : undefined}
            defaultMonth={toDate(value ?? today)}
            onSelect={(date) => date && pick(toDateStr(date))}
            className="bg-transparent"
          />
        </div>
        <PickerFooter disabled={!value} onClear={() => pick(null)} />
      </PopoverContent>
    </Popover>
  )
}

function PickerFooter({
  disabled,
  onClear,
}: {
  disabled: boolean
  onClear: () => void
}) {
  return (
    <div className="flex justify-end p-1.5">
      <button
        type="button"
        className="picker-clear"
        disabled={disabled}
        onClick={onClear}
      >
        Clear
      </button>
    </div>
  )
}

// ---------- time ----------

const hours = Array.from({ length: 24 }, (_, h) => String(h).padStart(2, "0"))
const minutes = Array.from({ length: 12 }, (_, m) =>
  String(m * 5).padStart(2, "0")
)

/** "HH:MM" or null. Hour and minute lists; picking a minute closes the popover. */
export function TimePicker({
  value,
  onChange,
  label,
  disabled,
}: {
  value: string | null
  onChange: (value: string | null) => void
  label: string
  disabled?: boolean
}) {
  const [open, setOpen] = useState(false)
  const selectedHour = useRef<HTMLButtonElement>(null)
  const [hour, minute] = value?.split(":") ?? []
  const column = (
    name: string,
    values: string[],
    current: string | undefined,
    choose: (value: string) => void
  ) => (
    <div
      role="listbox"
      aria-label={name}
      className="relative max-h-56 w-16 overflow-y-auto py-1"
    >
      {values.map((item) => (
        <button
          key={item}
          type="button"
          role="option"
          aria-selected={item === current}
          data-selected={item === current || undefined}
          className="ui-menu-item w-full justify-center px-0 tabular-nums"
          ref={item === current && name === "Hour" ? selectedHour : undefined}
          onClick={() => choose(item)}
        >
          {item}
        </button>
      ))}
    </div>
  )

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        className="ui-control"
        disabled={disabled}
        aria-label={`${label}: ${value ?? "none"}`}
      >
        <Clock size={14} aria-hidden="true" className="text-muted-foreground" />
        {value ? (
          <span className="tabular-nums">{value}</span>
        ) : (
          <span data-placeholder>No time</span>
        )}
      </PopoverTrigger>
      <PopoverContent aria-label={label} className="w-auto" initialFocus={selectedHour}>
        <div className="flex divide-x divide-border">
          {column("Hour", hours, hour, (h) => onChange(`${h}:${minute ?? "00"}`))}
          {column("Minute", minutes, minute, (m) => {
            onChange(`${hour ?? "09"}:${m}`)
            setOpen(false)
          })}
        </div>
        <div className="border-t border-border">
          <PickerFooter
            disabled={!value}
            onClear={() => {
              onChange(null)
              setOpen(false)
            }}
          />
        </div>
      </PopoverContent>
    </Popover>
  )
}

// ---------- environments ----------

/** Multi-choice environments; the trigger shows the chosen icons. */
export function EnvMultiSelect({
  value,
  onChange,
  environments,
  variant = "field",
}: {
  value: Uuid[]
  onChange: (value: Uuid[]) => void
  environments: readonly Environment[]
  variant?: "field" | "chip"
}) {
  const chosen = environments.filter(({ id }) => value.includes(id))
  const names = chosen.map(({ name }) => name).join(", ")
  return (
    <Select
      multiple
      value={value}
      onValueChange={(next) =>
        // Keep the environment list's order.
        onChange(environments.map(({ id }) => id).filter((id) => (next as Uuid[]).includes(id)))
      }
    >
      <SelectTrigger
        variant={variant === "chip" ? "bare" : "default"}
        chevron={variant === "field"}
        aria-label={`Environments: ${names || "none"}`}
        title={names || "Environments"}
        className={variant === "chip" ? "picker-chip" : undefined}
        data-empty={!chosen.length || undefined}
      >
        {chosen.length ? (
          <span className="flex items-center gap-1" aria-hidden="true">
            {chosen.map(({ id, icon, color }) => (
              <EnvironmentIcon key={id} icon={icon} color={color} />
            ))}
            {variant === "field" && chosen.length === 1 && (
              <span>{chosen[0].name}</span>
            )}
          </span>
        ) : variant === "chip" ? (
          <EnvironmentIcon icon={null} color={null} />
        ) : (
          <span data-placeholder>Anywhere</span>
        )}
      </SelectTrigger>
      <SelectContent>
        <SelectGroup>
          <SelectLabel>Environments</SelectLabel>
          {environments.map(({ id, name, icon, color }) => (
            <SelectItem key={id} value={id} indicator="checkbox">
              <EnvironmentIcon icon={icon} color={color} size={16} />
              {name}
            </SelectItem>
          ))}
        </SelectGroup>
        {!environments.length && (
          <p className="ui-menu-empty">No environments yet</p>
        )}
      </SelectContent>
    </Select>
  )
}

// ---------- plain choice ----------

export interface Option {
  value: string
  label: string
  icon?: ReactNode
}

/** A styled single-choice select for small fixed lists. */
export function OptionSelect({
  value,
  onChange,
  options,
  label,
  placeholder,
  heading,
  size,
  className,
  disabled,
}: {
  value: string | null
  onChange: (value: string) => void
  options: readonly Option[]
  label: string
  placeholder?: string
  heading?: string
  size?: "sm" | "default"
  className?: string
  disabled?: boolean
}) {
  const current = options.find((option) => option.value === value)
  return (
    <Select
      value={value}
      disabled={disabled}
      onValueChange={(next) => {
        if (typeof next === "string" && next !== value) onChange(next)
      }}
    >
      <SelectTrigger
        size={size}
        aria-label={label}
        className={cn("max-w-full", className)}
      >
        {current ? (
          <span className="flex min-w-0 items-center gap-2">
            {current.icon}
            <span className="truncate">{current.label}</span>
          </span>
        ) : (
          <span data-placeholder>{placeholder}</span>
        )}
      </SelectTrigger>
      <SelectContent>
        <SelectGroup>
          {heading && <SelectLabel>{heading}</SelectLabel>}
          {options.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.icon}
              <span className="truncate">{option.label}</span>
            </SelectItem>
          ))}
        </SelectGroup>
      </SelectContent>
    </Select>
  )
}
