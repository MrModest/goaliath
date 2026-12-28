import { toast } from "sonner"
import type { ItemKey as Key } from "@/lib/api-types"

/** The muted Jira-style key ("LIFE-3"). `copy` makes it a button that copies the key. */
export function ItemKey({ value, copy = false }: { value: Key; copy?: boolean }) {
  if (!copy) return <span className="item-key">{value}</span>
  return (
    <button
      type="button"
      className="item-key item-key-copy"
      title={`Copy ${value}`}
      aria-label={`Copy key ${value}`}
      onClick={() =>
        copyText(value).then(
          () => toast(`Copied ${value}`),
          () => toast.error(`Could not copy ${value}`)
        )
      }
    >
      {value}
    </button>
  )
}

// The Clipboard API needs a secure context; the app often runs over plain HTTP on the LAN.
async function copyText(text: string) {
  if (navigator.clipboard && window.isSecureContext)
    return navigator.clipboard.writeText(text)
  const area = document.createElement("textarea")
  area.value = text
  area.style.position = "fixed"
  area.style.opacity = "0"
  document.body.append(area)
  area.select()
  const ok = document.execCommand("copy")
  area.remove()
  if (!ok) throw new Error("copy failed")
}
