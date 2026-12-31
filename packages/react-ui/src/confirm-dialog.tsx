import { useRef, type ReactNode } from "react"
import { AlertDialog } from "radix-ui"
import { Button } from "./button"

export interface ConfirmDialogProps {
  open: boolean
  title: ReactNode
  description: ReactNode
  cancelLabel: string
  confirmLabel: string
  onCancel: () => void
  onConfirm: () => void
  destructive?: boolean
  busy?: boolean
  error?: string
}

/** A controlled decision, also usable for native requests with no DOM trigger.
 * Keep the component mounted and set open to false to play the exit transition.
 */
export function ConfirmDialog({ open, title, description, cancelLabel, confirmLabel,
  onCancel, onConfirm, destructive, busy, error }: ConfirmDialogProps) {
  const previous = useRef<HTMLElement | null>(null)
  return (
    <AlertDialog.Root open={open} onOpenChange={next => { if (!next && !busy) onCancel() }}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="kit-dialog-shade" />
        <AlertDialog.Content className="kit-dialog" aria-busy={busy}
          onOpenAutoFocus={() => {
            previous.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
          }}
          onCloseAutoFocus={event => {
            event.preventDefault()
            previous.current?.focus({ preventScroll: true })
          }}>
          <AlertDialog.Title>{title}</AlertDialog.Title>
          <AlertDialog.Description>{description}</AlertDialog.Description>
          {error && <div role="alert">{error}</div>}
          <div className="kit-dialog-actions">
            <AlertDialog.Cancel asChild>
              <Button type="button" size="sm" variant="outline" disabled={busy || !open}>{cancelLabel}</Button>
            </AlertDialog.Cancel>
            <Button type="button" size="sm" data-confirm="" disabled={busy || !open}
              variant={destructive ? "destructive" : "default"} onClick={onConfirm}>
              {confirmLabel}
            </Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  )
}
