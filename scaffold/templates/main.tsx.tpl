import { useEffect, useEffectEvent, useLayoutEffect, useState } from "react"
import { createRoot } from "react-dom/client"
import { invoke } from "@tauri-apps/api/core"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import {
  Button, ConfirmDialog, SegmentedControl, Select, SelectContent, SelectItem, SelectTrigger,
} from "@tauri-desktop-kit/react-ui"
import { useTranslator } from "@tauri-desktop-kit/i18n/react"
import { resources } from "./messages"
import { useExitRequests } from "@tauri-desktop-kit/react-window"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { Languages, Monitor, Moon, NotebookPen, RotateCw, Save, Sun } from "lucide-react"
// #if custom
import { Titlebar } from "@tauri-desktop-kit/react-shell"
import { productName } from "./brand"
// #endif
// #if tray
import { Power } from "lucide-react"
// #endif
// #if widget
import { Channel, isTauri } from "@tauri-apps/api/core"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { Clock } from "lucide-react"
// #endif
import "./style.css"

type Language = "system" | "zh-CN" | "en-US"
type Note = { text: string; theme: Appearance["theme"]; language: Language }
const languages = { system: "跟随系统", "zh-CN": "简体中文", "en-US": "English" }
function problem(reason: unknown) {
  return typeof reason === "string" && Object.hasOwn(resources["en-US"], reason) ? reason : "操作失败，请重试。"
}
const themes = [
  { value: "system", label: "跟随系统", id: "theme-system", icon: <Monitor aria-hidden /> },
  { value: "light", label: "浅色", id: "theme-light", icon: <Sun aria-hidden /> },
  { value: "dark", label: "深色", id: "theme-dark", icon: <Moon aria-hidden /> },
] as const

function App() {
  const [saved, setSaved] = useState<Note>()
  const [draft, setDraft] = useState<Note>({ text: "", theme: "system", language: "system" })
  const { locale, t } = useTranslator(resources, "zh-CN", draft.language)
  const [busy, setBusy] = useState<"load" | "save" | null>("load")
  const [noteError, setNoteError] = useState("")
  const [readFailed, setReadFailed] = useState(false)
  const [decision, setDecision] = useState<{ kind: "reload" | "exit"; open: boolean }>({ kind: "reload", open: false })
  const exitRequests = useExitRequests(quit)
  const dirty = !!saved && (draft.text !== saved.text || draft.theme !== saved.theme || draft.language !== saved.language)
  const locked = !saved || readFailed || busy === "load"

  useLayoutEffect(() => {
    document.documentElement.lang = locale
    applyAppearance({ theme: draft.theme, compact: false })
  }, [draft.theme, locale])

// #if tray
  const { locale: savedLocale } = useTranslator(resources, "zh-CN", saved?.language)
  useEffect(() => {
    void invoke("set_tray_language", { english: savedLocale === "en-US" })
      .catch(reason => setNoteError(problem(reason)))
  }, [savedLocale])

// #endif

  async function load() {
    setBusy("load")
    setNoteError("")
    try {
      const note = await invoke<Note>("load_note", { requests: exitRequests() })
      setSaved(note)
      setDraft(note)
      setReadFailed(false)
    } catch (reason) {
      setReadFailed(true)
      setNoteError(problem(reason))
    } finally {
      setBusy(null)
    }
  }

  useEffect(() => { void load() }, [])

  async function save() {
    if (locked || !dirty || busy || decision.open) return
    setBusy("save")
    setNoteError("")
    try {
      await invoke("save_note", { note: draft })
      // 写入期间可以继续编辑，只把提交时的快照标记为已保存。
      setSaved(draft)
    } catch (reason) {
      setNoteError(problem(reason))
    } finally {
      setBusy(null)
    }
  }

  const onShortcut = useEffectEvent((event: KeyboardEvent) => {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.isComposing &&
        event.key.toLowerCase() === "s") {
      event.preventDefault()
      if (!event.repeat) void save()
    }
  })

  useEffect(() => {
    window.addEventListener("keydown", onShortcut)
    return () => window.removeEventListener("keydown", onShortcut)
  }, [])

  function quit() {
    if (busy === "save") return
    if (!dirty) return void exit()
    setDecision({ kind: "exit", open: true })
// #if tray
    void invoke("reveal_editor").catch(reason => setNoteError(problem(reason)))
// #endif
  }

  async function exit() {
    try {
      await invoke("confirm_exit")
    } catch (reason) {
      setNoteError(problem(reason))
    }
  }

// #if widget
  const [clock, setClock] = useState(false)
  const [switching, setSwitching] = useState(true)
  const [clockError, setClockError] = useState("")
  useEffect(() => {
    void invoke<boolean>("clock_enabled").then(setClock)
      .catch(reason => setClockError(problem(reason))).finally(() => setSwitching(false))
  }, [])
  async function toggleClock() {
    setSwitching(true)
    setClockError("")
    try {
      setClock(await invoke<boolean>("set_clock", { enabled: !clock }))
    } catch (reason) {
      setClockError(problem(reason))
    } finally {
      setSwitching(false)
    }
  }

  const error = noteError || clockError
