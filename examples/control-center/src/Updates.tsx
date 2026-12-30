import { feedback as localize, useMessages } from "./language"
import { useCallback, useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Download, RefreshCw } from "lucide-react"
import { Button, Progress } from "@tauri-desktop-kit/react-ui"
import type { PreferenceModel } from "./Preferences"
import { describe } from "./errors"

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "ready"
  | "installing" | "cancelled" | "failed"

type Status = {
  phase: Phase
  version?: string
  notes?: string
  downloaded?: number
  total?: number | null
  error?: { code: string; message: string }
}

const actions = {
  check_update: "checking",
  download_update: "downloading",
  discard_update: "discarding",
  install_update: "installing",
} as const

export type UpdateProps = {
  prefs: PreferenceModel
  active: boolean
  onInstalling: (installing: boolean) => void
  openPreferences: () => void
  unsavedText: boolean
  openText: () => void
}

function formatBytes(bytes: number) {
  if (bytes < 1024) return bytes + " B"
  if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KiB"
  return (bytes / (1024 * 1024)).toFixed(1) + " MiB"
}

export function Updates({ prefs, active, onInstalling, openPreferences, unsavedText, openText }: UpdateProps) {
  const { t } = useMessages()
  const [state, setState] = useState<Status | null>(null)
  const [pending, setPending] = useState<keyof typeof actions>()
  const [cancelling, setCancelling] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [readError, setReadError] = useState("")
  const [actionError, setActionError] = useState("")
  const [mismatch, setMismatch] = useState<PreferenceModel["saved"]>()
  const reloadRequired = !!mismatch && prefs.saved === mismatch
  const request = useRef(0)
  const phase = pending ? actions[pending] : state?.phase
  const running = phase === "checking" || phase === "downloading"
  const installing = phase === "installing"
  const blocked = prefs.phase !== "ready" || prefs.dirty || reloadRequired || unsavedText

  // 检查或下载结束时，最终回读优先于仍在途的旧进度。
  const read = useCallback(async () => {
    const current = ++request.current
    try {
      const next = await invoke<Status | null>("update_status")
      if (current !== request.current) return
      setState(next)
      setReadError("")
    } catch (reason) {
      if (current === request.current) setReadError(describe(reason))
    }
  }, [])
  useEffect(() => {
    void read()
    return () => { request.current++ }
  }, [read])
  useEffect(() => {
    if ((!running && !installing) || readError) return
    const timer = window.setTimeout(read, 250)
    return () => clearTimeout(timer)
  }, [read, running, installing, readError, state])
  useEffect(() => { onInstalling(installing) }, [installing, onInstalling])
  useEffect(() => {
    if (!active || blocked || phase !== "ready") setConfirming(false)
  }, [active, blocked, phase])

  async function run(command: keyof typeof actions) {
    if (pending || cancelling) return
    const install = command === "install_update"
    if (install && (blocked || !confirming || phase !== "ready")) return
    setConfirming(false)
    setActionError("")
    setMismatch(undefined)
    setPending(command)
    try {
      await invoke(command, install ? { preferences: prefs.value } : undefined)
    } catch (reason) {
      setActionError(describe(reason))
      if (reason && typeof reason === "object" && "code" in reason && reason.code === "update.unsaved") {
        setMismatch(prefs.saved)
      }
    } finally {
      await read()
      setPending(undefined)
    }
  }

  async function cancel() {
    if (cancelling || !running) return
    setCancelling(true)
    try {
      await invoke("cancel_update")
    } catch (reason) {
      setActionError(describe(reason))
    } finally {
      await read()
      setCancelling(false)
    }
  }

  function returnToSettings() {
    if (reloadRequired && !prefs.dirty && prefs.phase === "ready") {
      void prefs.load()
    }
    setMismatch(undefined)
    setActionError("")
    openPreferences()
  }

  if (!state && !readError) return null
  if (readError) {
    return (
      <section id="updates" aria-label={t("应用更新")} className="problem">
        <span role="alert" id="update-status">{localize(t, readError)}</span>
        <Button variant="outline" size="sm" id="update-refresh" onClick={read}>{t("重新读取")}</Button>
      </section>
    )
  }
  if (!state || !phase) return null

  const version = state.version ? "v" + state.version : ""
  const downloaded = state.downloaded ?? 0
  const progress = state.total && state.total > 0
    ? Math.min(100, Math.floor(100 * downloaded / state.total)) : null
  const totals = formatBytes(downloaded) +
    (progress !== null ? " / " + formatBytes(state.total!) + " · " + progress + "%" : "")
  const ready = phase === "ready"
  const canCheck = ["idle", "current", "failed", "cancelled"].includes(phase)
  const error = phase === "cancelled" || (mismatch && !reloadRequired) ? "" :
    phase === "failed" && state.error ? describe(state.error) : actionError
  const waiting = unsavedText ? t("文本尚未另存，请先保存。")
    : prefs.phase === "saving" ? t("设置正在保存，请稍候。")
    : prefs.phase === "loading" ? t("正在读取设置…")
    : prefs.phase === "unreadable" ? t("请先返回常规页重新读取设置。")
    : t("请先保存设置，更新包将保留。")
  const labels = {
    idle: t("应用更新"),
    checking: t("正在检查更新…"),
    current: t("已是最新版本"),
    available: version ? t("发现新版本 {version}", { version }) : t("发现新版本"),
    downloading: t("正在下载 {totals}", { totals }),
    ready: blocked ? waiting : confirming ? t("安装将关闭应用并重新启动。") : t("{version} 已通过签名验证", { version: version || t("更新包") }),
    installing: t("正在安装更新…"),
    discarding: t("正在放弃更新…"),
    cancelled: t("已取消更新"),
    failed: t("更新失败，请重新检查。"),
  }

  return (
    <section id="updates" aria-label={t("应用更新")}>
      <div className="update-row">
        <div id="update-status" className={error ? "error" : ""} role="status">
          {localize(t, error) || (cancelling ? t("正在取消…") : labels[phase])}
        </div>
        <div className="update-actions">
          {canCheck && (
            <Button variant="outline" size="sm" id="update-check" onClick={() => run("check_update")}>
              <RefreshCw />{phase === "idle" ? t("检查更新") : t("重新检查")}
            </Button>
          )}
          {phase === "available" && (
            <>
              <Button variant="ghost" size="sm" id="update-discard" onClick={() => run("discard_update")}>
                {t("暂不更新")}
              </Button>
              <Button size="sm" id="update-download" onClick={() => run("download_update")}>
                <Download />{t("下载更新")}
              </Button>
            </>
          )}
          {running && (
            <Button variant="outline" size="sm" id="update-cancel" onClick={cancel} disabled={cancelling}>
              {t("取消")}
            </Button>
          )}
          {ready && !confirming && (
            <>
              <Button variant="ghost" size="sm" id="update-discard" onClick={() => run("discard_update")}>
                {t("放弃更新")}
              </Button>
              {unsavedText ? (
                <Button variant="outline" size="sm" id="update-text" onClick={openText}>{t("返回文本")}</Button>
              ) : blocked && (
                <Button variant="outline" size="sm" id="update-preferences" onClick={returnToSettings}>
                  {reloadRequired && !prefs.dirty && prefs.phase === "ready" ? t("重新读取设置") : t("返回常规")}
                </Button>
              )}
              <Button size="sm" id="update-install" disabled={blocked} onClick={() => {
                setActionError("")
                setConfirming(true)
              }}>
                {t("安装更新")}
              </Button>
            </>
          )}
          {ready && confirming && (
            <>
              <Button variant="outline" size="sm" id="update-dismiss" autoFocus
                onClick={() => setConfirming(false)}>{t("暂不安装")}</Button>
              <Button size="sm" id="update-confirm" aria-describedby="update-status"
                disabled={blocked} onClick={() => run("install_update")}>{t("确认安装并重启")}</Button>
            </>
          )}
        </div>
      </div>
      {phase === "downloading" && (
        <Progress id="update-progress" aria-label={t("下载进度")} value={progress} />
      )}
      {(phase === "available" || ready) && state.notes && (
        <div id="update-notes">{state.notes}</div>
      )}
    </section>
  )
}
