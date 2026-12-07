import type { Weekday } from "@/lib/api-types"

export const allWeekdays: Weekday[] = [1, 2, 3, 4, 5, 6, 7]
const names = [
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
  "Sunday",
]

export function WeekdayToggles({
  value,
  onChange,
  disabled,
}: {
  value: Weekday[]
  onChange: (value: Weekday[]) => void
  disabled?: boolean
}) {
  return (
    <div className="grid grid-cols-7 gap-1" role="group" aria-label="Weekdays">
      {allWeekdays.map((day, index) => {
        const pressed = value.includes(day)
        return (
          <button
            key={day}
            type="button"
            className={`min-h-7 cursor-pointer rounded border px-0.5 text-[10px] font-medium focus-visible:outline-2 focus-visible:outline-ring ${pressed ? "border-primary/40 bg-primary/15 text-foreground" : "border-border text-muted-foreground"}`}
            aria-label={names[index]}
            aria-pressed={pressed}
            disabled={disabled}
            onClick={() =>
              onChange(
                allWeekdays.filter((option) =>
                  option === day ? !pressed : value.includes(option)
                )
              )
            }
          >
            {names[index]?.slice(0, 3)}
          </button>
        )
      })}
    </div>
  )
}
