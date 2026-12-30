import { feedback as localize, useMessages } from "./language"
import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { MessageScroller } from "@shadcn/react/message-scroller"
import { invoke } from "@tauri-apps/api/core"
import { ArrowUpToLine, Copy, ExternalLink, RefreshCw, Search, TriangleAlert, X } from "lucide-react"
import {
  Button, DataTable, Notice, Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
  type Column, type Sort,
} from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"
import "./logs.css"

const filters = { all: "全部级别", info: "信息", warn: "警告", error: "错误" }
type Filter = keyof typeof filters
const priority = { info: 0, warn: 1, error: 2 }
type Entry = { timestampMs: number; level: keyof typeof priority; message: string; code: string }
type Row = { entry: Entry; id: string; time: string; iso?: string; message: string; level: string }
type RecentEvents = { entries: Entry[]; writeFailed: boolean; copySupported: boolean }

function Detail({ row, canCopy, close }: { row: Row; canCopy: boolean; close: () => void }) {
  const { t, date } = useMessages()
  const [copying, setCopying] = useState(false)
  const [feedback, setFeedback] = useState("")
  const [success, setSuccess] = useState(false)
  async function copy() {
    setCopying(true)
    setFeedback("")
    try {
      await invoke("copy_log_entry", { entry: row.entry })
      setSuccess(true)
      setFeedback("已复制")
    } catch (error) {
      setSuccess(false)
      setFeedback(describe(error))
    } finally {
      setCopying(false)
    }
  }
  return (
    <aside id="log-detail" aria-label={t("记录详情")}>
      <div className="log-detail-head">
        <code>{row.entry.code}</code>
        {canCopy && <Button type="button" size="icon-sm" variant="ghost" id="copy-log" disabled={copying}
          aria-label={t("复制原始记录")} title={t("复制原始记录")} onClick={copy}><Copy aria-hidden /></Button>}
        <Button type="button" size="icon-sm" variant="ghost" id="close-detail"
          aria-label={t("关闭详情")} title={t("关闭详情")} onClick={close}><X aria-hidden /></Button>
      </div>
      <time dateTime={row.iso} className="log-time">
        {row.iso ? date(new Date(row.entry.timestampMs), {
          year: "numeric", month: "2-digit", day: "2-digit", hourCycle: "h23",
          hour: "2-digit", minute: "2-digit", second: "2-digit", fractionalSecondDigits: 3,
        }) : t("时间未知")} · {row.level}
      </time>
      <div>{row.message}</div>
      {feedback && <Notice tone={success ? "success" : "error"} dismissLabel={t("关闭提示")}
        onDismiss={() => setFeedback("")}>{localize(t, feedback)}</Notice>}
    </aside>
  )
}

