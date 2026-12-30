import { useId, type ReactNode } from "react"

export interface FieldControl {
  id: string
  "aria-describedby"?: string
  "aria-invalid"?: true
}

export interface FieldProps {
  id?: string
  label: ReactNode
  hint?: ReactNode
  error?: ReactNode
  className?: string
  children: (control: FieldControl) => ReactNode
}

/** Supports native inputs and shadcn controls that forward id and ARIA props. */
export function Field({ id, label, hint, error, children, className = "" }: FieldProps) {
  const generated = useId()
  const name = id || generated
  const hintId = hint ? name + "-hint" : undefined
  const errorId = error ? name + "-error" : undefined
  return (
    <div className={"kit-field " + className} data-invalid={error ? "" : undefined}>
      <label htmlFor={name}>{label}</label>
      {children({
        id: name,
        "aria-describedby": [hintId, errorId].filter(Boolean).join(" ") || undefined,
        "aria-invalid": error ? true : undefined,
      })}
      {hintId && <div className="kit-field-hint" id={hintId}>{hint}</div>}
      {errorId && <div className="kit-field-error" role="alert" id={errorId}>{error}</div>}
    </div>
  )
}
