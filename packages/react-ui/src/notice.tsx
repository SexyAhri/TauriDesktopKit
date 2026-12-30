import { useEffect, useRef, useState, type ReactNode } from "react"
import { Check, TriangleAlert, X } from "lucide-react"
import { Button } from "./button"

export interface NoticeProps {
  children: ReactNode
  onDismiss: () => void
  dismissLabel: string
  tone?: "success" | "error" | "info"
  /** Milliseconds. Zero keeps the message visible until it is dismissed. */
  duration?: number
}

/** Inline feedback. Key the notice by operation if two successes share a label. */
export function Notice({ children, onDismiss, dismissLabel, tone = "info",
  duration = tone === "error" ? 0 : 4000 }: NoticeProps) {
  const dismiss = useRef(onDismiss)
  const [hover, setHover] = useState(false)
  const [focus, setFocus] = useState(false)
  useEffect(() => { dismiss.current = onDismiss }, [onDismiss])
  useEffect(() => {
    if (duration <= 0 || !Number.isFinite(duration) || hover || focus) return
    const timer = window.setTimeout(() => dismiss.current(), duration)
    return () => window.clearTimeout(timer)
  }, [duration, hover, focus, tone])

  return (
    <span className="kit-notice" data-tone={tone}
      onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}
      onFocus={() => setFocus(true)} onBlur={() => setFocus(false)}>
      {tone === "success" && <Check aria-hidden />}
      {tone === "error" && <TriangleAlert aria-hidden />}
      <span role={tone === "error" ? "alert" : "status"}>{children}</span>
      <Button type="button" size="icon-xs" variant="ghost" onClick={onDismiss}
        aria-label={dismissLabel} title={dismissLabel}><X aria-hidden /></Button>
    </span>
  )
}
