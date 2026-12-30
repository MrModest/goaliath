# Goaliath — prototype spec

**PROTOTYPE.** Throwaway code. The goal is a working app the owner can use daily to check whether the idea works. If it does, the app gets rebuilt from scratch. So: speed over polish, no tests beyond a few checks of the core logic, no abstractions "for later", and the simplest thing that works.

A single-user personal tracker that sits between Jira and Todoist. There is no auth, because it runs on a trusted network.

Mock-ups are in `docs/mockups/` (`web-*.png`, `mobile-*.png`). They show the **vibe and the UX**, not a pixel-perfect target. The app is called **Goaliath**, not "Home base" as the mock-ups show.

## Stack

- `apps/server`: Rust, Axum. REST API under `/api`, MCP server (`rmcp`, streamable HTTP) under `/mcp`, SQLite through sqlx with migrations. In production it also serves the built SPA from `/` (static files, with a fallback to `index.html`).
- `apps/web`: TypeScript, Vite, React SPA (no SSR), shadcn/ui (Base UI), TanStack Router (file-based, client only), TanStack Query, TanStack Form, TanStack Pacer (debounce), and Markdown rendering for descriptions and comments.
- `apps/android`: Kotlin, Jetpack Glance and Compose. A companion app for a Focus home-screen widget (see Android widget below). It uses the REST API and isn't part of the release image.
- `Dockerfile` (multi-stage: build web, build server, slim runtime) and `compose.yaml` (one service, a volume for the SQLite file).
- Mobile is a **responsive PWA**, not a native app. Below the `md` breakpoint it uses the mobile layout from the mock-ups: a bottom nav with Focus, Board, Backlog, Goals and Routines; a floating "+" button; and the Board as status tabs.
- The package manager is **pnpm**, never npm.

## Hierarchy

Goal > Task (nestable) > Step. A Routine sits at the same level as a Task. Tasks can also stand without a goal, and a task can hold child tasks as well as its own steps.

| Type | Parent | Statuses (any change allowed) | Pin means | Icon |
|---|---|---|---|---|
| Goal | a goal or **none** (the web app offers none) | backlog, formalized, in_progress, paused, blocked, done, cancelled | in the sidebar | dart / target (lucide `target`/`crosshair`) |
| Task | a goal, a task or **none** | backlog, todo, in_progress, paused, blocked, done, cancelled | on the Board | clipboard |
| Step | a task (required) | todo, wip, done, skip | in Focus | circle: empty, half-filled (wip), check, skip |
| Routine | a goal or a task | backlog, paused, building, accomplished, failed | in Focus on scheduled days | repeat / refresh |

Goals, tasks and routines are **tickets**, stored in one `tickets` table. Each belongs to a **realm** and has a key such as `LIFE-3`: its realm's prefix and a number (see Decisions: realms). Common fields: `name`, `description` (Markdown), `status`, `parent`, `deadline`, `pinned` + `pinned_at`, `created_at`, `updated_at`. Tickets have **comments**: Markdown, no author, editable, deletable, newest first.

