import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/board")({ component: () => <h1>Board</h1> })
