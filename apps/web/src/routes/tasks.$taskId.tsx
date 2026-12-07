import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/tasks/$taskId")({ component: () => <h1>Task</h1> })
