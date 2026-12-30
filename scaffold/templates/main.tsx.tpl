import { useEffect, useEffectEvent, useLayoutEffect, useState } from "react"
import { createRoot } from "react-dom/client"
import { invoke } from "@tauri-apps/api/core"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import { Button, SegmentedControl } from "@tauri-desktop-kit/react-ui"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { Monitor, Moon, NotebookPen, RotateCw, Save, Sun } from "lucide-react"
// #if custom
import { Titlebar } from "@tauri-desktop-kit/react-shell"
import { productName } from "./brand"
// #endif
// #if tray
import { Power } from "lucide-react"
// #endif
// #if widget
import { isTauri } from "@tauri-apps/api/core"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { Clock } from "lucide-react"
// #endif
import "./style.css"

type Note = { text: string; theme: Appearance["theme"] }
const themes = [
  { value: "system", label: "系统", id: "theme-system", icon: <Monitor aria-hidden /> },
  { value: "light", label: "浅色", id: "theme-light", icon: <Sun aria-hidden /> },
  { value: "dark", label: "深色", id: "theme-dark", icon: <Moon aria-hidden /> },
] as const

function App() {
  const [saved, setSaved] = useState<Note>()
  const [draft, setDraft] = useState<Note>({ text: "", theme: "system" })
  const [busy, setBusy] = useState<"load" | "save" | null>("load")
  const [noteError, setNoteError] = useState("")
  const [readFailed, setReadFailed] = useState(false)
  const dirty = !!saved && (draft.text !== saved.text || draft.theme !== saved.theme)
  const locked = !saved || readFailed || busy === "load"

  useLayoutEffect(() => {
    applyAppearance({ theme: draft.theme, compact: false })
  }, [draft.theme])

  async function load() {
    setBusy("load")
    setNoteError("")
    try {
      const note = await invoke<Note>("load_note")
      setSaved(note)
      setDraft(note)
      setReadFailed(false)
    } catch (reason) {
      setReadFailed(true)
      setNoteError("读取失败 · " + String(reason))
    } finally {
      setBusy(null)
    }
  }

  useEffect(() => { void load() }, [])

  async function save() {
    if (locked || !dirty || busy) return
    setBusy("save")
    setNoteError("")
    try {
      await invoke("save_note", { note: draft })
      // 写入期间可以继续编辑，只把提交时的快照标记为已保存。
      setSaved(draft)
    } catch (reason) {
      setNoteError("保存失败 · " + String(reason))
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

// #if tray
  async function quit() {
    if (busy === "save" || (dirty && !window.confirm("放弃未保存的更改并退出？"))) return
    try {
      await invoke("quit_app")
    } catch (reason) {
      setNoteError("退出失败 · " + String(reason))
    }
  }

// #endif
// #if widget
  const [clock, setClock] = useState(false)
  const [switching, setSwitching] = useState(false)
  const [clockError, setClockError] = useState("")
  async function toggleClock() {
    setSwitching(true)
    setClockError("")
    try {
      setClock(await invoke<boolean>("set_clock", { enabled: !clock }))
    } catch (reason) {
      setClockError("时钟操作失败 · " + String(reason))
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
// #if tray
        labels={{ close: "收起到托盘" }} requestClose={() => invoke<void>("close_window")} />
// #else
        requestClose={async () => {
          if (busy === "save" || (dirty && !window.confirm("放弃未保存的更改并关闭？"))) return
          await invoke("close_window")
        }} />
// #endif
// #endif
      <div className="tools">
        <label htmlFor="note"><NotebookPen aria-hidden />便签</label>
        <Button id="reload" size="icon-sm" variant="ghost" aria-label="重新读取" title="重新读取"
          disabled={locked || !!busy} onClick={() => {
            if (!dirty || window.confirm("放弃未保存的更改，重新读取便签？")) void load()
          }}>
          <RotateCw aria-hidden />
        </Button>
        <span className="sr-only" id="theme-label">主题</span>
        <SegmentedControl name="theme" labelledBy="theme-label" options={themes}
          disabled={locked} value={draft.theme} onValueChange={theme => setDraft({ ...draft, theme })} />
      </div>
      <textarea id="note" placeholder={locked ? "" : "写点什么…"} value={draft.text}
        disabled={locked} onChange={event => setDraft({ ...draft, text: event.target.value })} />
      <ActionBar statusId="note-status" error={!!error} status={error || status}
// #if tray
        leading={
          <div className="auxiliary">
            <Button id="quit" size="sm" variant="ghost" disabled={busy === "save"} onClick={quit}>
              <Power aria-hidden />退出
            </Button>
// #if widget
            <Button id="toggle-clock" size="sm" variant="ghost" disabled={switching}
              aria-pressed={clock} onClick={toggleClock} title={clock ? "隐藏桌面时钟" : "显示桌面时钟"}>
              <Clock aria-hidden />时钟
            </Button>
// #endif
          </div>
        }
// #endif
      >
        {readFailed && !busy ? (
          <Button id="retry" size="sm" onClick={load}><RotateCw aria-hidden />重试</Button>
        ) : (
          <Button id="save" size="sm" disabled={!dirty || !!busy} title="保存 (Ctrl+S)" onClick={save}>
            <Save aria-hidden />保存
          </Button>
        )}
      </ActionBar>
    </main>
  )
}

const root = createRoot(document.getElementById("root")!)
// #if widget
const time = new Intl.DateTimeFormat("zh-CN", { hourCycle: "h23", hour: "2-digit", minute: "2-digit" })
const date = new Intl.DateTimeFormat("zh-CN", { month: "long", day: "numeric" })

function ClockWindow() {
  const [now, setNow] = useState(() => new Date())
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
    <time className="clock" dateTime={now.toISOString()}>
      <strong>{time.format(now)}</strong>
      <span>{date.format(now)}<br />{now.toLocaleDateString("zh-CN", { weekday: "long" })}</span>
    </time>
  )
}

root.render(isTauri() && getCurrentWindow().label === "clock" ? <ClockWindow /> : <App />)
// #else
root.render(<App />)
// #endif
