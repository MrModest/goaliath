import { createRootRoute, Link, Outlet } from "@tanstack/react-router"
import { ClipboardList, Columns3, List, Moon, Pin, Plus, RefreshCw, Sun, Target } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { useTheme } from "@/components/theme-provider"

const nav = [
  { to: "/", label: "Focus", icon: Pin },
  { to: "/board", label: "Board", icon: Columns3 },
  { to: "/goals", label: "Goals", icon: Target },
  { to: "/routines", label: "Routines", icon: RefreshCw },
  { to: "/backlog", label: "Backlog", icon: List },
] as const

function Navigation({ mobile = false }: { mobile?: boolean }) {
  const items = mobile ? [nav[0], nav[1], nav[4], nav[2], nav[3]] : nav
  return <nav className={mobile ? "mobile-nav" : "sidebar-nav"} aria-label="Main navigation">
    {items.map(({ to, label, icon: Icon }) => <Link key={to} to={to} activeOptions={{ exact: to === "/" }} activeProps={{ className: "active" }}>
      <span className="nav-icon"><Icon size={18} /></span><span>{label}</span>
    </Link>)}
  </nav>
}

function Shell() {
  const { theme, setTheme } = useTheme()
  return <div className="shell">
    <aside className="sidebar">
      <div className="brand"><span className="brand-mark">G</span> Goaliath</div>
      <Button className="new-step" disabled title="Coming soon"><Plus size={16} /> New step <kbd>Q</kbd></Button>
      <Navigation />
      <section className="sidebar-section"><h2><Pin size={13} /> Pinned</h2><p>No pinned items yet</p></section>
      <section className="sidebar-section"><h2><ClipboardList size={13} /> Task environments</h2><p>No environments yet</p></section>
      <button className="theme-toggle" onClick={() => setTheme(theme === "dark" ? "light" : "dark")}>
        {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />} {theme === "dark" ? "Light theme" : "Dark theme"}
      </button>
    </aside>
    <main className="content"><Outlet /></main>
    <Button className="floating-add" size="icon" disabled title="Coming soon" aria-label="New step (coming soon)"><Plus size={24} /></Button>
    <Navigation mobile />
  </div>
}

export const Route = createRootRoute({ component: Shell })
