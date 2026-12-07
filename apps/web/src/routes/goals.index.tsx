import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/goals/")({ component: () => <h1>Goals</h1> })
