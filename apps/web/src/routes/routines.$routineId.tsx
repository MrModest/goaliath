import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/routines/$routineId")({ component: () => <h1>Routine</h1> })
