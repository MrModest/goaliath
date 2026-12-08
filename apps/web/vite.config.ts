import { readFileSync } from "node:fs"
import { resolve } from "node:path"
import tailwindcss from "@tailwindcss/vite"
import { tanstackRouter } from "@tanstack/router-plugin/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vite"

export default defineConfig({
  plugins: [tanstackRouter({ target: "react", autoCodeSplitting: true }), react(), tailwindcss()],
  define: {
    __APP_VERSION__: JSON.stringify(
      readFileSync(resolve(import.meta.dirname, "../../version.txt"), "utf8").trim()
    ),
  },
  resolve: { alias: { "@": resolve(import.meta.dirname, "./src") } },
  server: { proxy: { "/api": "http://localhost:3000", "/mcp": "http://localhost:3000" } },
})
