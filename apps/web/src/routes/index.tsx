import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/")({
  validateSearch: (search: Record<string, unknown>): { env?: number } => {
    const env = search.env
    return typeof env === "number" && Number.isSafeInteger(env) && env > 0
      ? { env }
      : {}
  },
  component: () => <h1>Focus</h1>,
})