- Tickets have **labels**, Jira-style free-form tags (steps have none). The routine page doesn't show labels or spaces yet; the API, MCP and CLI accept them. There is no label management page: typing a new label creates it, and a label nobody uses disappears. Labels have no spaces (whitespace becomes `-`) and match case-insensitively, keeping their first casing. Detail pages edit them in the properties panel, and Board cards, Backlog rows and the Goals table show them as small chips. All items can filter by label.
- A Task shows its optional `deadline` (a date). Other tickets store one too, but the UI doesn't show it.
- A Step has `text`, an optional `due` date, zero or more environments (`environment_ids`) and a `position` (manual order within its task).
- A Task environment stores a `name` (such as Home, Computer, Phone or Town), an optional Phosphor icon name and an optional palette color. Edit task environments lets users choose the duotone icon and color for each row, including new environments. A fresh database starts with Home, Computer, Phone and Town, each with an icon and color. Environments without a stored icon use MapPin, and a missing color uses the muted foreground. MCP and CLI expose the environment ID and name. **Only steps carry environments**, and a step can have more than one. Tasks and goals show no environments.
- A Routine also has a schedule: `weekdays` (a set of Mon to Sun), `every_n_weeks` (default 1, an anchor date for "every other Sat") and an optional `time` (shown only). It also has ticks.
- **Links** join any two tickets, Jira-style: `blocks` (read from the other side as "is blocked by"), `depends_on` ("is required by") and the symmetric `relates_to`. Each link is one row in `links`, stored once in its canonical direction; a `relates_to` pair is stored with the smaller ticket id first, so A relates to B and B relates to A are the same link. A ticket can't link to itself, and deleting a ticket deletes its links.
- A **Realm** is a separate area such as Life or HomeLab, with a `name`, a key `prefix`, a `color` and a `position`. Every ticket and backlog list is in exactly one realm, and a parent and its children always share it.
- A Backlog list has a `name`, a realm, a `position`, and ordered items, each a task of that realm. An item belongs to at most one list. An item in no list sits in the general Backlog, ordered by a `backlog_position`.

## Routine history and end-of-day job

Routine history stores one record per day: `success` or `fail` with a date and a timestamp. Setting `skip` removes the record. Past dates without a record are skipped. Schedule changes leave history intact. An unticked scheduled today is pending. Reads return only stored records and never future dates; a client infers pending from `scheduled_today` with no record for today. REST returns sparse records, while MCP merges them into `{from, to, value}` runs of consecutive dates.

At server-local midnight the job records a `fail` for every building routine that was scheduled, existed that day and has no record for the day. On first startup the job records yesterday as processed. Later startups catch up through yesterday using the current schedule and resume from the last processed date. The server uses its local date and honors `TZ`.

- The streak counts successive `success` records backwards from today, or yesterday when today is pending. Gaps are skipped and a `fail` breaks the streak.
- The success rate is successes divided by successes plus failures over the last five weeks.

## Pages

### Sidebar (desktop)
The realm switcher in the corner, in place of the app name: the current realm's coloured initial square, its name and prefix. It opens a list of realms with a check on the current one, then "All realms", "New realm…" and "Manage realms". On mobile it sits in the header and opens as a bottom sheet. The choice is kept in the browser, and every page, count and search below follows it; "All realms" shows everything. "New realm…" asks for a name, a key prefix (filled from the name until edited, A–Z only, with an inline error when it clashes) and a colour from a small palette. "Manage realms" renames, recolours, reorders, changes a prefix after a warning, and deletes an empty realm.

A "New step" button (shortcut `Q`). Nav with counts: Focus, Board, Goals, Routines, Backlog. **Pinned**: pinned goals with their progress. Pinned tasks live on the Board, not here. Then "All goals →". **Task environments**: each with a count of its open Focus steps, and clicking one filters Focus. At the bottom: the theme toggle (dark by default, light available).

### Focus (`/`)
Cards, not tables. A header with the date and counts. Environment filter chips (Anywhere, plus each environment). "Done steps hidden · show". Sections:
- **Due**: open steps (todo or wip) whose `due <= today`, grouped under their task card. An overdue date shows as a red chip, today as a green "today".
- **Routines today**: routines with status `building`, `pinned`, and scheduled today, grouped under their parent goal or task. A check button marks the day done, with an "undo" link and the tick time. A "fail" button marks it failed. Each row shows the schedule text and the streak.
- **Pinned**: open pinned steps not already in Due, grouped by task. Each shows its pin age ("3d"). A pin older than 10 days turns red.
- Each task card shows the task's status, a breadcrumb (goal › parent tasks) and step progress (e.g. 1/3).
- Each step row has a circle (click to cycle todo → wip → done; the menu also offers skip), its text, an environment icon, a due chip, and pin/unpin on hover. The `P` shortcut pins the hovered step.
- The right rail (desktop, wide screens only): "Pinned routines this week" (a 7-day mini grid) and "Steps coming up" (steps due in the next 30 days).

