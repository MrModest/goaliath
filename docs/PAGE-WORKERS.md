You are building pages of a throwaway PROTOTYPE app, Goaliath (a personal goal/task tracker), in /home/me/projects/goaliath/apps/web (React + Vite SPA, TanStack Router file routes in src/routes, TanStack Query, shadcn UI from packages/ui). Read docs/SPEC.md (the Pages section) and docs/API.md first, then look at the mockups named below in docs/mockups/. The mockups show the vibe and the UX, not a pixel target. The app is called Goaliath.

Reuse the existing shared layer. Do NOT rewrite it:
- src/lib/api.ts holds query/mutation hooks for every endpoint; src/lib/api-types.ts holds the types.
- src/components/index.ts exports: KindIcon, Breadcrumb, StatusBadge, StatusSelect, StepCircle, DueChip, EnvChip, PinButton, ProgressBar, StepSegments, Markdown, MarkdownEditor, Comments({kind,id}), NewStepDialog; src/lib/parse-step.ts holds parseStep(input, environments, today).

Rules:
- Other workers are editing other route files at the same time. Only edit the route files you own (listed below) plus NEW files you create under src/components/<your-area>/. If you truly need a change in a shared component or in api.ts, keep it minimal and additive (a new optional prop or a new hook). Never change existing signatures.
- When adding a dependency, use `pnpm --filter web add <pkg>`. Use pnpm only.
- Do NOT git commit. Don't touch apps/server.
- It's a prototype: keep it simple, no tests, but it must actually work. It must be responsive: dense desktop layout, single-column mobile layout below md (see mobile-*.png).
- The backend may be running at :3000 (check with `curl localhost:3000/api/sidebar`). If it isn't, start it: `cd apps/server && GOALIATH_DB=/tmp/goaliath-<yourarea>.db cargo run -- --seed-demo`. If it doesn't build yet, code against API.md and say so.
- Before you finish, run `pnpm --filter web typecheck` and `pnpm --filter web build`. If you have a browser tool (Playwright/Chromium), smoke-test your pages against the running backend with `pnpm dev`.
- Reply briefly: what works, what is unverified, and any change to shared files.
