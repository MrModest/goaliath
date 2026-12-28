import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react"
import {
  Check,
  ChevronsUpDown,
  Plus,
  Settings,
  ArrowUp,
  ArrowDown,
} from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@workspace/ui/components/popover"
import {
  useCreateRealm,
  useDeleteRealm,
  useRealms,
  useUpdateRealm,
} from "@/lib/api"
import type { Realm, RealmColor } from "@/lib/api-types"
import {
  realmColors,
  reservedPrefixes,
  setRealm,
  suggestPrefix,
  useRealm,
} from "@/lib/realm"

/** The coloured initial square of a realm; dashed for All realms. */
export function RealmMark({
  realm,
  small,
}: {
  realm?: Pick<Realm, "name" | "color">
  small?: boolean
}) {
  return (
    <span
      className={["realm-mark", small && "sm", !realm && "all"]
        .filter(Boolean)
        .join(" ")}
      style={
        realm
          ? ({ "--c": realmColors[realm.color] } as React.CSSProperties)
          : undefined
      }
      aria-hidden="true"
    >
      {realm ? realm.name.trim()[0]?.toUpperCase() : "∗"}
    </span>
  )
}

export function RealmPrefix({ prefix }: { prefix: string }) {
  return <span className="realm-prefix">{prefix}</span>
}

/** The realms, and the current one; an unknown stored prefix falls back to All realms. */
export function useCurrentRealm() {
  const prefix = useRealm()
  const { data: realms } = useRealms()
  const realm = realms?.find((r) => r.prefix === prefix)
  useEffect(() => {
    if (realms && prefix && !realm) setRealm(null)
  }, [realms, prefix, realm])
  return {
    realms: realms ?? [],
    realm,
    prefix: realm ? prefix : realms ? null : prefix,
  }
}

function RealmMenu({
  onPick,
  onNew,
  onManage,
  label,
}: {
  onPick: () => void
  onNew: () => void
  onManage: () => void
  label: string
}) {
  const { realms, realm } = useCurrentRealm()
  const item = (
    key: string,
    on: boolean,
    mark: ReactNode,
    name: string,
    prefix: string | null,
    pick: () => void
  ) => (
    <button
      key={key}
      type="button"
      className="realm-item"
      data-current={on}
      aria-current={on || undefined}
      onClick={() => {
        pick()
        onPick()
      }}
    >
      {mark}
      <span className="realm-item-name">{name}</span>
      <span className="realm-item-end">
        {prefix && <RealmPrefix prefix={prefix} />}
        <span className="realm-check">{on && <Check size={14} />}</span>
      </span>
    </button>
  )
  return (
    <div className="realm-menu" role="menu" aria-label={label}>
      <div className="realm-menu-label">{label}</div>
      {realms.map((r) =>
        item(
          r.prefix,
          r.prefix === realm?.prefix,
          <RealmMark realm={r} small />,
          r.name,
          r.prefix,
          () => setRealm(r.prefix)
        )
      )}
      <hr />
      {item("all", !realm, <RealmMark small />, "All realms", null, () =>
        setRealm(null)
      )}
      <hr />
      <button
        type="button"
        className="realm-item muted"
        onClick={() => {
          onPick()
          onNew()
        }}
      >
        <Plus size={16} /> New realm…
      </button>
      <button
        type="button"
        className="realm-item muted"
        onClick={() => {
          onPick()
          onManage()
        }}
      >
        <Settings size={16} /> Manage realms
      </button>
    </div>
  )
}

