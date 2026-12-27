import { useForm } from "@tanstack/react-form"
import { Button } from "@workspace/ui/components/button"
import type { Comment, ItemKey } from "@/lib/api-types"
import {
  useComments,
  useCreateComment,
  useDeleteComment,
  useUpdateComment,
} from "@/lib/api"
import { MarkdownEditor } from "./markdown"
import { useMarkdownShortcuts } from "./markdown-shortcuts"

function CommentRow({ comment }: { comment: Comment }) {
  const update = useUpdateComment(comment.id)
  const remove = useDeleteComment(comment.id)
  return (
    <article className="comment-row">
      <div className="comment-meta">
        <time dateTime={comment.created_at}>
          {new Date(comment.created_at).toLocaleString(undefined, {
            dateStyle: "medium",
            timeStyle: "short",
          })}
        </time>
        <button
          className="text-action"
          type="button"
          disabled={remove.isPending || update.isPending}
          onClick={() => {
            if (window.confirm("Delete this comment?")) remove.mutate()
          }}
        >
          Delete
        </button>
      </div>
      <MarkdownEditor
        value={comment.body}
        editLabel="Edit comment"
        onSave={(body) => {
          if (!body.trim()) throw new Error("Write a comment before saving.")
          return update.mutateAsync({ body })
        }}
      />
      {remove.error && (
        <p className="field-error" role="alert">
          {remove.error.message}
        </p>
      )}
    </article>
  )
}

/** The comments on the ticket with key `ticket`. */
export function Comments({ ticket }: { ticket: ItemKey }) {
  const comments = useComments(ticket)
  const create = useCreateComment(ticket)
  const shortcuts = useMarkdownShortcuts()
  const form = useForm({
    defaultValues: { body: "" },
    onSubmit: async ({ value, formApi }) => {
      const body = value.body.trim()
      if (!body) return
      try {
        await create.mutateAsync({ body })
        formApi.reset()
      } catch {
        // Keep the draft and show the mutation error.
      }
    },
  })

  return (
    <section className="comments" aria-label="Comments">
      <form
        onSubmit={(event) => {
          event.preventDefault()
          if (!create.isPending) void form.handleSubmit()
        }}
      >
        <form.Field name="body">
          {(field) => (
            <>
              <textarea
                className="field-control"
                aria-label="New comment"
                title={shortcuts.title}
                placeholder="Write a comment…"
                rows={3}
                value={field.state.value}
                readOnly={create.isPending}
                onChange={(event) => field.handleChange(event.target.value)}
                onBlur={field.handleBlur}
                onPaste={shortcuts.onPaste}
                onKeyDown={(event) => {
                  shortcuts.onKeyDown(event)
                  if (
                    event.key === "Enter" &&
                    (event.metaKey || event.ctrlKey) &&
                    !event.nativeEvent.isComposing
                  ) {
                    event.preventDefault()
                    event.currentTarget.form?.requestSubmit()
                  }
                }}
              />
              {shortcuts.popover}
              <Button
                type="submit"
                size="sm"
                disabled={create.isPending || !field.state.value.trim()}
              >
                Add comment
              </Button>
            </>
          )}
        </form.Field>
        {create.error && (
          <p className="field-error" role="alert">
            {create.error.message}
          </p>
        )}
      </form>
      {comments.isPending && (
        <p className="muted" role="status">
          Loading comments…
        </p>
      )}
      {comments.error && (
        <p className="field-error" role="alert">
          {comments.error.message}
        </p>
      )}
      {comments.data?.map((comment) => (
        <CommentRow key={comment.id} comment={comment} />
      ))}
    </section>
  )
}
