import { useState, type KeyboardEvent, type ReactNode } from "react"
import { ArrowDown, ArrowUp, ArrowUpDown } from "lucide-react"

export type Sort = { column: string; direction: "ascending" | "descending" }
export interface Column<T> {
  id: string
  label: string
  render: (item: T) => ReactNode
  /** Compare in ascending order. A column without a comparator is read only. */
  compare?: (a: T, b: T) => number
  initialDirection?: Sort["direction"]
}
export interface DataTableProps<T> {
  label: string
  columns: readonly Column<T>[]
  rows: readonly T[]
  rowKey: (item: T) => string
  sort?: Sort
  onSort?: (next: Sort) => void
  selected?: string
  onSelect?: (item: T) => void
  className?: string
  empty?: ReactNode
}

/** Native table semantics, stable sorting and one tab stop for selectable rows. */
export function DataTable<T>({ label, columns, rows, rowKey, sort, onSort, selected,
  onSelect, className = "", empty }: DataTableProps<T>) {
  const [focusKey, setFocusKey] = useState<string>()
  const compare = columns.find(column => column.id === sort?.column)?.compare
  const ordered = compare ? [...rows].sort((a, b) => compare(a, b) * (sort?.direction === "descending" ? -1 : 1)) : rows
  const tabKey = ordered.find(item => rowKey(item) === focusKey) ??
    ordered.find(item => rowKey(item) === selected) ?? ordered[0]
  const focusId = tabKey === undefined ? undefined : rowKey(tabKey)

  function handleKey(event: KeyboardEvent<HTMLTableRowElement>, index: number, item: T) {
    if (!onSelect || event.target !== event.currentTarget || event.ctrlKey || event.altKey || event.metaKey) return
    const key = event.key
    if (key === "Enter" || key === " ") {
      event.preventDefault()
      if (!event.repeat) onSelect(item)
      return
    }
    const next = key === "ArrowUp" ? index - 1 : key === "ArrowDown" ? index + 1
      : key === "Home" ? 0 : key === "End" ? ordered.length - 1 : undefined
    if (next === undefined) return
    event.preventDefault()
    const body = event.currentTarget.parentElement as HTMLTableSectionElement
    body.rows[Math.max(0, Math.min(next, ordered.length - 1))]?.focus()
  }

  return (
    <table aria-label={label} className={"kit-table " + className}>
      <thead><tr>{columns.map(column => {
        const active = sort?.column === column.id
        const canSort = !!column.compare && !!onSort
        const Icon = !active ? ArrowUpDown : sort.direction === "ascending" ? ArrowUp : ArrowDown
        return (
          <th key={column.id} scope="col" data-column={column.id}
            aria-sort={active ? sort.direction : undefined}>
            {canSort ? <button type="button" onClick={() => onSort({
              column: column.id,
              direction: active ? sort.direction === "ascending" ? "descending" : "ascending"
                : column.initialDirection ?? "ascending",
            })}>{column.label}<Icon aria-hidden /></button> : column.label}
          </th>
        )
      })}</tr></thead>
      <tbody>
        {!ordered.length && empty && <tr><td colSpan={columns.length}>{empty}</td></tr>}
        {ordered.map((item, index) => {
          const key = rowKey(item)
          return (
            <tr key={key} data-row={key} aria-current={selected === key || undefined}
              tabIndex={onSelect ? focusId === key ? 0 : -1 : undefined}
              onFocus={onSelect ? () => setFocusKey(key) : undefined}
              onKeyDown={event => handleKey(event, index, item)}
              onClick={onSelect ? event => {
                if ((event.target as HTMLElement).closest("a,button,input,select,textarea,[contenteditable]")) return
                event.currentTarget.focus({ preventScroll: true })
                onSelect(item)
              } : undefined}>
              {columns.map(column => <td key={column.id} data-column={column.id}>{column.render(item)}</td>)}
            </tr>
          )
        })}
      </tbody>
    </table>
  )
}