/** Replaces the app name in the corner: the current realm, opening a list of realms (a bottom sheet on mobile). */
export function RealmSwitcher({
  mobile = false,
  children,
}: {
  mobile?: boolean
  children?: ReactNode
}) {
  const { realm } = useCurrentRealm()
  const [open, setOpen] = useState(false)
  const sheet = useRef<HTMLDialogElement>(null)
  const newRealm = useRef<HTMLDialogElement>(null)
  const manage = useRef<HTMLDialogElement>(null)
  const button = (
    <>
      <RealmMark realm={realm} />
      <span className="realm-switcher-name">{realm?.name ?? "All realms"}</span>
      {realm && <RealmPrefix prefix={realm.prefix} />}
      <ChevronsUpDown size={14} className="realm-caret" />
    </>
  )
  const openNew = () => newRealm.current?.showModal()
  const openManage = () => manage.current?.showModal()
  return (
    <div className="realm-switcher-row">
      {mobile ? (
        <>
          <button
            type="button"
            className="realm-switcher"
            aria-haspopup="dialog"
            aria-label="Switch realm"
            onClick={() => sheet.current?.showModal()}
          >
            {button}
          </button>
          <dialog
            ref={sheet}
            className="realm-sheet"
            aria-label="Switch realm"
            onClick={(event) =>
              event.target === sheet.current && sheet.current?.close()
            }
          >
            <div className="realm-sheet-grab" />
            <RealmMenu
              label="Switch realm"
              onPick={() => sheet.current?.close()}
              onNew={openNew}
              onManage={openManage}
            />
          </dialog>
        </>
      ) : (
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverTrigger className="realm-switcher" aria-label="Switch realm">
            {button}
          </PopoverTrigger>
          <PopoverContent className="w-[236px] p-1" sideOffset={6}>
            <RealmMenu
              label="Realms"
              onPick={() => setOpen(false)}
              onNew={openNew}
              onManage={openManage}
            />
          </PopoverContent>
        </Popover>
      )}
      {children}
      <NewRealmDialog dialog={newRealm} />
      <ManageRealmsDialog dialog={manage} />
    </div>
  )
}

const colors = Object.keys(realmColors) as RealmColor[]

function Swatches({
  value,
  onChange,
  disabled,
}: {
  value: RealmColor
  onChange: (color: RealmColor) => void
  disabled?: boolean
}) {
  return (
    <div className="realm-swatches" role="radiogroup" aria-label="Colour">
      {colors.map((color) => (
        <button
          key={color}
          type="button"
          role="radio"
          aria-checked={value === color}
          aria-label={color}
          title={color}
          disabled={disabled}
          style={{ "--c": realmColors[color] } as React.CSSProperties}
          onClick={() => onChange(color)}
        />
      ))}
    </div>
  )
}

/** Why a prefix can't be used, from what the client knows; retired prefixes come back from the server. */
function prefixProblem(prefix: string, realms: Realm[], own?: string) {
  if (!prefix) return undefined
  if (reservedPrefixes.includes(prefix))
    return `Prefix ${prefix} is reserved: G, T, R and P were the type prefixes of old keys.`
  const clash = realms.find((r) => r.prefix === prefix && r.prefix !== own)
  return clash && `Prefix ${prefix} is already used by ${clash.name}.`
}

const cleanPrefix = (value: string) =>
  value
    .toUpperCase()
    .replace(/[^A-Z]/g, "")
    .slice(0, 10)

function nextColor(realms: Realm[]) {
  const used = (color: RealmColor) =>
    realms.filter((r) => r.color === color).length
  return colors.reduce(
    (best, color) => (used(color) < used(best) ? color : best),
    colors[0]
  )
}

function NewRealmDialog({
  dialog,
}: {
  dialog: RefObject<HTMLDialogElement | null>
}) {
  const { realms } = useCurrentRealm()
  const create = useCreateRealm()
  const [name, setName] = useState("")
  const [typed, setTyped] = useState<string>()
  const [color, setColor] = useState<RealmColor>()
  const prefix = typed ?? suggestPrefix(name)
  const problem = prefixProblem(prefix, realms)
  const shown = color ?? nextColor(realms)
  const reset = () => {
    setName("")
    setTyped(undefined)
    setColor(undefined)
    create.reset()
  }
  return (
    <dialog
      ref={dialog}
      className="new-step-dialog w-[calc(100%-32px)]"
      aria-labelledby="new-realm-title"
      onClose={reset}
    >
      <div className="dialog-heading">
        <h2 id="new-realm-title">New realm</h2>
        <form method="dialog">
          <Button type="submit" variant="ghost" size="sm">
            Close
          </Button>
        </form>
      </div>
      <form
        className="new-step-form mt-3"
        onSubmit={async (event) => {
          event.preventDefault()
          if (!name.trim() || !prefix || problem) return
          try {
            await create.mutateAsync({
              name: name.trim(),
              prefix,
              color: shown,
            })
            dialog.current?.close()
          } catch {
            // shown below
          }
        }}
      >
        <label htmlFor="realm-name">Name</label>
        <input
          id="realm-name"
          className="field-control"
          value={name}
          required
          autoComplete="off"
          onChange={(event) => setName(event.target.value)}
        />
        <label htmlFor="realm-prefix">Key prefix</label>
        <input
          id="realm-prefix"
          className="field-control font-mono tracking-wider"
          value={prefix}
          required
          autoComplete="off"
          aria-invalid={Boolean(problem)}
          aria-describedby="realm-prefix-help"
          onChange={(event) => setTyped(cleanPrefix(event.target.value))}
        />
        {problem && (
          <p className="field-error" role="alert">
            {problem}
          </p>
        )}
        <p id="realm-prefix-help" className="text-xs text-muted-foreground">
          1–10 capital letters. Tickets will be numbered {prefix || "PREFIX"}-1,{" "}
          {prefix || "PREFIX"}-2…
        </p>
        <label>Colour</label>
        <Swatches value={shown} onChange={setColor} />
        {create.error && (
          <p className="field-error" role="alert">
            {create.error.message}
          </p>
        )}
        <div className="dialog-actions mt-3 justify-end">
          <Button
            type="button"
            variant="ghost"
            onClick={() => dialog.current?.close()}
          >
            Cancel
          </Button>
          <Button
            type="submit"
            disabled={
              !name.trim() || !prefix || Boolean(problem) || create.isPending
            }
          >
            Create realm
          </Button>
        </div>
      </form>
    </dialog>
  )
}

