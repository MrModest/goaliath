import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { createRouter, RouterProvider } from "@tanstack/react-router"
import { ThemeProvider } from "@/components/theme-provider"
import { routeTree } from "./routeTree.gen"
import "@workspace/ui/globals.css"
import "./shell.css"
import "./shared.css"
import "./motion.css"

// After a redeploy, an open tab's lazy route chunks are gone: reload to get the new build (at most every 10s, so no loop).
window.addEventListener("vite:preloadError", () => {
  const last = Number(sessionStorage.getItem("goaliath:chunk-reload"))
  if (Date.now() - last < 10_000) return
  sessionStorage.setItem("goaliath:chunk-reload", String(Date.now()))
  window.location.reload()
})

const router = createRouter({ routeTree, defaultViewTransition: true })
// Writes are optimistic and refetch in the background, so cached pages can be reused for a while.
const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 10_000, refetchOnWindowFocus: true } },
})

declare module "@tanstack/react-router" {
  interface Register { router: typeof router }
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ThemeProvider defaultTheme="dark">
      <QueryClientProvider client={queryClient}><RouterProvider router={router} /></QueryClientProvider>
    </ThemeProvider>
  </StrictMode>
)

if ("serviceWorker" in navigator && import.meta.env.PROD) navigator.serviceWorker.register("/sw.js")
