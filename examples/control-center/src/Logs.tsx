import { feedback as localize, useMessages } from "./language"
import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { MessageScroller } from "@shadcn/react/message-scroller"
import { invoke } from "@tauri-apps/api/core"
import { ArrowUpToLine, ExternalLink, RefreshCw, TriangleAlert } from "lucide-react"

import {
  Button,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"

const filters = { all: "全部级别", info: "信息", warn: "警告", error: "错误" }
type Filter = keyof typeof filters

interface Entry {
  timestampMs: number
  level: Exclude<Filter, "all">
  message: string
  code: string
}

interface RecentEvents {
  entries: Entry[]
  writeFailed: boolean
}

const levelColor = { info: "text-primary", warn: "text-[var(--warn)]", error: "text-destructive" }
const dateOptions: Intl.DateTimeFormatOptions = {
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hourCycle: "h23",
}

function LogEntry({ entry, id }: { entry: Entry; id: string }) {
  const { t, locale, date: formatDate } = useMessages()
  const date = new Date(entry.timestampMs)
  const knownTime = !Number.isNaN(date.valueOf())
  return (
    <MessageScroller.Item
      messageId={id}
      role="listitem"
      data-level={entry.level}
      className="grid grid-cols-[106px_auto_minmax(0,1fr)] items-baseline gap-x-3 gap-y-1 border-b py-[calc(var(--gap)*0.8)] max-[560px]:grid-cols-[auto_1fr]"
    >
      <time
        className="text-xs whitespace-nowrap text-muted-foreground tabular-nums"
        dateTime={knownTime ? date.toISOString() : undefined}
        title={knownTime ? date.toLocaleString(locale) : undefined}
      >
        {knownTime ? formatDate(date, dateOptions) : t("时间未知")}
      </time>
      <strong className={`text-xs font-semibold ${levelColor[entry.level]}`}>
        {t(filters[entry.level])}
      </strong>
      <span className="wrap-anywhere max-[560px]:col-span-full">{t(entry.message)}</span>
      <code className="col-start-3 text-[11px] wrap-anywhere text-muted-foreground max-[560px]:col-span-full">
        {entry.code}
      </code>
    </MessageScroller.Item>
  )
}

export function Logs({ canOpenWindow = false }: { canOpenWindow?: boolean }) {
  const { t } = useMessages()
  const [filter, setFilter] = useState<Filter>("all")
  const [result, setResult] = useState<RecentEvents | { error: string } | null>(null)
  const [opening, setOpening] = useState(false)
  const [openError, setOpenError] = useState("")
  const viewport = useRef<HTMLDivElement>(null)
  const pending = result === null
  const data = result && "entries" in result ? result : null
  const error = result && "error" in result ? result.error : null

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
      (response) => { if (active) setResult(response) },
      (cause: unknown) => { if (active) setResult({ error: describe(cause) }) },
    )
    return () => { active = false }
  }, [pending])

  useLayoutEffect(() => {
    viewport.current?.scrollTo({ top: 0 })
  }, [filter, data])

  // recent_events 已按写入顺序从新到旧返回，同一毫秒内也可能有多条记录。
  const entries = data?.entries ?? []
  const visible = entries.filter((entry) => filter === "all" || entry.level === filter)
  const refreshLabel = t(error ? "重试" : "刷新")
  const count = t(entries.length === 100
    ? filter === "all" ? "最近 {count} 条" : "最近 100 条中 {count} 条"
    : "{count} 条", { count: visible.length })

  return (
    <MessageScroller.Provider defaultScrollPosition="start">
      <MessageScroller.Root id="logs" className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="log-toolbar flex flex-wrap items-center gap-2 border-b px-(--side) py-3">
          <Select
            value={filter}
            onValueChange={(value: string) => setFilter(value as Filter)}
            disabled={!data}
          >
            <SelectTrigger id="log-filter" aria-label={t("筛选记录级别")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {Object.entries(filters).map(([level, label]) => (
                <SelectItem key={level} value={level}>{t(label)}</SelectItem>
              ))}
            </SelectContent>
          </Select>
          <span id="log-total" role="status" className="min-w-0 flex-1 text-xs text-muted-foreground tabular-nums">
            {pending ? t("正在读取…") : data ? count : ""}
          </span>
          <MessageScroller.Button
            direction="start"
            behavior="auto"
            render={<Button variant="ghost" size="sm" />}
            aria-label={t("回到最新记录")}
            title={t("回到最新记录")}
            className="data-[active=false]:hidden"
          >
            <ArrowUpToLine aria-hidden />
            <span className="latest-label">{t("回到最新")}</span>
          </MessageScroller.Button>
          {canOpenWindow && (
            <Button
              id="open-log-window" type="button" variant="ghost" size="sm"
              aria-label={t("在独立窗口打开运行记录")} title={t("在独立窗口打开运行记录")}
              aria-busy={opening} disabled={opening} onClick={openWindow}
            >
              <ExternalLink aria-hidden />
              <span>{t("独立窗口")}</span>
            </Button>
          )}
          <Button id="refresh" type="button" variant="ghost" size="sm" disabled={pending}
            aria-label={refreshLabel} title={refreshLabel} onClick={() => setResult(null)}>
            <RefreshCw aria-hidden className={pending ? "motion-safe:animate-spin" : undefined} />
            <span>{refreshLabel}</span>
          </Button>
        </div>
        {openError && (
          <div id="open-log-error" role="alert" className="px-(--side) pt-3 text-xs text-destructive wrap-anywhere">
            {localize(t, openError)}
          </div>
        )}
        <div id="log-warning" role="status" hidden={!data?.writeFailed} className="px-(--side) pt-3 text-xs text-[var(--warn)]">
          <TriangleAlert aria-hidden className="mr-1 inline size-3.5" />
          {t("最近一次记录未能写入，请检查磁盘空间和日志目录的写入权限。")}
        </div>
        <MessageScroller.Viewport
          id="events"
          ref={viewport}
          aria-label={t("最近的运行记录")}
          preserveScrollOnPrepend={false}
          hidden={!visible.length}
          className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-(--side) select-text focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
        >
          <MessageScroller.Content role="list" className="mx-auto max-w-3xl">
            {visible.map((entry, index) => {
              const id = `${entry.timestampMs}-${index}`
              return <LogEntry key={id} id={id} entry={entry} />
            })}
          </MessageScroller.Content>
        </MessageScroller.Viewport>
        <div
          id="log-empty"
          role="status"
          hidden={pending || visible.length > 0}
          className={`overflow-auto px-(--side) py-8 text-center wrap-anywhere select-text ${error ? "text-destructive" : "text-muted-foreground"}`}
        >
          {localize(t, error) || (filter === "all" ? t("暂无运行记录") : t("暂无{level}记录", { level: t(filters[filter]) }))}
        </div>
      </MessageScroller.Root>
    </MessageScroller.Provider>
  )
}