export function Logs({ canOpenWindow = false }: { canOpenWindow?: boolean }) {
  const { t, locale } = useMessages()
  const [filter, setFilter] = useState<Filter>("all")
  const [term, setTerm] = useState("")
  const [sort, setSort] = useState<Sort>({ column: "time", direction: "descending" })
  const [selected, setSelected] = useState<string>()
  const [result, setResult] = useState<RecentEvents | { error: string } | null>(null)
  const [opening, setOpening] = useState(false)
  const [openError, setOpenError] = useState("")
  const viewport = useRef<HTMLDivElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const pending = result === null
  const data = result && "entries" in result ? result : null
  const error = result && "error" in result ? result.error : null

  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      if (event.key.toLowerCase() !== "f" || !(event.ctrlKey || event.metaKey) ||
          !search.current?.getClientRects().length || search.current.disabled) return
      event.preventDefault()
      search.current.focus()
      search.current.select()
    }
    window.addEventListener("keydown", focusSearch)
    return () => window.removeEventListener("keydown", focusSearch)
  }, [])

  async function openWindow() {
    setOpening(true)
    setOpenError("")
    try {
      await invoke("open_log_window")
    } catch (reason) {
      setOpenError(describe(reason))
    } finally {
      setOpening(false)
    }
  }

  useEffect(() => {
    if (!pending) return
    let active = true
    void invoke<RecentEvents>("recent_events").then(
      response => { if (active) setResult(response) },
      (cause: unknown) => { if (active) setResult({ error: describe(cause) }) },
    )
    return () => { active = false }
  }, [pending])

  useLayoutEffect(() => {
    viewport.current?.scrollTo({ top: 0 })
  }, [filter, term, sort, data])

  useLayoutEffect(() => {
    if (selected) viewport.current?.querySelector("tr[aria-current]")?.scrollIntoView({ block: "nearest" })
  }, [selected, sort])

  const entries = data?.entries ?? []
  const query = term.trim().toLocaleLowerCase(locale)
  const date = new Intl.DateTimeFormat(locale, {
    month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23",
  })
  const rows: Row[] = []
  entries.forEach((entry, i) => {
    if (filter !== "all" && filter !== entry.level) return
    const when = new Date(entry.timestampMs)
    const iso = Number.isNaN(when.valueOf()) ? undefined : when.toISOString()
    const time = iso ? date.format(when) : t("时间未知")
    const message = t(entry.message)
    const level = t(filters[entry.level])
    if (query && ![time, message, entry.message, entry.code, level, entry.level]
      .some(value => value.toLocaleLowerCase(locale).includes(query))) return
    rows.push({ id: String(i), entry, time, iso, message, level })
  })
  const current = rows.find(row => row.id === selected)
  const columns: Column<Row>[] = [
    { id: "time", label: t("时间"), initialDirection: "descending",
      compare: (a, b) => a.entry.timestampMs - b.entry.timestampMs,
      render: row => <time dateTime={row.iso}>{row.time}</time> },
    { id: "level", label: t("级别"), initialDirection: "descending",
      compare: (a, b) => priority[a.entry.level] - priority[b.entry.level],
      render: row => <span data-level={row.entry.level}>{row.level}</span> },
    { id: "message", label: t("摘要"), render: row => <span className="log-summary">{row.message}</span> },
  ]
  const filtered = !!query || filter !== "all"
  const count = t(entries.length === 100
    ? !filtered ? "最近 {count} 条" : "最近 100 条中 {count} 条"
    : "{count} 条", { count: rows.length })
  const refreshLabel = t(error ? "重试" : "刷新")
  function closeDetail() {
    viewport.current?.querySelector<HTMLElement>("tr[aria-current]")?.focus({ preventScroll: true })
    setSelected(undefined)
  }

  return (
    <MessageScroller.Provider defaultScrollPosition="start">
      <MessageScroller.Root id="logs" onKeyDown={e => {
        if (e.key === "Escape" && current && e.target !== search.current) closeDetail()
      }}>
        <div className="log-toolbar">
          <label className="log-search">
            <Search aria-hidden />
            <input type="search" id="log-search" ref={search} value={term} disabled={!data}
              aria-label={t("搜索运行记录")} placeholder={t("搜索内容或代码")}
              onChange={event => { setTerm(event.target.value); setSelected(undefined) }} />
          </label>
          <Select value={filter} disabled={!data}
            onValueChange={value => { setFilter(value as Filter); setSelected(undefined) }}>
            <SelectTrigger id="log-filter" size="sm" aria-label={t("筛选记录级别")}><SelectValue /></SelectTrigger>
            <SelectContent position="popper">
              {Object.entries(filters).map(([level, label]) =>
                <SelectItem key={level} value={level}>{t(label)}</SelectItem>)}
            </SelectContent>
          </Select>
          {canOpenWindow && <Button id="open-log-window" type="button" variant="ghost" size="icon-sm"
            aria-label={t("在独立窗口打开运行记录")} title={t("在独立窗口打开运行记录")}
            aria-busy={opening} disabled={opening} onClick={openWindow}><ExternalLink aria-hidden /></Button>}
          <Button id="refresh" type="button" variant="ghost" size="icon-sm" disabled={pending}
            aria-label={refreshLabel} title={refreshLabel} onClick={() => { setSelected(undefined); setResult(null) }}>
            <RefreshCw aria-hidden className={pending ? "motion-safe:animate-spin" : undefined} />
          </Button>
        </div>
        {openError && <div role="alert" className="px-(--side) text-xs text-destructive">{localize(t, openError)}</div>}
        {data?.writeFailed && <div role="status" className="px-(--side) text-xs text-[var(--warn)]">
          <TriangleAlert aria-hidden className="mr-1 inline size-3.5" />
          {t("最近一次记录未能写入，请检查磁盘空间和日志目录的写入权限。")}
        </div>}
        <MessageScroller.Viewport id="events" ref={viewport} preserveScrollOnPrepend={false}
          aria-label={t("最近的运行记录")} hidden={!rows.length}>
          <MessageScroller.Content role="presentation">
            <DataTable label={t("最近的运行记录")} columns={columns} rows={rows} rowKey={row => row.id}
              sort={sort} onSort={setSort} selected={selected}
              onSelect={row => setSelected(row.id === selected ? undefined : row.id)} />
          </MessageScroller.Content>
        </MessageScroller.Viewport>
        {!pending && !rows.length && <div id="log-empty" role="status">
          <span className={error ? "text-destructive" : undefined}>
            {localize(t, error) || t(filtered ? "没有匹配的记录" : "暂无运行记录")}
          </span>
          {!error && filtered && <Button id="log-reset" size="sm" variant="link" onClick={() => {
            setFilter("all")
            setTerm("")
            search.current?.focus()
          }}>{t("清除筛选")}</Button>}
        </div>}
        {current && <Detail key={current.id} row={current} canCopy={!!data?.copySupported} close={closeDetail} />}
        <footer className="log-foot">
          <span id="log-total" role="status">{pending ? t("正在读取…") : data ? count : ""}</span>
          <MessageScroller.Button direction="start" behavior="auto" render={<Button variant="ghost" size="xs" />}
            className="data-[active=false]:hidden">
            <ArrowUpToLine aria-hidden />{t("回到顶部")}
          </MessageScroller.Button>
        </footer>
      </MessageScroller.Root>
    </MessageScroller.Provider>
  )
}
