import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/projects/$projectId")({ component: () => <h1>Project</h1> })
