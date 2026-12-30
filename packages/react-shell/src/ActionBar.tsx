import type { ReactNode } from "react"

export interface ActionBarProps {
  leading?: ReactNode
  status?: ReactNode
  statusId?: string
  error?: boolean
  children: ReactNode
}

export function ActionBar({ leading, status, statusId, error, children }: ActionBarProps) {
  return (
    <footer className="kit-action-bar">
      {leading}
      <output id={statusId} className={error ? "kit-status error" : "kit-status"} aria-live="polite">
        {status}
      </output>
      <div className="kit-actions">{children}</div>
    </footer>
  )
}
