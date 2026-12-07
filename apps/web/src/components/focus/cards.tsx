import { useState } from "react"
import { Link } from "@tanstack/react-router"
import { Check, X } from "lucide-react"
import { toast } from "sonner"
import {
  Breadcrumb,
  DueChip,
  EnvChip,
  KindIcon,
  PinButton,
  ProgressBar,
  StatusBadge,
  StepCircle,
} from "@/components"
import {
  type FocusView,
  type RoutineSummaryView,
  useClearTick,
  useSetTick,
  useUpdateStep,
} from "@/lib/api"
import { pop, reducedMotion, useListMotion } from "@/lib/motion"
import type {
  DateStr,
  Environment,
  FocusStep,
  TickValue,
  FocusTaskGroup,
  UpdateStep,
} from "@/lib/api-types"

type ErrorHandler = (error: Error) => void

function FocusStepRow({
  step,
  taskId,
  today,
  environments,
  showDone,
  showPinAge,
  onError,
}: {
  step: FocusStep
  taskId: number
  today: DateStr
  environments: Environment[]
  showDone: boolean
  showPinAge?: boolean
  onError: ErrorHandler
}) {
  const status = useUpdateStep(step.id)
  const pin = useUpdateStep(step.id)
  // A step about to leave Focus shows its new state briefly, then collapses out.
  const [preview, setPreview] = useState<UpdateStep>({})
  const shown = { ...step, ...preview }

  async function change(
    mutation: typeof status,
    patch: UpdateStep,
    field: "status" | "pin",
    undo?: { label: string; patch: UpdateStep }
  ) {
    const id = `focus-${field}-${step.id}`
    toast.dismiss(id)
    try {
      if (undo && !reducedMotion()) {
        setPreview(patch)
        await new Promise((resolve) => setTimeout(resolve, 150))
      }
      await mutation.mutateAsync(patch)
      if (undo) {
        toast(undo.label, {
          id,
          action: {
            label: "Undo",
            onClick: async (event) => {
              event.preventDefault()
              try {
                await mutation.mutateAsync(undo.patch)
                toast.dismiss(id)
              } catch (error) {
                toast.error(
                  error instanceof Error
                    ? error.message
                    : "Could not undo step change"
                )
              }
            },
          },
        })
      }
    } catch (error) {
      onError(
        error instanceof Error ? error : new Error("Could not update step")
      )
    } finally {
      setPreview({})
    }
  }

  return (
    <li
      className="focus-row focus-step"
      data-status={shown.status}
      aria-keyshortcuts="P"
    >
      <StepCircle
        status={shown.status}
        onChange={(value) =>
          void change(
            status,
            { status: value },
            "status",
            !showDone && (value === "done" || value === "skip")
              ? { label: "Done", patch: { status: step.status } }
              : undefined
          )
        }
      />
      <Link className="focus-step-text" to="/tasks/$taskId" params={{ taskId: String(taskId) }} hash={`step-${step.id}`}>{step.text}</Link>
      <div className="focus-step-meta">
        {environments.map((environment) => (
          <EnvChip key={environment.id} environment={environment} />
        ))}
        <DueChip due={step.due} today={today} />
        <PinButton
          pinned={shown.pinned}
          pinAgeDays={showPinAge ? (step.pin_age_days ?? 0) : undefined}
          onChange={(value) =>
            void change(
              pin,
              { pinned: value },
              "pin",
              !value && (!step.due || step.due > today)
                ? { label: "Unpinned", patch: { pinned: step.pinned } }
                : undefined
            )
          }
        />
      </div>
    </li>
  )
}

export function FocusTaskCard({
  group,
  environments,
  today,
  showDone,
  showPinAge,
  onError,
}: {
  group: FocusTaskGroup
  environments: Environment[]
  today: DateStr
  showDone: boolean
  showPinAge?: boolean
  onError: ErrorHandler
}) {
  const { task, breadcrumb } = group
  const [list] = useListMotion()
  const steps = group.steps.filter(
    (step) => showDone || step.status === "todo" || step.status === "wip"
  )
  if (!steps.length) return null

  return (
    <article className="focus-card">
      <header className="focus-card-header">
        <div className="focus-card-title">
          <KindIcon kind="task" />
          <h3>
            <Link to="/tasks/$taskId" params={{ taskId: String(task.id) }}>
              {task.name}
            </Link>
          </h3>
          <StatusBadge status={task.status} />
        </div>
        <div className="focus-card-meta">
          <Breadcrumb items={breadcrumb} />
          <ProgressBar progress={task.progress} />
        </div>
      </header>
      <ul ref={list}>
        {steps.map((step) => (
          <FocusStepRow
            key={step.id}
            step={step}
            taskId={task.id}
            today={today}
            environments={environments.filter(({ id }) =>
              step.environment_ids.includes(id)
            )}
            showPinAge={showPinAge}
            showDone={showDone}
            onError={onError}
          />
        ))}
      </ul>
    </article>
  )
}

