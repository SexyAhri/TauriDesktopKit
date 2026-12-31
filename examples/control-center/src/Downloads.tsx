import { feedback as localize, useMessages } from "./language"
import { useCallback, useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { ArrowLeft, BookOpen, Download, FileText, HardDrive, RefreshCw, Save } from "lucide-react"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import { Button, ConfirmDialog, Field, Progress } from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"
import "./downloads.css"

type Entry = {
  repo: string
  state: "running" | "ready" | "cancelled" | "failed" | "interrupted"
  received: number
  total: number | null
  cached: boolean
  error: string | null
  updatedAt: number
}

type Status = { entries: Entry[]; used: number; capacity: number }
type Clear = "clear_download_cache" | "remove_downloads"
type Reader = { repo: string; body: string }
type Props = { active: boolean; installing: boolean }

function bytes(value: number) {
  if (value < 1024) return value + " B"
  if (value < 1024 * 1024) return (value / 1024).toFixed(1) + " KiB"
  return Number((value / (1024 * 1024)).toFixed(2)) + " MiB"
}

function Transfer({ entry }: { entry: Entry }) {
  const { t, locale, date } = useMessages()
  if (entry.state === "running") {
    const percentage = entry.total && entry.total > 0
      ? Math.min(100, Math.floor(entry.received / entry.total * 100)) : null
    return (
      <>
        <div className="download-detail">
          {t("已接收")} {bytes(entry.received)}
          {percentage !== null && entry.total !== null && " / " + bytes(entry.total) + " · " + percentage + "%"}
        </div>
        {percentage !== null && <Progress aria-label={entry.repo + t(" 下载进度")} value={percentage} />}
      </>
    )
  }
  const timestamp = new Date(entry.updatedAt)
  const labels = {
    ready: entry.cached ? t("已缓存 · ") + bytes(entry.received) : t("无缓存"),
    failed: localize(t, entry.error) || t("下载失败"),
    interrupted: t("下载中断"),
    cancelled: t("已取消"),
  }
  return (
    <div className="download-detail" role="status">
      <span className={entry.state === "failed" ? "download-error" : undefined}>{labels[entry.state]}</span>
      {entry.updatedAt > 0 && Number.isFinite(timestamp.getTime()) &&
        <time title={timestamp.toLocaleString(locale)}>{date(timestamp, { month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" })}</time>}
    </div>
  )
}

function useDownloads(active: boolean) {
  const [status, setStatus] = useState<Status>()
  const [readError, setReadError] = useState("")
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const request = useRef(0)
  const running = status?.entries.some(entry => entry.state === "running")

  const refresh = useCallback(async () => {
    const current = ++request.current
    try {
      const data = await invoke<Status>("downloads_status")
      if (current !== request.current) return
      setStatus(data)
      setReadError("")
    } catch (reason) {
      if (current === request.current) setReadError(describe(reason))
    }
  }, [])

  useEffect(() => {
    if (!active) return
    void refresh()
    return () => { request.current++ }
  }, [active, refresh])

  useEffect(() => {
    if (!active || busy || !running || readError) return
    const timer = window.setTimeout(refresh, 300)
    return () => clearTimeout(timer)
  }, [active, busy, running, readError, refresh, status])

  async function run(action: () => Promise<void>) {
    if (busy) return
    request.current++
    setBusy(true)
    setError("")
    try {
      await action()
    } catch (reason) {
      setError(describe(reason))
    } finally {
      await refresh()
      setBusy(false)
    }
  }
  return { status, busy, running, readError, refresh, run, error, setError }
}

export function Downloads({ active, installing }: Props) {
  const { t } = useMessages()
  const [input, setInput] = useState("")
  const [invalid, setInvalid] = useState("")
  const [confirm, setConfirm] = useState<Clear>()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [reader, setReader] = useState<Reader>()
  const [saved, setSaved] = useState(false)
  const { status, busy, running, readError, refresh, run, error, setError } = useDownloads(active)
  const field = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const opener = useRef<HTMLButtonElement>(null)
  const locked = busy || confirmOpen || !!readError || !status || installing
  const entries = status?.entries ?? []

  useEffect(() => {
    if (!active || installing || readError) setConfirmOpen(false)
  }, [active, installing, readError])

  function start(repo: string, fromInput = false) {
    if (!repo || locked || running) return
    setInvalid("")
    void run(async () => {
      try {
        await invoke("start_download", { repo })
      } catch (reason) {
        if (!fromInput || (reason as { code?: string })?.code !== "download.repo") throw reason
        setInvalid(describe(reason))
        return
      }
      if (fromInput) setInput("")
      list.current?.scrollTo({ top: 0 })
    })
  }

  useEffect(() => {
    if (invalid && !locked && active) field.current?.focus()
  }, [invalid, locked, active])

  function back() {
    if (busy) return
    setReader(undefined)
    setError("")
    requestAnimationFrame(() => opener.current?.focus())
  }

  return (
    <section className="downloads" inert={installing} aria-label={t("README 下载")}
      onKeyDown={event => {
        if (event.key !== "Escape") return
        if (reader) back()
        else if (!busy) setConfirmOpen(false)
      }}>
      <div className="download-workspace" hidden={!!reader}>
        <form className="download-bar" onSubmit={event => { event.preventDefault(); start(input.trim(), true) }}>
          <Field id="download-repo" className="download-input" label="GitHub" error={localize(t, invalid)}>
            {props => <input {...props} ref={field} type="text" autoComplete="off" spellCheck={false}
              placeholder={t("所有者/仓库名")} aria-label={t("GitHub 公开仓库，所有者/仓库名")}
              value={input} disabled={locked}
              onChange={event => { setInput(event.target.value); setInvalid(""); setError("") }} />}
          </Field>
          <Button id="download-start" type="submit" size="sm" disabled={locked || running || !input.trim()}
            title={t("下载公开仓库默认分支的 README.md，最多 1 MiB")}>
            <Download />{t("下载 README")}
          </Button>
        </form>
        {readError ? (
          <div className="download-message problem">
            <span role="alert">{localize(t, readError)}</span>
            <Button size="sm" variant="outline" disabled={busy} onClick={refresh}>{t("重新读取")}</Button>
          </div>
        ) : error && <div role="alert" className="download-message download-error">{localize(t, error)}</div>}
        <ul className="download-list" aria-label={t("下载记录")} ref={list}>
          {entries.map(entry => {
            const current = entry.state === "running"
            const again = entry.state === "ready"
            return (
              <li key={entry.repo} data-repo={entry.repo} data-state={entry.state}>
                <FileText aria-hidden />
                <div className="download-item">
                  <div className="download-name" title={entry.repo}>{entry.repo}</div>
                  <Transfer entry={entry} />
                </div>
                {current ? (
                  <Button id="download-cancel" size="sm" variant="outline" disabled={locked}
                    onClick={() => run(() => invoke("cancel_download"))}>{t("取消")}</Button>
                ) : (
                  <>
                    {entry.cached && (
                      <Button size="sm" data-action="read" variant="ghost" disabled={locked}
                        onClick={event => {
                          opener.current = event.currentTarget
                          void run(async () => {
                            const body = await invoke<string>("read_download", { repo: entry.repo })
                            setSaved(false)
                            setReader({ repo: entry.repo, body })
                          })
                        }}>
                        <BookOpen />{again ? t("查看") : t("查看上次")}
                      </Button>
                    )}
                    <Button data-action="retry" size={entry.cached ? "icon-sm" : "sm"} variant="ghost"
                      aria-label={(again ? t("重新下载 ") : t("重试 ")) + entry.repo}
                      title={again ? t("重新下载") : t("重试")} disabled={locked || running}
                      onClick={() => start(entry.repo)}>
                      <RefreshCw />{!entry.cached && (again ? t("重新下载") : t("重试"))}
                    </Button>
                  </>
                )}
              </li>
            )
          })}
          {!entries.length && !readError && (
            <li className="download-empty">
              {!status ? <span role="status">{t("正在读取…")}</span> : (
                <>
                  <BookOpen aria-hidden />
                  <span>{t("填入一个公开仓库")}</span>
                  <div>
                    {["tauri-apps/tauri", "rust-lang/rust"].map(repo => (
                      <Button key={repo} size="sm" variant="link" disabled={locked}
                        onClick={() => { setInput(repo); setInvalid(""); setError(""); field.current?.focus() }}>{repo}</Button>
                    ))}
                  </div>
                </>
              )}
            </li>
          )}
        </ul>
        <ActionBar leading={status && (
            <span className="download-usage" title={t("缓存占用，7 天未查看的正文自动过期")}>
              <HardDrive aria-hidden /><span className="sr-only">{t("缓存占用")}</span>{bytes(status.used)} / {bytes(status.capacity)}
            </span>
          )}>
            <Button id="download-cache-clear" size="sm" variant="ghost"
              disabled={busy || !!readError || installing || running || !entries.some(item => item.cached)}
              onClick={() => { setConfirm("clear_download_cache"); setConfirmOpen(true) }}>{t("清理缓存")}</Button>
            <Button id="download-history-clear" size="sm" variant="ghost" disabled={busy || !!readError || installing || running || !entries.length}
              onClick={() => { setConfirm("remove_downloads"); setConfirmOpen(true) }}>{t("移除记录")}</Button>
        </ActionBar>
        {confirm && <ConfirmDialog open={confirmOpen} destructive busy={busy}
          title={t(confirm === "clear_download_cache" ? "清理缓存并保留记录？" : "移除全部记录及缓存？")}
          description={t(confirm === "clear_download_cache"
            ? "下次阅读时需要重新下载。已另存的文件不受影响。"
            : "本机下载记录和缓存的正文将永久移除。已另存的文件不受影响。")}
          cancelLabel={t("取消")} confirmLabel={t(confirm === "clear_download_cache" ? "清理" : "移除")}
          onCancel={() => setConfirmOpen(false)} onConfirm={async () => {
            await run(() => invoke(confirm))
            setConfirmOpen(false)
          }} />}
      </div>
      {reader && (
        <>
          <div className="download-bar">
            <Button id="download-back" size="sm" variant="ghost" disabled={busy} onClick={back}>
              <ArrowLeft />{t("返回")}
            </Button>
            <div className="download-name" title={reader.repo}>{reader.repo}</div>
          </div>
          <pre id="download-body" aria-label={t("README.md 正文")} tabIndex={0} autoFocus>{reader.body}</pre>
          <ActionBar leading={<span className="download-file">README.md</span>}
            error={!!error} status={localize(t, error) || (saved ? t("已保存") : "")}>
            <Button id="download-save" size="sm" disabled={busy} onClick={() => run(async () => {
              setSaved(false)
              setSaved(await invoke<boolean>("save_download", { repo: reader.repo }))
            })}><Save />{t("另存为")}</Button>
          </ActionBar>
        </>
      )}
    </section>
  )
}
