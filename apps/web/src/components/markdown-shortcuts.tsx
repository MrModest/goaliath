import { useRef, useState } from "react"
import type { ClipboardEvent, KeyboardEvent } from "react"
import { Button } from "@workspace/ui/components/button"
import { Popover, PopoverContent } from "@workspace/ui/components/popover"

const mac = /Mac|iPhone|iPad/.test(navigator.platform)
const mod = mac ? "⌘" : "Ctrl+"
const wrappers: Record<string, string> = { b: "**", i: "_", e: "`" }
const urlPattern = /^https?:\/\/\S+$/

type Link = { el: HTMLTextAreaElement; start: number; end: number }

/** Replace [start, end) through the native undo stack, then select [selStart, selEnd). */
function replace(
  el: HTMLTextAreaElement,
  start: number,
  end: number,
  text: string,
  selStart: number,
  selEnd: number
) {
  el.focus()
  el.setSelectionRange(start, end)
  if (!document.execCommand("insertText", false, text)) {
    // ponytail: fallback keeps React state right but is not undoable
    el.setRangeText(text, start, end, "end")
    el.dispatchEvent(new Event("input", { bubbles: true }))
  }
  el.setSelectionRange(selStart, selEnd)
}

function toggleWrap(el: HTMLTextAreaElement, marker: string) {
  const { value, selectionStart: s, selectionEnd: e } = el
  const n = marker.length
  const sel = value.slice(s, e)
  if (value.slice(s - n, s) === marker && value.slice(e, e + n) === marker)
    replace(el, s - n, e + n, sel, s - n, e - n)
  else if (
    sel.length >= 2 * n &&
    sel.startsWith(marker) &&
    sel.endsWith(marker)
  )
    replace(el, s, e, sel.slice(n, -n), s, e - 2 * n)
  else replace(el, s, e, marker + sel + marker, s + n, e + n)
}

function insertLink(link: Link, url: string, text: string) {
  const md = !text || text === url ? `<${url}>` : `[${text}](${url})`
  replace(
    link.el,
    link.start,
    link.end,
    md,
    link.start + md.length,
    link.start + md.length
  )
}

/** Markdown formatting keys for a textarea: spread `onKeyDown`/`onPaste`/`title`, render `popover`. */
export function useMarkdownShortcuts() {
  const [link, setLink] = useState<Link | null>(null)
  const urlRef = useRef<HTMLInputElement>(null)
  const textRef = useRef<HTMLInputElement>(null)

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    const el = event.currentTarget
    if (event.nativeEvent.isComposing || el.readOnly || event.altKey) return
    if (
      !(mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey)
    )
      return
    const key = event.key.toLowerCase()
    const marker =
      key === "s" ? event.shiftKey && "~~" : !event.shiftKey && wrappers[key]
    if (key === "u")
      event.preventDefault() // Markdown has no underline; just keep the browser out
    else if (key === "k" && !event.shiftKey) {
      event.preventDefault()
      setLink({ el, start: el.selectionStart, end: el.selectionEnd })
    } else if (marker) {
      event.preventDefault()
      toggleWrap(el, marker)
    }
  }

  function onPaste(event: ClipboardEvent<HTMLTextAreaElement>) {
    const el = event.currentTarget
    const url = event.clipboardData.getData("text/plain").trim()
    const { selectionStart: s, selectionEnd: e } = el
    if (el.readOnly || s === e || !urlPattern.test(url)) return
    event.preventDefault()
    insertLink({ el, start: s, end: e }, url, el.value.slice(s, e))
  }

  function close() {
    if (!link) return
    setLink(null)
    link.el.focus()
    link.el.setSelectionRange(link.start, link.end)
  }

  function submit() {
    const url = urlRef.current?.value.trim()
    if (!link || !url) return urlRef.current?.focus()
    insertLink(link, url, textRef.current?.value.trim() ?? "")
    setLink(null)
  }

  const selected = link ? link.el.value.slice(link.start, link.end) : ""
  const popover = (
    <Popover open={!!link} onOpenChange={(open) => !open && close()}>
      {link && (
        <PopoverContent
          anchor={link.el}
          finalFocus={false}
          className="grid w-72 max-w-[calc(100vw-2rem)] gap-2 p-3"
        >
          <div
            className="grid gap-2"
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.nativeEvent.isComposing) return
              event.preventDefault()
              event.stopPropagation()
              submit()
            }}
          >
            <label className="grid gap-1 text-xs text-muted-foreground">
              URL
              <input
                ref={urlRef}
                className="field-control"
                autoFocus
                placeholder="https://"
                defaultValue={urlPattern.test(selected) ? selected : ""}
              />
            </label>
            <label className="grid gap-1 text-xs text-muted-foreground">
              Display text
              <input
                ref={textRef}
                className="field-control"
                defaultValue={selected}
              />
            </label>
            <div className="flex justify-end gap-2">
              <Button type="button" size="sm" variant="ghost" onClick={close}>
                Cancel
              </Button>
              <Button type="button" size="sm" onClick={submit}>
                Insert
              </Button>
            </div>
          </div>
        </PopoverContent>
      )}
    </Popover>
  )

  return {
    onKeyDown,
    onPaste,
    title: `Markdown · ${mod}B bold · ${mod}I italic · ${mod}${mac ? "⇧" : "Shift+"}S strike · ${mod}E code · ${mod}K link`,
    popover,
    /** True while the link popover holds focus; textareas must not treat that as a blur. */
    linkOpen: !!link,
  }
}
