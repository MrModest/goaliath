import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/backlog")({ component: () => <h1>Backlog</h1> })