### Board (`/board`)
Only pinned tasks. Columns: **To do | In progress | Paused / Blocked | Done / Cancelled** (the last column shows only items updated in the last 7 days). Every pinned task is its own card, child tasks included. A task card shows its breadcrumb (goal › parent tasks, or "No parent"), name, a step-progress segment bar (colored by step status), a comment count, a deadline chip and a count of its pinned steps. Drag a card between columns to change its status. Dropping it on "Paused / Blocked" or "Done / Cancelled" defaults to the first status, and an inline status dropdown on the card allows changing it. A filter: "Any goal". On mobile, the columns become tabs.

### Goals (`/goals`)
A table grouped by status (In progress, Formalized, Backlog, Paused, Blocked, then a collapsed Done / Cancelled). Columns: name, progress (see Progress below, as a bar), contents ("4 tasks · 2 routines"), last activity, and pin. A "No goal" group below the open goals lists top-level tasks that have child tasks (name, progress, status, pin), only when there are any. A "+ Goal" button.

### Routines (`/routines`)
A table grouped by status. Columns: name with the schedule text, belongs to, this week (a 7-cell mini grid), streak, a status dropdown, and the Focus pin.

### Backlog (`/backlog`)
Tasks in `backlog` status, from all goals and with no parent. A task whose parent task is also in the backlog isn't listed. It keeps its place and shows up again once the parent leaves the backlog. The general **Backlog** list is on top, and the user's lists (like "Before Christmas") sit below it. Each row has a drag handle, an icon, a name, a breadcrumb, a status dropdown and a pin. Drag rows to reorder them and to move them between lists. A toast confirms the move and offers "Undo". "+ New list" and "Delete list" (deleting a list moves its items back to the general list). An inline "+ Add task" at the bottom of each list creates one with no parent, in `backlog` status. Changing a row's status away from backlog, or pinning a task, takes it off the page.

### All items (`/items`)

All tasks appear here, including done and cancelled ones. The sidebar and the mobile More menu link to the page. Rows show the item key, name, breadcrumb, status, labels and effective spaces. Change the status inline or pin a task from its row.

The filters are one or more statuses (backlog through cancelled), goal, immediate parent task, effective space, label and pin state. Filters are stored in the URL so the view can be shared. The page shows the number of matching items and orders them by most recently updated.

### Detail pages
The shared layout: a breadcrumb, an icon and an editable title, a status dropdown, a pin button, a Markdown description (click to edit), the main content, a Comments tab, and a right panel with properties. Mobile stacks everything in a single column.
- **Realm** (goal and task properties): a top-level ticket can move to another realm after a warning, taking its whole tree, which gets new keys and a "Migrated: OLD -> NEW" comment per ticket. A child shows its realm locked with the tooltip "This ticket belongs to its parent's realm. Move the root ticket to move the whole tree." Parent pickers list other realms' tickets disabled, with "Choose a parent in this ticket's realm. Tickets can only be attached to a parent in the same realm." Creating a top-level goal, task or backlog list in "All realms" asks which realm it goes in.
- **Goal** (`/goals/LIFE-1`): a tree of its tasks (expandable when they have child tasks) and routines in manual order (drag handles), with status, progress and pin columns. "+ Add task or routine". Links sit below the tree.
- **Task** (`/tasks/LIFE-3`): a step checklist edited in place: a status circle, inline-editable text, an environment, a due date, a pin and drag-to-reorder. An "Add a step" input parses `@env` and `today` / `tomorrow` / a weekday name into fields, e.g. "call Lena tomorrow @phone". Below the steps, a "Subtasks" section shows its child tasks and routines as the same tree, with "+ Add task or routine" and a picker that moves an existing task under this one; a task with children also shows a progress bar. The properties panel shows the status, the Board pin, the parent (changeable, including none, never one of its own descendants), the deadline and the environments (derived). Links sit below the subtasks.
- **Links section** (goal, task and routine pages): links grouped by how this item reads them ("blocks", "is blocked by", "depends on", "is required by", "relates to"). Each row shows the kind icon, key, name (a link to its page) and status, with a remove button on hover. "+ Add link" picks one of the five types, so "is blocked by X" can be created from this side, and a target from a searchable picker over goals, tasks and routines that also matches keys. Board and Backlog rows show no link indicators.
- **Routine** (`/routines/LIFE-4`): the schedule line, stat cards (streak, done over the last 5 weeks, success rate), and a 5-week Mon–Sun calendar. Clicking a day cycles success → fail → skip. A legend sits under the calendar. The properties panel shows the schedule (editable), belongs to, the Focus pin, today's state, labels, spaces and created. Links sit below the description.
- **Step**: has no page.