const tickTimeFormat = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
})

function FocusRoutineRow({
  routine,
  showDone,
  onError,
}: {
  routine: RoutineSummaryView
  showDone: boolean
  onError: ErrorHandler
}) {
  const setTick = useSetTick(routine.id)
  const clearTick = useClearTick(routine.id)
  const { date, ticked_at } = routine.today
  // A routine about to leave Focus shows its new state briefly, then collapses out.
  const [preview, setPreview] = useState<TickValue>()
  const value = preview ?? routine.today.value
  const checked = value === "success"
  const failed = value === "fail"
  const id = `focus-tick-${routine.id}`

  function undo() {
    void clearTick.mutateAsync({ date }).catch(onError)
  }

  async function tick(next: "success" | "fail") {
    toast.dismiss(id)
    try {
      if (!showDone && !reducedMotion()) {
        setPreview(next)
        await new Promise((resolve) => setTimeout(resolve, 150))
      }
      await setTick.mutateAsync({ date, value: next })
      if (!showDone)
        toast(next === "success" ? "Done" : "Failed", {
          id,
          action: {
            label: "Undo",
            onClick: async (event) => {
              event.preventDefault()
              try {
                await clearTick.mutateAsync({ date })
                toast.dismiss(id)
              } catch (error) {
                toast.error(
                  error instanceof Error ? error.message : "Could not undo tick"
                )
              }
            },
          },
        })
    } catch (error) {
      onError(error instanceof Error ? error : new Error("Could not tick"))
    } finally {
      setPreview(undefined)
    }
  }

  return (
    <li className="focus-row focus-routine" data-tick={value}>
      <button
        type="button"
        className="step-circle"
        data-status={checked ? "done" : undefined}
        aria-label={`Mark success for ${routine.name}`}
        aria-pressed={checked}
        onClick={(event) => {
          if (checked && !preview) return undo()
          pop(event.currentTarget)
          void tick("success")
        }}
      >
        {checked && <Check size={13} strokeWidth={3} aria-hidden="true" />}
        {failed && <X size={13} strokeWidth={3} aria-hidden="true" />}
      </button>
      <div className="focus-routine-copy">
        <Link
          className="focus-routine-name"
          to="/routines/$routineId"
          params={{ routineId: String(routine.id) }}
        >
          {routine.name}
        </Link>
        <span className="focus-routine-meta">
          {routine.schedule_text}
          {routine.time ? ` at ${routine.time}` : ""} · {routine.streak} in a
          row
          {checked && ticked_at && (
            <>
              {" "}
              ·{" "}
              <time dateTime={ticked_at}>
                ticked {tickTimeFormat.format(new Date(ticked_at))}
              </time>
            </>
          )}
          {failed && " · fail"}
        </span>
      </div>
      {ticked_at ? (
        <button
          type="button"
          className="focus-routine-action"
          onClick={undo}
          aria-label={`Undo tick for ${routine.name}`}
        >
          undo
        </button>
      ) : (
        <button
          type="button"
          className="focus-routine-action"
          aria-label={`Fail ${routine.name}`}
          onClick={() => void tick("fail")}
        >
          <X size={12} aria-hidden="true" /> fail
        </button>
      )}
    </li>
  )
}

export const routineOpen = (routine: RoutineSummaryView) =>
  routine.today.value !== "success" && routine.today.value !== "fail"

export function FocusRoutineCard({
  group,
  showDone,
  onError,
}: {
  group: FocusView["routines"][number]
  showDone: boolean
  onError: ErrorHandler
}) {
  const { parent } = group
  const [list] = useListMotion()
  const routines = group.routines.filter((r) => showDone || routineOpen(r))
  if (!routines.length) return null
  return (
    <article className="focus-card">
      <header className="focus-card-header">
        <div className="focus-card-title">
          <KindIcon kind={parent.kind} />
          <h3>
            {parent.kind === "goal" ? (
              <Link to="/goals/$goalId" params={{ goalId: String(parent.id) }}>
                {parent.name}
              </Link>
            ) : (
              <Link
                to="/projects/$projectId"
                params={{ projectId: String(parent.id) }}
              >
                {parent.name}
              </Link>
            )}
          </h3>
          <StatusBadge status={parent.status} />
        </div>
        <Breadcrumb items={group.breadcrumb} />
      </header>
      <ul ref={list}>
        {routines.map((routine) => (
          <FocusRoutineRow
            key={routine.id}
            routine={routine}
            showDone={showDone}
            onError={onError}
          />
        ))}
      </ul>
    </article>
  )
}
