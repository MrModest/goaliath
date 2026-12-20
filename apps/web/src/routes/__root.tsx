import { useEffect, useEffectEvent, useRef, useState } from "react"
import { createRootRoute, Link, Outlet, useMatch, useNavigate } from "@tanstack/react-router"
import {
  Columns3,
  List,
  ListFilter,
  Moon,
  PanelLeft,
  Pin,
  Plus,
  RefreshCw,
  Sun,
  Target,
} from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { Toaster } from "sonner"
import { EnvironmentEditor } from "@/components/environment-editor"
import { EnvironmentIcon } from "@/components/environment-icon"
import { useTheme } from "@/components/theme-provider"
import { KindIcon } from "@/components/kind-icon"
import { NewStepDialog } from "@/components/new-step-dialog"
import { useSidebar } from "@/lib/api"
import { usePersistedFlag } from "@/lib/persisted-flag"
import type { Sidebar as SidebarData } from "@/lib/api-types"

const nav = [
  { to: "/", key: "focus", label: "Focus", icon: Pin },
  { to: "/board", key: "board", label: "Board", icon: Columns3 },
  { to: "/goals", key: "goals", label: "Goals", icon: Target },
  { to: "/routines", key: "routines", label: "Routines", icon: RefreshCw },
  { to: "/backlog", key: "backlog", label: "Backlog", icon: List },
  { to: "/items", key: "items", label: "All items", icon: ListFilter },
] as const

function Navigation({
  mobile = false,
  counts,
}: {
  mobile?: boolean
  counts?: SidebarData["counts"]
}) {
  const items = mobile ? [nav[0], nav[1], nav[4], nav[2], nav[3]] : nav
  return (
    <nav
      className={mobile ? "mobile-nav" : "sidebar-nav"}
      aria-label="Main navigation"
    >
      {items.map(({ to, key, label, icon: Icon }) => (
        <Link
          key={to}
          to={to}
          activeOptions={{ exact: to === "/" }}
          activeProps={{ className: "active" }}
        >
          <span className="nav-icon">
            {key === "goals" ? <KindIcon kind="goal" size={18} /> : key === "routines" ? <KindIcon kind="routine" size={18} /> : <Icon size={18} />}
          </span>
          <span>{label}</span>
          {!mobile && counts && key !== "items" && (
            <span className="sidebar-count">{counts[key]}</span>
          )}
        </Link>
      ))}
    </nav>
  )
}

function SidebarSections({
  data,
  error,
  isPending,
  onEdit,
  onNavigate,
}: {
  data?: SidebarData
  error: Error | null
  isPending: boolean
  onEdit: () => void
  onNavigate?: () => void
}) {
  return (
    <>
      {error && (
        <p className="sidebar-error" role="status">
          {error.message}
        </p>
      )}
      <section className="sidebar-section">
        <h2>
          <Pin size={13} /> Pinned
        </h2>
        <ul className="sidebar-list">
          {data?.pinned.map(({ goal, projects }) => (
            <li key={goal.id}>
              <Link
                onClick={onNavigate}
                to="/goals/$goalId"
                params={{ goalId: String(goal.id) }}
                className={goal.pinned ? undefined : "muted"}
              >
                <KindIcon kind="goal" />
                <span className="sidebar-name">{goal.name}</span>
                {goal.pinned && (
                  <span className="sidebar-count">
                    {Math.round(
                      (100 * goal.progress.done) / (goal.progress.total || 1)
                    )}
                    %
                  </span>
                )}
              </Link>
              {!!projects.length && (
                <ul className="sidebar-projects">
                  {projects.map((project) => (
                    <li key={project.id}>
                      <Link
                        onClick={onNavigate}
                        to="/projects/$projectId"
                        params={{ projectId: String(project.id) }}
                      >
                        <KindIcon kind="project" />
                        <span className="sidebar-name">{project.name}</span>
                        <span className="sidebar-count">
                          {project.progress.done}/{project.progress.total}
                        </span>
                      </Link>
                    </li>
                  ))}
                </ul>
              )}
            </li>
          ))}
          {data?.pinned_projects.map((project) => (
            <li key={`project-${project.id}`}>
              <Link
                onClick={onNavigate}
                to="/projects/$projectId"
                params={{ projectId: String(project.id) }}
              >
                <KindIcon kind="project" />
                <span className="sidebar-name">{project.name}</span>
                <span className="sidebar-count">
                  {project.progress.done}/{project.progress.total}
                </span>
              </Link>
            </li>
          ))}
        </ul>
        {isPending && <p role="status">Loading sidebar…</p>}
        {data?.pinned.length === 0 && data.pinned_projects.length === 0 && (
          <p>No pinned items yet</p>
        )}
        <Link className="sidebar-all-goals" to="/goals" onClick={onNavigate}>
          All goals →
        </Link>
      </section>
      <section className="sidebar-section">
        <h2>
          <KindIcon kind="task" size={13} /> Task environments
          <button
            type="button"
            className="text-action ml-auto normal-case"
            onClick={onEdit}
          >
            Edit
          </button>
        </h2>
        <ul className="sidebar-list">
          {data?.environments.map((environment) => (
            <li key={environment.id}>
              <Link
                onClick={onNavigate}
                to="/"
                search={{ env: environment.id }}
                activeOptions={{ exact: true, includeSearch: true }}
                activeProps={{ className: "active" }}
              >
                <EnvironmentIcon icon={environment.icon} color={environment.color} size={18} />
                <span className="sidebar-name">{environment.name}</span>
                <span className="sidebar-count">{environment.count}</span>
              </Link>
            </li>
          ))}
        </ul>
        {data?.environments.length === 0 && <p>No environments yet</p>}
      </section>
    </>
  )
}