### New step dialog (`Q`)
Text input with the same `@env` and date parsing, plus a task picker (it searches all open tasks and defaults to the last one used).

## Android widget
`apps/android` is a companion app for one large home-screen widget that shows Focus. Its launcher screen only stores the server URL, which the user enters and the app checks with a test request; no host is built in. Details are in `apps/android/README.md`.
- **Widget**: a header with the server's date, the open step count, an environment chip (Anywhere or one environment, kept per widget instance) and a refresh button; a scrolling list with Due, Routines today and Pinned, built from `GET /api/focus` with the web's rules and chips ("3d late", "today", pin age turning red after 10 days); and a footer with the last update time and a "+ Step" button that opens a native quick-add sheet.
- Step circles cycle like the web's. Routines show an empty circle when open, a filled check with the tick time and "undo" when done, and × to fail. Task headers open the task in the browser. Every tap updates the widget at once, sends the write and refreshes. The widget also refreshes every 30 minutes and, when the server is unreachable, keeps the last data with "Offline · updated HH:MM".
- **Step sheet**: tapping a step row opens a translucent activity styled as a bottom sheet over the home screen: the task breadcrumb (opens the task) and a menu (skip, pin or unpin, delete, open in Goaliath), the status circle and inline-editable text, environment, due date and Focus pin rows, Today, Tomorrow, Skip and Move… chips, the task's steps (tap to switch, circles work in place, "+ Add step"), and a comment box for the task. Changes are optimistic and revert with an inline error if the server refuses them.

## Skipped for the prototype
A History/activity tab, attachments, a full native app (the Android companion only has the Focus widget), auth, notifications and search in the web UI.

## UI controls
The controls follow Jira's look: compact styled selects, a searchable async parent picker, and styled date and time pickers. Native `<select>` and date/time inputs are not used. Every toggle is optimistic.

## Decisions after first use (2026-12-07)
- **Deleting:** a ticket can't be deleted while it has children; move or delete them first. Deleting a task takes its steps and comments with it, and deleting a routine takes its ticks and comments.
- **Routine days:** APIs list stored `success` and `fail` results plus today's `pending` when scheduled. Days not listed are skipped through today. At local midnight the server records failures for unticked scheduled building routines.

## Decisions (2026-12-08)
- **Children are manually ordered:** a goal's or project's direct projects, tasks and routines share one manual order per parent, changed by drag and drop on the Contents rows (same mechanic as the step checklist) or the MCP tool `reorder_children`. Dragging only reorders within one parent. New children, and items moved to another parent, go to the end.
- **Migrations are frozen:** a production instance exists, so never edit an applied migration in `apps/server/migrations/`. `0001_init.sql` is the baseline (see 2026-12-30), and every schema change is a new numbered file after it (`0002_…`).

