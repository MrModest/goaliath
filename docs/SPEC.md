# Goaliath — prototype spec

**PROTOTYPE.** Throwaway code. The goal is a working app the owner can use daily to check whether the idea works. If it does, the app gets rebuilt from scratch. So: speed over polish, no tests beyond a few checks of the core logic, no abstractions "for later", and the simplest thing that works.

A single-user personal tracker that sits between Jira and Todoist. There is no auth, because it runs on a trusted network.

Mock-ups are in `docs/mockups/` (`web-*.png`, `mobile-*.png`). They show the **vibe and the UX**, not a pixel-perfect target. The app is called **Goaliath**, not "Home base" as the mock-ups show.

## Stack

- `apps/server`: Rust, Axum. REST API under `/api`, MCP server (`rmcp`, streamable HTTP) under `/mcp`, SQLite through sqlx with migrations. In production it also serves the built SPA from `/` (static files, with a fallback to `index.html`).
- `apps/web`: TypeScript, Vite, React SPA (no SSR), shadcn/ui (Base UI), TanStack Router (file-based, client only), TanStack Query, TanStack Form, TanStack Pacer (debounce), and Markdown rendering for descriptions and comments.
- `Dockerfile` (multi-stage: build web, build server, slim runtime) and `compose.yaml` (one service, a volume for the SQLite file).
- Mobile is a **responsive PWA**, not a native app. Below the `md` breakpoint it uses the mobile layout from the mock-ups: a bottom nav with Focus, Board, Backlog, Goals and Routines; a floating "+" button; and the Board as status tabs.
- The package manager is **pnpm**, never npm.

## Hierarchy

Goal > Project (nestable) > Task > Step. A Routine sits at the same level as a Task.

| Type | Parent | Statuses (any change allowed) | Pin means | Icon |
|---|---|---|---|---|
| Goal | none | draft, formalized, in_progress, paused, blocked, done, cancelled | in the sidebar | dart / target (lucide `target`/`crosshair`) |
| Project | a goal or a project | draft, todo, in_progress, paused, blocked, done, cancelled | in the sidebar | rocket tilted 45° to the right |
| Task | a goal, a project or **none** | todo, in_progress, paused, blocked, done, cancelled | on the Board | clipboard |
| Step | a task (required) | todo, wip, done, skip | in Focus | circle: empty, half-filled (wip), check, skip |
| Routine | a goal or a project | draft, paused, building, accomplished, failed | in Focus on scheduled days | repeat / refresh |

Common fields: `name`, `description` (Markdown), `status`, `pinned` + `pinned_at`, `created_at`, `updated_at`. Goals, projects, tasks and routines have **comments**: Markdown, no author, editable, deletable, newest first.

- A Goal also has a `color`, picked from a small palette. Its color tints the goal's icon everywhere.
- A Task also has an optional `deadline` (a date).
- A Step has `text`, an optional `due` date, zero or more environments (`environment_ids`) and a `position` (manual order within its task).
- A Task environment has a `name` and an `emoji` (Home 🏠, Computer 💻, Phone 📞, Town 🏙). It is a user-editable list, and **only steps carry them** (multi-choice). Tasks, projects and goals show no environments.
- A Routine also has a schedule: `weekdays` (a set of Mon to Sun), `every_n_weeks` (default 1, an anchor date for "every other Sat") and an optional `time` (shown only). It also has ticks.
- A Backlog list has a `name`, a `position`, and ordered items, each a project or a task. An item belongs to at most one list. An item in no list sits in the general Backlog, ordered by a `backlog_position`.

## Routine ticks (computed on read, no cron)

You store only explicit ticks: `(routine_id, date, value: check|failed|skipped, manual: bool, ticked_at)`. The **effective** value for a date is:
1. the stored tick, if there is one;
2. otherwise, if the date is not scheduled: `skipped`;
3. otherwise, if the date is before today: `failed` (it shows as "not ticked", a dashed red outline, which is different from an explicit failure);
4. otherwise, for today: `pending`.

- `manual` is recorded when a user sets a past day by hand, but it isn't shown in the UI.
- The **streak** counts consecutive `check` days going back from today, or from yesterday if today is pending. `skipped` days don't break it.
- The **success rate** is checks / (checks + fails) over the last 5 weeks.
- "Today" means the server's local date (the `TZ` env var).

## Pages

### Sidebar (desktop)
App name. A "New step" button (shortcut `Q`). Nav with counts: Focus, Board, Goals, Routines, Backlog. **Pinned**: pinned goals, each with its pinned projects nested under it. A pinned project whose goal isn't pinned still shows under that goal's name, which is muted and not pinned. Then "All goals →". **Task environments**: each with a count of its open Focus steps, and clicking one filters Focus. At the bottom: the theme toggle (dark by default, light available).

