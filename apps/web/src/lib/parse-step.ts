import type { CreateStep, DateStr, Environment } from "./api-types"

const weekdays = [
  "sunday",
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
]

export function parseStep(
  input: string,
  environments: readonly Environment[],
  today: DateStr
): Pick<CreateStep, "text"> & {
  due: DateStr | null
  environment_ids: Environment["id"][]
} {
  const environment_ids: Environment["id"][] = []
  let due: DateStr | null = null
  const text = input.replace(
    /(^|\s)(@[\p{L}\p{N}_-]+|[a-z]+)(?=$|\s|[.,!?;:])/giu,
    (match, space: string, token: string) => {
      const word = token.toLowerCase()
      if (word.startsWith("@")) {
        const prefix = word.slice(1)
        const matches = environments.filter((env) =>
          env.name.toLowerCase().startsWith(prefix)
        )
        const environment =
          matches.find((env) => env.name.toLowerCase() === prefix) ??
          (matches.length === 1 ? matches[0] : undefined)
        if (!environment) return match
        if (!environment_ids.includes(environment.id))
          environment_ids.push(environment.id)
        return space
      }

      if (due) return match
      const weekday = weekdays.indexOf(word)
      if (word !== "today" && word !== "tomorrow" && weekday < 0) return match
      const date = new Date(`${today}T00:00:00Z`)
      const offset =
        word === "today"
          ? 0
          : word === "tomorrow"
            ? 1
            : (weekday - date.getUTCDay() + 7) % 7 || 7
      date.setUTCDate(date.getUTCDate() + offset)
      due = date.toISOString().slice(0, 10)
      return space
    }
  )

  return {
    text: text
      .trim()
      .replace(/\s+/g, " ")
      .replace(/\s+([.,!?;:])/g, "$1"),
    due,
    environment_ids,
  }
}