## Decisions (2026-12-09)
- **Semantic search for agents (MCP only):** an opt-in `search` tool ranks every goal, project, task, routine, step and comment by meaning with EmbeddingGemma (CPU, multilingual), and `get_outline` and `get_hierarchy` give agents the tree as compact text, so they find where things belong before creating. The model downloads at runtime only when `GOALIATH_ACCEPT_GEMMA_TERMS=true`, never into the image. Vectors live in a disposable `embeddings.db` cache next to the main database, synced in the background after writes. The main schema gets no new tables. ONNX Runtime is loaded dynamically, because the statically linked prebuilt crashes at startup on CPUs without AVX. Details are in `docs/API.md`.

## Decisions (2026-12-10)
- **Projects can exist without a goal:** a project's parent is a goal, a project or none, like a task's. Goal-less projects show in the Backlog, in a "No goal" group on the Goals page, as top-level rows in the sidebar's Pinned section, and in `get_outline`'s "No goal" section before parentless tasks. Migration `0005` rebuilds the `projects` table to relax its CHECK; `db::migrate` runs migrations with foreign keys off because sqlx keeps every SQLite migration in a transaction.

## Decisions (2026-12-11)
- **Spaces scope the work:** goals, projects and tasks can carry any number of spaces, such as `household`, `homelab` or `android-launcher`. They work like labels (free-form, normalized the same way, created on first use, dropped when unused) but are separate from them and are **inherited as a union**: an item's effective spaces are its own plus every ancestor's, so setting `homelab` on a goal scopes everything under it. A child can add spaces but not remove inherited ones. Steps, routines and comments use their parent's effective spaces. Migration `0006` adds `spaces` and `item_spaces`.
- Detail pages edit the item's own spaces in a "Spaces" field of the properties panel (same view/edit pattern as Labels). Inherited spaces show first as muted, non-removable chips titled "Inherited from <ancestor>". Board cards, Backlog rows and the Goals table show effective spaces as small lavender chips after a "boxes" icon, with "+N" overflow. The Board and Backlog toolbars have a single-select "Space" filter ("All spaces" by default) kept in the URL (`?space=`), matching effective spaces. Focus and the Goals page have no space filter yet.
- MCP: `search`, `get_outline`, `search_tasks` and `get_backlog` take a `space` filter, `list_spaces` lists spaces with usage counts, and search hits and the embedded text carry the effective spaces. Details are in `docs/API.md`.