### Focus (`/`)
Cards, not tables. A header with the date and counts. Environment filter chips (Anywhere, plus each environment). "Done steps hidden · show". Sections:
- **Due**: open steps (todo or wip) whose `due <= today`, grouped under their task card. An overdue date shows as a red chip, today as a green "today".
- **Routines today**: routines with status `building`, `pinned`, and scheduled today, grouped under their parent goal or project. A check button marks the day done, with an "undo" link and the tick time. A "fail" button marks it failed. Each row shows the schedule text and the streak.
- **Pinned**: open pinned steps not already in Due, grouped by task. Each shows its pin age ("3d"). A pin older than 10 days turns red.
- Each task card shows the task's status, a breadcrumb (goal › project) and step progress (e.g. 1/3).
- Each step row has a circle (click to cycle todo → wip → done; the menu also offers skip), its text, an environment emoji, a due chip, and pin/unpin on hover. The `P` shortcut pins the hovered step.
- The right rail (desktop, wide screens only): "Pinned routines this week" (a 7-day mini grid) and "Steps coming up" (steps due in the next 30 days).

### Board (`/board`)
Only pinned tasks. Columns: **To do | In progress | Paused / Blocked | Done / Cancelled** (the last column shows only items updated in the last 7 days). Tasks whose direct parent is a project sit inside that project's wrapper card, which shows the project's name, status and goal. A project without pinned tasks doesn't appear. A task card shows its breadcrumb (if it isn't wrapped), name, a step-progress segment bar (colored by step status), a comment count, a deadline chip and a count of its pinned steps. Drag a card between columns to change its status. Dropping it on "Paused / Blocked" or "Done / Cancelled" defaults to the first status, and an inline status dropdown on the card allows changing it. A filter: "Any goal". On mobile, the columns become tabs.

### Goals (`/goals`)
A table grouped by status (In progress, Formalized, Draft, Paused, Blocked, then a collapsed Done / Cancelled). Columns: name (with the goal's color and pinned children), progress (done / total descendant tasks, as a bar), contents ("4 projects · 2 routines · 2 tasks"), last activity, and pin. A "+ Goal" button.

### Routines (`/routines`)
A table grouped by status. Columns: name with the schedule text, belongs to, this week (a 7-cell mini grid), streak, a status dropdown, and the Focus pin.

### Backlog (`/backlog`)
Open projects and tasks (not done or cancelled) from all goals, plus tasks with no parent. The general **Backlog** list is on top, and the user's lists (like "Before Christmas") sit below it. Each row has a drag handle, an icon, a name, a breadcrumb, a status dropdown and a pin (tasks only). Drag rows to reorder them and to move them between lists. A toast confirms the move and offers "Undo". "+ New list" and "Delete list" (deleting a list moves its items back to the general list). An inline "+ add task" at the bottom of each list.

### Detail pages
The shared layout: a breadcrumb, an icon and an editable title, a status dropdown, a pin button, a Markdown description (click to edit), the main content, a Comments tab, and a right panel with properties. Mobile stacks everything in a single column.
- **Goal** (`/goals/$id`): a tree of its projects (expandable), tasks and routines, with status, progress and pin columns. "+ Add task, project or routine".
- **Project** (`/projects/$id`): a progress bar, then contents (tasks and sub-projects) as a list. The properties panel shows the parent and goal (both changeable).
- **Task** (`/tasks/$id`): a step checklist edited in place: a status circle, inline-editable text, an environment, a due date, a pin and drag-to-reorder. An "Add a step" input parses `@env` and `today` / `tomorrow` / a weekday name into fields, e.g. "call Lena tomorrow @phone". The properties panel shows the status, the Board pin, the parent (changeable, including none), the deadline and the environments (derived).
- **Routine** (`/routines/$id`): the schedule line, stat cards (streak, done over the last 5 weeks, success rate), and a 5-week Mon–Sun calendar. Clicking a day cycles check → failed → skipped → clear. A legend sits under the calendar. The properties panel shows the schedule (editable), belongs to, the Focus pin, today's state and created.
- **Step**: has no page.

### New step dialog (`Q`)
Text input with the same `@env` and date parsing, plus a task picker (it searches all open tasks and defaults to the last one used).

## Skipped for the prototype
A History/activity tab, attachments, the Android widget, a native app, auth, notifications and search.

## UI controls
The controls follow Jira's look: compact styled selects, a searchable async parent picker, and styled date and time pickers. Native `<select>` and date/time inputs are not used. Every toggle is optimistic.
