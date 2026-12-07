import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/routines/")({ component: () => <h1>Routines</h1> })
