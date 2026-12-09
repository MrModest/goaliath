import * as React from "react"
import { Combobox as ComboboxPrimitive } from "@base-ui/react/combobox"
import { cn } from "cn"
import { CheckIcon, ChevronDownIcon } from "lucide-react"
import { PortalContainer } from "./popover"

const Combobox = ComboboxPrimitive.Root
const ComboboxValue = ComboboxPrimitive.Value
const ComboboxCollection = ComboboxPrimitive.Collection
// Inline multi-select parts: chips and the input live in the field, not in the popup.
const ComboboxInputGroup = ComboboxPrimitive.InputGroup
const ComboboxChips = ComboboxPrimitive.Chips
const ComboboxChip = ComboboxPrimitive.Chip
const ComboboxChipRemove = ComboboxPrimitive.ChipRemove
const ComboboxClear = ComboboxPrimitive.Clear
const ComboboxInput = ComboboxPrimitive.Input

/** A select-like button that opens the popup; the search input lives inside the popup. */
function ComboboxTrigger({
  className,
  children,
  size = "default",
  ...props
}: ComboboxPrimitive.Trigger.Props & { size?: "sm" | "default" }) {
  return (
    <ComboboxPrimitive.Trigger
      data-slot="combobox-trigger"
      data-size={size}
      className={cn("ui-control", className)}
      {...props}
    >
      {children}
      <ChevronDownIcon
        aria-hidden="true"
        className="ui-chevron pointer-events-none size-3.5"
      />
    </ComboboxPrimitive.Trigger>
  )
}

function ComboboxContent({
  className,
  children,
  side = "bottom",
  sideOffset = 4,
  align = "start",
  ...props
}: ComboboxPrimitive.Popup.Props &
  Pick<ComboboxPrimitive.Positioner.Props, "side" | "align" | "sideOffset">) {
  const container = React.useContext(PortalContainer)
  return (
    <ComboboxPrimitive.Portal container={container}>
      <ComboboxPrimitive.Positioner
        side={side}
        sideOffset={sideOffset}
        align={align}
        positionMethod={container ? "fixed" : undefined}
        className="isolate z-50"
      >
        <ComboboxPrimitive.Popup
          data-slot="combobox-content"
          className={cn(
            "ui-menu flex max-w-(--available-width) flex-col overflow-hidden p-0",
            className
          )}
          {...props}
        >
          {children}
        </ComboboxPrimitive.Popup>
      </ComboboxPrimitive.Positioner>
    </ComboboxPrimitive.Portal>
  )
}

function ComboboxSearch({
  className,
  ...props
}: ComboboxPrimitive.Input.Props) {
  return (
    <div className="border-b border-border p-2">
      <ComboboxPrimitive.Input
        data-slot="combobox-search"
        className={cn("ui-search", className)}
        {...props}
      />
    </div>
  )
}

function ComboboxList({ className, ...props }: ComboboxPrimitive.List.Props) {
  return (
    <ComboboxPrimitive.List
      data-slot="combobox-list"
      className={cn(
        "max-h-[min(18rem,calc(var(--available-height)-3.5rem))] overflow-y-auto overscroll-contain py-1 empty:p-0",
        className
      )}
      {...props}
    />
  )
}

function ComboboxItem({
  className,
  children,
  indicator = "check",
  ...props
}: ComboboxPrimitive.Item.Props & { indicator?: "check" | "checkbox" }) {
  return (
    <ComboboxPrimitive.Item
      data-slot="combobox-item"
      data-variant={indicator}
      className={cn("ui-menu-item", className)}
      {...props}
    >
      {indicator === "checkbox" && (
        <span className="ui-checkbox" aria-hidden="true">
          <CheckIcon className="size-3" strokeWidth={3} />
        </span>
      )}
      {children}
      {indicator === "check" && (
        <ComboboxPrimitive.ItemIndicator className="ui-check">
          <CheckIcon className="size-3.5" />
        </ComboboxPrimitive.ItemIndicator>
      )}
    </ComboboxPrimitive.Item>
  )
}

function ComboboxGroup({ className, ...props }: ComboboxPrimitive.Group.Props) {
  return (
    <ComboboxPrimitive.Group
      data-slot="combobox-group"
      className={className}
      {...props}
    />
  )
}

function ComboboxLabel({
  className,
  ...props
}: ComboboxPrimitive.GroupLabel.Props) {
  return (
    <ComboboxPrimitive.GroupLabel
      data-slot="combobox-label"
      className={cn("ui-menu-label", className)}
      {...props}
    />
  )
}

function ComboboxEmpty({ className, ...props }: ComboboxPrimitive.Empty.Props) {
  return (
    <ComboboxPrimitive.Empty
      data-slot="combobox-empty"
      className={cn("ui-menu-empty empty:hidden", className)}
      {...props}
    />
  )
}

function ComboboxStatus({
  className,
  ...props
}: ComboboxPrimitive.Status.Props) {
  return (
    <ComboboxPrimitive.Status
      data-slot="combobox-status"
      className={cn("ui-menu-empty empty:hidden", className)}
      {...props}
    />
  )
}

export {
  Combobox,
  ComboboxChip,
  ComboboxChipRemove,
  ComboboxChips,
  ComboboxClear,
  ComboboxCollection,
  ComboboxInput,
  ComboboxInputGroup,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxSearch,
  ComboboxStatus,
  ComboboxTrigger,
  ComboboxValue,
}