// #else
  const error = noteError
// #endif
  const status = busy === "load" ? "正在读取…" : busy === "save" ? "正在保存…" :
    dirty ? "未保存" : "已保存"

  return (
    <main className="kit-shell">
// #if custom
      <Titlebar title={productName} icon={<img src="/mark.svg" width="17" height="17" alt="" />}
        labels={{ minimize: t("最小化"), maximize: t("最大化"), restore: t("还原"),
          failed: t("窗口操作失败，请重试。"),
// #if tray
          close: t("收起到托盘") }}
// #else
          close: t("关闭") }}
// #endif
        requestClose={() => invoke<void>("close_window")} />
// #endif
      <div className="tools">
        <label htmlFor="note"><NotebookPen aria-hidden />{t("便签")}</label>
        <Button id="reload" size="icon-sm" variant="ghost" aria-label={t("重新读取")} title={t("重新读取")}
          disabled={locked || !!busy} onClick={() => {
            if (dirty) setDecision({ kind: "reload", open: true })
            else void load()
          }}>
          <RotateCw aria-hidden />
        </Button>
        <Select value={draft.language} disabled={locked}
          onValueChange={language => setDraft({ ...draft, language: language as Language })}>
          <SelectTrigger id="language" size="sm" aria-label={t("语言")} title={t(languages[draft.language])}>
            <Languages aria-hidden />
          </SelectTrigger>
          <SelectContent position="popper" align="start">
            {Object.entries(languages).map(([key, label]) =>
              <SelectItem key={key} value={key}>{t(label)}</SelectItem>)}
          </SelectContent>
        </Select>
        <span className="sr-only" id="theme-label">{t("主题")}</span>
        <SegmentedControl name="theme" labelledBy="theme-label" options={themes.map(item => ({ ...item, label: t(item.label) }))}
          disabled={locked} value={draft.theme} onValueChange={theme => setDraft({ ...draft, theme })} />
      </div>
      <textarea id="note" placeholder={locked ? "" : t("写点什么…")} value={draft.text}
        disabled={locked} onChange={event => setDraft({ ...draft, text: event.target.value })} />
      <ActionBar statusId="note-status" error={!!error} status={t(error || status)}
// #if tray
        leading={
          <div className="auxiliary">
            <Button id="quit" size="sm" variant="ghost" disabled={busy === "save"} onClick={quit}>
              <Power aria-hidden />{t("退出")}
            </Button>
// #if widget
            <Button id="toggle-clock" size="sm" variant="ghost" disabled={switching}
              aria-pressed={clock} onClick={toggleClock} title={t(clock ? "隐藏桌面时钟" : "显示桌面时钟")}>
              <Clock aria-hidden />{t("时钟")}
            </Button>
// #endif
          </div>
        }
// #endif
      >
        {readFailed && !busy ? (
          <Button id="retry" size="sm" onClick={load}><RotateCw aria-hidden />{t("重试")}</Button>
        ) : (
          <Button id="save" size="sm" disabled={!dirty || !!busy} title={t("保存") + " (Ctrl+S)"} onClick={save}>
            <Save aria-hidden />{t("保存")}
          </Button>
        )}
      </ActionBar>
      <ConfirmDialog open={decision.open} destructive title={t(decision.kind === "exit" ? "确定退出？" : "重新读取便签？")}
        description={t("未保存的更改将被丢弃。")} cancelLabel={t("继续编辑")}
        confirmLabel={t(decision.kind === "exit" ? "退出" : "重新读取")}
        onCancel={() => setDecision({ ...decision, open: false })}
        onConfirm={() => {
          setDecision({ ...decision, open: false })
          if (decision.kind === "exit") void exit()
          else void load()
        }} />
    </main>
  )
}

const root = createRoot(document.getElementById("root")!)
// #if widget
function ClockWindow() {
  const [now, setNow] = useState(() => new Date())
  const [english, setEnglish] = useState(false)
  const { locale, date } = useTranslator(resources, "zh-CN", english ? "en-US" : "zh-CN")
  useEffect(() => {
    const changes = new Channel<boolean>(setEnglish)
    void invoke<boolean>("clock_language", { changes }).then(setEnglish).catch(() => {})
  }, [])
  useEffect(() => {
    let timer: number
    function tick() {
      const next = new Date()
      setNow(next)
      timer = window.setTimeout(tick, 60000 - next.getTime() % 60000)
    }
    tick()
    return () => clearTimeout(timer)
  }, [])

  return (
    <time className="clock" lang={locale} dateTime={now.toISOString()}>
      <strong>{date(now, { hourCycle: "h23", hour: "2-digit", minute: "2-digit" })}</strong>
      <span>{date(now, { month: "short", day: "numeric" })}<br />{date(now, { weekday: "long" })}</span>
    </time>
  )
}

root.render(isTauri() && getCurrentWindow().label === "clock" ? <ClockWindow /> : <App />)
// #else
root.render(<App />)
// #endif
