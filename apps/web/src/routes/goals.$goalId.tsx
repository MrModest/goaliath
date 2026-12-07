import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/goals/$goalId")({ component: () => <h1>Goal</h1> })