function ManageRealmsDialog({
  dialog,
}: {
  dialog: RefObject<HTMLDialogElement | null>
}) {
  const { realms } = useCurrentRealm()
  return (
    <dialog
      ref={dialog}
      className="new-step-dialog w-[calc(100%-32px)]"
      aria-labelledby="manage-realms-title"
    >
      <div className="dialog-heading">
        <h2 id="manage-realms-title">Manage realms</h2>
        <form method="dialog">
          <Button type="submit" variant="ghost" size="sm">
            Close
          </Button>
        </form>
      </div>
      <div className="mt-4 grid gap-4">
        {realms.map((realm, index) => (
          <RealmRow
            key={JSON.stringify(realm)}
            realm={realm}
            realms={realms}
            index={index}
          />
        ))}
      </div>
    </dialog>
  )
}

function RealmRow({
  realm,
  realms,
  index,
}: {
  realm: Realm
  realms: Realm[]
  index: number
}) {
  const update = useUpdateRealm(realm.prefix)
  const remove = useDeleteRealm(realm.prefix)
  const [name, setName] = useState(realm.name)
  const [prefix, setPrefix] = useState(realm.prefix)
  const [color, setColor] = useState(realm.color)
  const problem = prefixProblem(prefix, realms, realm.prefix)
  const busy = update.isPending || remove.isPending
  const changed =
    name.trim() !== realm.name ||
    prefix !== realm.prefix ||
    color !== realm.color
  const deleteBlock =
    realm.ticket_count > 0
      ? `${realm.name} still has ${realm.ticket_count} ticket${realm.ticket_count === 1 ? "" : "s"}; move or delete them first.`
      : realms.length === 1
        ? `${realm.name} is the only realm; create another one first.`
        : undefined
  const move = (position: number) => update.mutate({ position })
  return (
    <form
      className="grid gap-2"
      aria-label={`Edit ${realm.name}`}
      onSubmit={(event) => {
        event.preventDefault()
        if (busy || !changed || !name.trim() || !prefix || problem) return
        if (
          prefix !== realm.prefix &&
          !window.confirm(
            `Change ${realm.prefix} to ${prefix}? Every ticket in ${realm.name} gets a new key (${realm.prefix}-12 becomes ${prefix}-12), and old ${realm.prefix}- keys stop working. ${realm.prefix} is retired for good and can never be used again.`
          )
        )
          return
        update.mutate({
          ...(name.trim() !== realm.name && { name: name.trim() }),
          ...(prefix !== realm.prefix && { prefix }),
          ...(color !== realm.color && { color }),
        })
      }}
    >
      <div className="grid grid-cols-[auto_minmax(0,1fr)_7rem_auto_auto] items-center gap-2">
        <RealmMark realm={{ name, color }} />
        <input
          aria-label="Name"
          className="field-control min-w-0"
          value={name}
          required
          disabled={busy}
          onChange={(event) => setName(event.target.value)}
        />
        <input
          aria-label="Key prefix"
          className="field-control min-w-0 font-mono tracking-wider"
          value={prefix}
          required
          disabled={busy}
          aria-invalid={Boolean(problem)}
          onChange={(event) => setPrefix(cleanPrefix(event.target.value))}
        />
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          aria-label={`Move ${realm.name} up`}
          disabled={busy || index === 0}
          onClick={() => move(index - 1)}
        >
          <ArrowUp size={14} />
        </Button>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          aria-label={`Move ${realm.name} down`}
          disabled={busy || index === realms.length - 1}
          onClick={() => move(index + 1)}
        >
          <ArrowDown size={14} />
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Swatches value={color} onChange={setColor} disabled={busy} />
        <span className="ml-auto text-xs text-muted-foreground">
          {realm.ticket_count} tickets
        </span>
        <Button
          type="submit"
          size="sm"
          variant="outline"
          disabled={busy || !changed || Boolean(problem)}
        >
          Save
        </Button>
        {deleteBlock ? (
          <Locked hint={deleteBlock} className="h-6 px-2 text-xs">
            Delete
          </Locked>
        ) : (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => {
              if (
                window.confirm(
                  `Delete the realm ${realm.name}? Its prefix ${realm.prefix} is retired for good.`
                )
              )
                remove.mutate()
            }}
          >
            Delete
          </Button>
        )}
      </div>
      {problem && (
        <p className="field-error" role="alert">
          {problem}
        </p>
      )}
      {(update.error ?? remove.error) && (
        <p className="field-error" role="alert">
          {(update.error ?? remove.error)?.message}
        </p>
      )}
    </form>
  )
}

