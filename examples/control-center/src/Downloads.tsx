import { useCallback, useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { ArrowLeft, BookOpen, Download, FileText, HardDrive, RefreshCw, Save } from "lucide-react"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import { Button, Progress } from "@tauri-desktop-kit/react-ui"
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

const dateFormat = new Intl.DateTimeFormat("zh-CN", {
  month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23",
})

function bytes(value: number) {
  if (value < 1024) return value + " B"
  if (value < 1024 * 1024) return (value / 1024).toFixed(1) + " KiB"
  return Number((value / (1024 * 1024)).toFixed(2)) + " MiB"
}

function Transfer({ entry }: { entry: Entry }) {
  if (entry.state === "running") {
    const percentage = entry.total && entry.total > 0
      ? Math.min(100, Math.floor(entry.received / entry.total * 100)) : null
    return (
      <>
        <div className="download-detail">
          已接收 {bytes(entry.received)}
          {percentage !== null && entry.total !== null && " / " + bytes(entry.total) + " · " + percentage + "%"}
        </div>
        {percentage !== null && <Progress aria-label={entry.repo + " 下载进度"} value={percentage} />}
      </>
    )
  }
  const timestamp = new Date(entry.updatedAt)
  const labels = {
    ready: entry.cached ? "已缓存 · " + bytes(entry.received) : "无缓存",
    failed: entry.error || "下载失败",
    interrupted: "下载中断",
    cancelled: "已取消",
  }
  return (
    <div className="download-detail" role="status">
      <span className={entry.state === "failed" ? "download-error" : undefined}>{labels[entry.state]}</span>
      {entry.updatedAt > 0 && Number.isFinite(timestamp.getTime()) &&
        <time title={timestamp.toLocaleString("zh-CN")}>{dateFormat.format(timestamp)}</time>}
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
  const [input, setInput] = useState("")
  const [confirm, setConfirm] = useState<Clear>()
  const [reader, setReader] = useState<Reader>()
  const [saved, setSaved] = useState(false)
  const { status, busy, running, readError, refresh, run, error, setError } = useDownloads(active)
  const field = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const opener = useRef<HTMLButtonElement>(null)
  const locked = busy || !!confirm || !!readError || !status || installing
  const entries = status?.entries ?? []

  useEffect(() => {
    if (!active || installing || readError) setConfirm(undefined)
  }, [active, installing, readError])

  function start(repo: string, fromInput = false) {
    if (!repo || locked || running) return
    void run(async () => {
      await invoke("start_download", { repo })
      if (fromInput) setInput("")
      list.current?.scrollTo({ top: 0 })
    })
  }

  function back() {
    if (busy) return
    setReader(undefined)
    setError("")
    requestAnimationFrame(() => opener.current?.focus())
  }

  return (
    <section className="downloads" inert={installing} aria-label="README 下载"
      onKeyDown={event => {
        if (event.key !== "Escape") return
        if (reader) back()
        else setConfirm(undefined)
      }}>
      <div className="download-workspace" hidden={!!reader}>
        <form className="download-bar" onSubmit={event => { event.preventDefault(); start(input.trim(), true) }}>
          <label className="download-input">
            GitHub
            <input id="download-repo" ref={field} type="text" autoComplete="off" spellCheck={false}
              placeholder="所有者/仓库名" aria-label="GitHub 公开仓库，所有者/仓库名"
              value={input} disabled={locked}
              onChange={event => { setInput(event.target.value); setError("") }} />
          </label>
          <Button id="download-start" type="submit" size="sm" disabled={locked || running || !input.trim()}
            title="下载公开仓库默认分支的 README.md，最多 1 MiB">
            <Download />下载 README
          </Button>
        </form>
        {readError ? (
          <div className="download-message problem">
            <span role="alert">{readError}</span>
            <Button size="sm" variant="outline" disabled={busy} onClick={refresh}>重新读取</Button>
          </div>
        ) : error && <div role="alert" className="download-message download-error">{error}</div>}
        <ul className="download-list" aria-label="下载记录" ref={list}>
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
                    onClick={() => run(() => invoke("cancel_download"))}>取消</Button>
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
                        <BookOpen />{again ? "查看" : "查看上次"}
                      </Button>
                    )}
                    <Button data-action="retry" size={entry.cached ? "icon-sm" : "sm"} variant="ghost"
                      aria-label={(again ? "重新下载 " : "重试 ") + entry.repo}
                      title={again ? "重新下载" : "重试"} disabled={locked || running}
                      onClick={() => start(entry.repo)}>
                      <RefreshCw />{!entry.cached && (again ? "重新下载" : "重试")}
                    </Button>
                  </>
                )}
              </li>
            )
          })}
          {!entries.length && !readError && (
            <li className="download-empty">
              {!status ? <span role="status">正在读取…</span> : (
                <>
                  <BookOpen aria-hidden />
                  <span>填入一个公开仓库</span>
                  <div>
                    {["tauri-apps/tauri", "rust-lang/rust"].map(repo => (
                      <Button key={repo} size="sm" variant="link" disabled={locked}
                        onClick={() => { setInput(repo); setError(""); field.current?.focus() }}>{repo}</Button>
                    ))}
                  </div>
                </>
              )}
            </li>
          )}
        </ul>
        {confirm ? (
          <ActionBar leading={<span role="alert" id="download-question">{confirm === "clear_download_cache"
            ? "清理缓存并保留记录？" : "移除全部记录及缓存？"}</span>}>
            <Button variant="outline" size="sm" autoFocus onClick={() => setConfirm(undefined)}>取消</Button>
            <Button id="download-confirm" size="sm" variant="outline" aria-describedby="download-question"
              onClick={() => { setConfirm(undefined); void run(() => invoke(confirm)) }}>
              {confirm === "clear_download_cache" ? "清理" : "移除"}
            </Button>
          </ActionBar>
        ) : (
          <ActionBar leading={status && (
            <span className="download-usage" title="缓存占用，7 天未查看的正文自动过期">
              <HardDrive aria-hidden /><span className="sr-only">缓存占用</span>{bytes(status.used)} / {bytes(status.capacity)}
            </span>
          )}>
            <Button id="download-cache-clear" size="sm" variant="ghost"
              disabled={locked || running || !entries.some(item => item.cached)}
              onClick={() => setConfirm("clear_download_cache")}>清理缓存</Button>
            <Button id="download-history-clear" size="sm" variant="ghost" disabled={locked || running || !entries.length}
              onClick={() => setConfirm("remove_downloads")}>移除记录</Button>
          </ActionBar>
        )}
      </div>
      {reader && (
        <>
          <div className="download-bar">
            <Button id="download-back" size="sm" variant="ghost" disabled={busy} onClick={back}>
              <ArrowLeft />返回
            </Button>
            <div className="download-name" title={reader.repo}>{reader.repo}</div>
          </div>
          <pre id="download-body" aria-label="README.md 正文" tabIndex={0} autoFocus>{reader.body}</pre>
          <ActionBar leading={<span className="download-file">README.md</span>}
            error={!!error} status={error || (saved ? "已保存" : "")}>
            <Button id="download-save" size="sm" disabled={busy} onClick={() => run(async () => {
              setSaved(false)
              setSaved(await invoke<boolean>("save_download", { repo: reader.repo }))
            })}><Save />另存为</Button>
          </ActionBar>
        </>
      )}
    </section>
  )
}
