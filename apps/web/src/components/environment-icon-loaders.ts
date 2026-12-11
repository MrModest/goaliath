import type { Icon } from "@phosphor-icons/react"

const modules = import.meta.glob<Record<string, Icon>>(
  "/node_modules/@phosphor-icons/react/dist/csr/*.es.js",
)
const prefix = "/node_modules/@phosphor-icons/react/dist/csr/"
const suffix = ".es.js"

export async function loadEnvironmentIcon(name: string) {
  const module = await modules[`${prefix}${name}${suffix}`]?.()
  return module?.[`${name}Icon`]
}

let names: string[] | undefined

export function environmentIconNames() {
  return names ??= Object.keys(modules)
    .map((path) => path.slice(prefix.length, -suffix.length))
    .filter((name) => /^[A-Z][A-Za-z0-9]{1,40}$/.test(name))
    .sort()
}