/**
 * A control that can't be used, with its reason: it stays focusable, and the reason shows on
 * hover and keyboard focus and is read as its description.
 */
export function Locked({
  hint,
  className,
  children,
}: {
  hint: string
  className?: string
  children: ReactNode
}) {
  const id = useId()
  return (
    <span className="locked">
      <button
        type="button"
        aria-disabled="true"
        aria-describedby={id}
        className={["locked-control", className].filter(Boolean).join(" ")}
      >
        {children}
      </button>
      <span role="tooltip" id={id} className="locked-hint">
        {hint}
      </span>
    </span>
  )
}

/**
 * The realm for a new top-level ticket or list, shown so the user sees where it goes: the
 * current realm preselected, or, in All realms, a choice they must make. Reads as the form
 * field `realm`.
 */
export function RealmField({
  className,
  disabled,
}: {
  className?: string
  disabled?: boolean
}) {
  const { realms, realm } = useCurrentRealm()
  return (
    <select
      key={realm?.prefix ?? "all"}
      name="realm"
      aria-label="Realm"
      required
      defaultValue={realm?.prefix ?? ""}
      className={`field-control ${className ?? ""}`}
      disabled={disabled}
    >
      <option value="" disabled>
        Realm…
      </option>
      {realms.map((r) => (
        <option key={r.prefix} value={r.prefix}>
          {r.name} ({r.prefix})
        </option>
      ))}
    </select>
  )
}

export const childRealm =
  "This ticket belongs to its parent's realm. Move the root ticket to move the whole tree."

/**
 * A ticket's realm on its detail page. A top-level ticket can move, taking its whole tree and
 * new keys with it; a child shows its realm locked.
 */
export function RealmProperty({
  ticket,
  onMove,
  busy,
}: {
  ticket: { key: string; name: string; realm: string; parent: unknown }
  onMove: (realm: string) => void
  busy?: boolean
}) {
  const { data: realms = [] } = useRealms()
  const own = realms.find((r) => r.prefix === ticket.realm)
  if (ticket.parent)
    return (
      <Locked hint={childRealm} className="inline-flex items-center gap-2">
        {own && <RealmMark realm={own} small />}
        {own?.name ?? ticket.realm}
        <RealmPrefix prefix={ticket.realm} />
      </Locked>
    )
  return (
    <span className="inline-flex w-full items-center gap-2">
      {own && <RealmMark realm={own} small />}
      <select
        aria-label="Realm"
        className="field-control"
        value={ticket.realm}
        disabled={busy}
        onChange={(event) => {
          const to = realms.find((r) => r.prefix === event.target.value)
          if (
            to &&
            window.confirm(
              `Move ${ticket.key} ${ticket.name} and everything under it to ${to.name}? Each ticket gets a new ${to.prefix}- key, old keys stop working, and a comment on each ticket records its old key.`
            )
          )
            onMove(to.prefix)
        }}
      >
        {realms.map((r) => (
          <option key={r.prefix} value={r.prefix}>
            {r.name} ({r.prefix})
          </option>
        ))}
      </select>
    </span>
  )
}