## Decisions (2026-12-15)
- **Item keys:** goals, projects and tasks get Jira-style keys such as `G-1`, `P-2` and `T-3` alongside their ID, so a person can read a key in the app and hand it to an agent. The three types share one number sequence; only the number is stored, the prefix follows the type, and numbers are never reused, even after a delete. Lookups go by the number, so a key keeps working after a future type conversion even if the prefix in hand is stale. Detail pages show the key muted next to the title (click to copy), and list rows show it in small muted text. Every MCP tool argument that names a goal, project or task also takes its key (checked against the item's type), `get_outline` and `get_hierarchy` lead each goal, project and task line with its key, `search` returns keyed items first even with semantic search off, and the task and parent pickers match keys. Routines and steps get no keys. Details are in `docs/API.md` under Item keys.

## Decisions (2026-12-18)
- **Backlog status:** goals, projects and tasks get a `backlog` status, the default for every new goal, project and task (web, MCP, CLI and the database). It replaces `draft` for goals and projects; routines keep `draft`. For projects and tasks it is an open, not-started status like `todo`, and the Backlog page and `get_backlog` list only projects and tasks in it. Goals in `backlog` show in the Goals page's Backlog group, which sits where Draft did, and never on the Backlog page. Pinning a backlog task to the Board makes it `todo` on the server, for REST and MCP alike; unpinning keeps the status, and the Board has no Backlog column (a pinned backlog task shows under To Do). An item that leaves backlog status keeps its list and position, so it returns to the same place if set back. Migration `0009` moved goals in `draft`, projects in `draft` or `todo` and unpinned tasks in `todo` to `backlog`; pinned tasks stayed `todo`.
- **Links between goals, projects and tasks:** see Links under Hierarchy and the Links section under Detail pages. Migration `0010` adds the `links` table without a CHECK on `type` or the kinds: the valid types live in one registry on the server (`links::TYPES`) and one list in the web (`linkTypes`), so a new type needs no table rebuild. Ids are polymorphic, so instead of foreign keys, `AFTER DELETE` triggers on `goals`, `projects` and `tasks` delete an item's links; a migration that rebuilds one of these tables must recreate its trigger. REST has `POST /api/links` and `DELETE /api/links/:id`, the detail responses include `links`, and MCP has `add_link` and `delete_link`, which take keys. `get_outline` and `get_hierarchy` don't show links. Details are in `docs/API.md` under Links.

## Decisions (2026-12-20)
- **Android companion for a Focus widget:** a native app in `apps/android` (Kotlin, Jetpack Glance) puts Focus on the home screen, and a translucent activity stands in for a bottom sheet, because Glance widgets can't show sheets. It uses only the existing REST API, so the server needs no changes. The server URL is set on the device and never built in. "+ Step" opens a native sheet for adding one or more steps. CI builds, lints and tests the app in an `android` job; it has no release artifact yet.

## Decisions (2026-12-27)
- **One tickets table:** migration `0011` moves goals, projects, tasks and routines into one `tickets` table with a `kind` column and one `parent_id`. Owned rows move to `ticket_labels`, `ticket_spaces`, `ticket_comments`, `ticket_links`, `backlog_entries`, `routine_schedules` and `routine_ticks`, and every relationship is a real foreign key. Deleting a ticket cascades to what it owns; a child whose parent disappears keeps its row with `parent_id` set to null. The server still refuses to delete a ticket that has children.
- **UUIDv7 ids:** every primary key is a lowercase UUIDv7 string that the server generates. The migration derives each old row's UUID from its creation time, so the old order is kept. Steps, comments, links, environments and backlog lists are named by that UUID in the API.
- **Ticket keys:** routines get `R-` keys from the same number sequence as goals, projects and tasks, and the API names every ticket only by key: REST routes are `/api/tickets/:key`, and every MCP tool takes keys. Old links that contain numeric ids, such as `/tasks/42`, stop working.
- **Parents:** only goals and projects can be parents (superseded by nested tasks below). The server accepts a parent for a goal, but the web app doesn't offer one. Routines need a parent on create.
- **Routines:** routine `draft` becomes `backlog`. Routines accept labels, spaces and links in the API, MCP and CLI; the routine page doesn't show them yet.
- **One release:** the REST and MCP changes break older clients, so the web app, CLI and Android widget move together. Take a database backup before upgrading; the migration has no way back.

## Decisions: nested tasks (2026-12-27)
- **Projects become nested tasks:** the project type is gone. A task can have child tasks and routines at any depth, alongside its own steps. A goal's parent is a goal or none, a task's is a goal, a task or none, and a routine's is a goal or a task. The server refuses any parent change that would make a ticket its own ancestor.
- **Former projects get new keys:** migration `0012` turns every project into a task with a new `T-` number from the shared sequence, in the order of the old project numbers. The old `P-` numbers are retired and never reused, and the `P` prefix is no longer a valid key. Descriptions and comments that mention an old `P-` key are left as written.
- **Progress:** a task counts its own steps plus its child tasks' units. A done child counts as complete, a cancelled child isn't counted, and a child with nothing in it counts as one unit. Goals add up their child tasks and child goals the same way.
- **Pins:** pinning a task always means the Board, and the sidebar lists pinned goals only. The Board shows each pinned task as its own card with its breadcrumb.
- **API and MCP:** `/api/projects`, the web's `/projects/...` pages, and the `create_project` and `update_project` tools are gone, with no redirect. MCP gains `create_child`, `attach_child` and `detach_parent`. Take a database backup before upgrading; the migration has no way back.

## Decisions: realms (2026-12-28)
- **Realms:** separate areas such as Life and HomeLab. Each has a name, a key prefix of 1 to 10 letters, a colour from a fixed palette (shown as its initial square; a new realm defaults to the next unused colour) and a place in the list. Migration `0013` creates Life (`LIFE`, lavender) and moves everything into it.
- **Per-realm keys:** a key is the realm's prefix and a number from that realm's own sequence, with no type prefix: goals, tasks and routines share it. Existing tickets keep their numbers, so `T-31` becomes `LIFE-31`. Old `G-`, `T-`, `R-` and `P-` keys are rejected with no alias, and `G`, `T`, `R` and `P` can never be realm prefixes.
- **Prefix changes:** allowed after a warning. They give every ticket in the realm a new key with the same number, and the old prefix is retired for good: it never resolves and can never be used again. Deleting a realm, allowed only when it is empty and not the last one, retires its prefix too.
- **Trees stay in one realm:** a top-level create needs a realm everywhere (API, MCP, CLI and web); a child takes its parent's. The server refuses attaching across realms and moving a child on its own; the web disables those controls with a tooltip. Moving a top-level ticket moves its whole tree, gives every ticket the destination's next number and writes an ordinary comment on each, such as "Migrated: LIFE-123 -> HMLB-5".
- **Reads:** every list read and search takes an optional realm filter and covers all realms without it. Labels, spaces and environments are shared by every realm. Take a database backup before upgrading; the migration has no way back, and keys in older links and notes stop resolving.

## Decisions: squashed migrations (2026-12-30)
- **One baseline migration:** the thirteen migrations `0001` to `0013` are replaced by a single `0001_init.sql` that creates the current schema directly, with the same tables, constraints, indexes, triggers and fresh-install rows (the realm Life and four environments) as the old chain, with two deliberate changes: `tickets.realm_id` and `backlog_lists.realm_id` lose their `''` default, so an insert must name a realm, and `project` is no longer an allowed `tickets.type`. `realm_id` also moved next to `id` in both tables. The migration numbers in earlier entries name the old chain, which stays in git history. `db::migrate` still runs the migrator with foreign keys off (see 2026-12-10), but no longer prepares ids in Rust: the seed rows build their UUIDv7 ids in SQL.
- **Old databases don't open:** this release refuses a database created by v0.24.0 or earlier at startup, before any migration runs, and says so. Its data is not changed, though opening it switches a database in another journal mode to WAL. Keep running v0.24.0 on such a database, or start with a new one. Production data moves to a fresh database with a one-off copy script that is not part of the repo.

## Post-prototype direction (2026-12-13)
- **Type conversion is deferred:** converting between goals, projects and tasks is not built into the prototype. They live in separate tables, so conversion would create a new row with a new ID, move comments, labels and spaces, re-point children between `parent_goal_id` and `parent_project_id`, map statuses and drop fields. That is too many moving parts for the prototype.
- **One items table:** the post-prototype solution keeps goals, projects and tasks in one table, so an item keeps its ID when its type changes. Comments, labels and spaces stay attached without changes. Parents use one `parent_id` instead of `parent_goal_id` and `parent_project_id`. Done in migration `0011`, with routines in the same table (see 2026-12-27).
- **Workflows instead of per-type statuses:** each type's statuses and transitions are defined in code, not in the database. An item's type alone determines its workflow, so there is no `workflow_type` column, and changing the type switches the workflow.
- **Conversion screen:** fields aren't dropped silently. The user picks which status in the new workflow the item's current status becomes.
- **Deadline on every type:** deadline becomes an optional field on goals, projects and tasks, not only on tasks. The column and the API field exist on every ticket since migration `0011`; only the task UI shows it.
- **Children rules stay:** superseded by nested tasks (2026-12-27). Tasks couldn't have child items, so a goal or project converts to a task only when it has no children (child projects, tasks or routines). The UI disables that conversion and explains why. A task's steps are the open question for task → project/goal.
- **Goal color is gone:** migration `0011` drops the goal color, and the API no longer accepts or returns it.