declare const __APP_VERSION__: string

const mac = /Mac|iPhone|iPad/.test(navigator.platform)
const toggleKey = mac ? "⌘[" : "Ctrl+["

function ThemeToggle() {
  const { theme, setTheme } = useTheme()
  return (
    <div className="theme-toggle">
      <button
        className="flex items-center gap-2"
        type="button"
        onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
      >
        {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}{" "}
        {theme === "dark" ? "Light theme" : "Dark theme"}
      </button>
      <span className="ml-auto text-[11px] opacity-70">v{__APP_VERSION__}</span>
    </div>
  )
}

function Shell() {
  const { theme } = useTheme()
  const { data, isPending, error } = useSidebar()
  // The Android widget's "+ Step" button opens /?new-step.
  const [newStepOpen, setNewStepOpen] = useState(() =>
    new URLSearchParams(window.location.search).has("new-step")
  )
  const navigate = useNavigate()
  useEffect(() => {
    if (new URLSearchParams(window.location.search).has("new-step"))
      void navigate({ to: "/", replace: true })
  }, [navigate])
  const more = useRef<HTMLDialogElement>(null)
  const environmentEditor = useRef<HTMLDialogElement>(null)
  const taskId = useMatch({
    from: "/tasks/$taskId",
    shouldThrow: false,
    select: (match) => Number(match.params.taskId),
  })
  const editEnvironments = () => environmentEditor.current?.showModal()
  const [collapsed, setCollapsed] = usePersistedFlag("goaliath.sidebar-collapsed")
  const [peek, setPeek] = useState(false)
  const peekTimer = useRef<number>(undefined)
  const openPeek = () => {
    window.clearTimeout(peekTimer.current)
    setPeek(true)
  }
  const closePeek = () => {
    window.clearTimeout(peekTimer.current)
    peekTimer.current = window.setTimeout(() => setPeek(false), 250)
  }
  const toggleSidebar = () => {
    window.clearTimeout(peekTimer.current)
    setPeek(false)
    setCollapsed(!collapsed)
  }
  const toggleFromKeyboard = useEffectEvent(toggleSidebar)
  const toggleLabel = `${collapsed ? "Expand" : "Collapse"} sidebar (${toggleKey})`

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.key !== "[" || !(mac ? event.metaKey : event.ctrlKey) || event.altKey || event.repeat) return
      const target = event.target
      if (
        target instanceof HTMLElement &&
        (target.isContentEditable || target.closest("input, textarea, select"))
      )
        return
      event.preventDefault()
      toggleFromKeyboard()
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [])

  useEffect(() => {
    function quickAdd(event: KeyboardEvent) {
      if (
        event.key.toLowerCase() !== "q" ||
        event.repeat ||
        event.isComposing ||
        event.defaultPrevented ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        newStepOpen
      )
        return
      const target = event.target
      if (
        target instanceof HTMLElement &&
        (target.isContentEditable ||
          target.closest("input, textarea, select, dialog"))
      )
        return
      if (
        document.querySelector(
          "dialog[open], [role='dialog'][aria-modal='true']"
        )
      )
        return
      event.preventDefault()
      setNewStepOpen(true)
    }
    window.addEventListener("keydown", quickAdd)
    return () => window.removeEventListener("keydown", quickAdd)
  }, [newStepOpen])

  return (
    <div className="shell" data-collapsed={collapsed} data-peek={peek}>
      {collapsed && (
        <>
          <div className="sidebar-hot" onPointerEnter={openPeek} onPointerLeave={closePeek} />
          <div className="sidebar-corner" onPointerEnter={openPeek} onPointerLeave={closePeek}>
            <button type="button" className="sidebar-toggle" aria-label="Expand sidebar" aria-keyshortcuts={mac ? "Meta+[" : "Control+["} title={toggleLabel} onClick={toggleSidebar}>
              <PanelLeft size={18} />
            </button>
            <span className="brand-mark">G</span>
          </div>
        </>
      )}
      <aside className="sidebar" onPointerEnter={openPeek} onPointerLeave={closePeek}>
        <div className="brand">
          <span className="brand-mark">G</span> Goaliath
          <button type="button" className="sidebar-toggle" aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"} aria-keyshortcuts={mac ? "Meta+[" : "Control+["} title={toggleLabel} onClick={toggleSidebar}>
            <PanelLeft size={18} />
          </button>
        </div>
        <Button
          className="new-step"
          onClick={() => setNewStepOpen(true)}
          aria-keyshortcuts="Q"
        >
          <Plus size={16} /> New step <kbd>Q</kbd>
        </Button>
        <Navigation counts={data?.counts} />
        <SidebarSections
          data={data}
          error={error}
          isPending={isPending}
          onEdit={editEnvironments}
        />
        <ThemeToggle />
      </aside>
      <header className="mobile-header">
        <div className="brand">
          <span className="brand-mark">G</span> Goaliath
        </div>
        <Button
          type="button"
          size="icon"
          variant="ghost"
          aria-label="More"
          onClick={() => more.current?.showModal()}
        >
          <span className="text-xl" aria-hidden="true">
            ⋯
          </span>
        </Button>
      </header>
      <dialog
        ref={more}
        className="new-step-dialog"
        aria-labelledby="mobile-more-title"
      >
        <div className="dialog-heading">
          <h2 id="mobile-more-title">More</h2>
          <form method="dialog">
            <Button type="submit" variant="ghost" size="sm">
              Close
            </Button>
          </form>
        </div>
        <Link className="sidebar-all-goals" to="/items" onClick={() => more.current?.close()}>
          All items
        </Link>
        <SidebarSections
          data={data}
          error={error}
          isPending={isPending}
          onEdit={editEnvironments}
          onNavigate={() => more.current?.close()}
        />
        <ThemeToggle />
      </dialog>
      <EnvironmentEditor
        dialog={environmentEditor}
        environments={data?.environments ?? []}
      />
      <main className="content">
        <Outlet />
      </main>
      <Button
        className="floating-add"
        size="icon"
        aria-label="New step"
        onClick={() => setNewStepOpen(true)}
      >
        <Plus size={24} />
      </Button>
      <Navigation mobile />
      <NewStepDialog
        open={newStepOpen}
        onOpenChange={setNewStepOpen}
        taskId={taskId}
      />
      <Toaster
        theme={theme}
        position="bottom-center"
        mobileOffset={{ bottom: 76 }}
      />
    </div>
  )
}

export const Route = createRootRoute({ component: Shell })
