import { useEffect, useLayoutEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { useExitRequests } from "@tauri-desktop-kit/react-window"
import {
  AlignJustify, AppWindow, ListChevronsUpDown, Monitor, Moon,
  Paintbrush, PanelBottomClose, Power, RotateCcw, Sun,
} from "lucide-react"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import { Button, SegmentedControl, Switch } from "@tauri-desktop-kit/react-ui"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { describe } from "./errors"
import { Vista } from "./Vista"

const themes = [
  { value: "system", id: "theme-system", label: "跟随系统", icon: <Monitor aria-hidden /> },
  { value: "light", id: "theme-light", label: "浅色", icon: <Sun aria-hidden /> },
  { value: "dark", id: "theme-dark", label: "深色", icon: <Moon aria-hidden /> },
] as const

const densities = [
  { value: "comfortable", id: "comfortable", label: "宽松", icon: <ListChevronsUpDown aria-hidden /> },
  { value: "compact", id: "compact", label: "紧凑", icon: <AlignJustify aria-hidden /> },
] as const

type PreferencesValue = Appearance & {
  closeToTray: boolean
}

const defaults: PreferencesValue = { theme: "system", compact: false, closeToTray: true }

function differs(a: PreferencesValue, b: PreferencesValue) {
  return a.theme !== b.theme || a.compact !== b.compact || a.closeToTray !== b.closeToTray
}

export function usePreferences(onExit: () => void) {
  const exitRequests = useExitRequests(onExit)
  const [saved, setSaved] = useState<PreferencesValue>()
  const [value, setValue] = useState(defaults)
  const [phase, setPhase] = useState<"loading" | "unreadable" | "saving" | "ready">("loading")
  const [message, setMessage] = useState("")
  const [error, setError] = useState("")
  const dirty = !!saved && differs(value, saved)

  useLayoutEffect(() => {
    applyAppearance({ theme: value.theme, compact: value.compact })
  }, [value.theme, value.compact])

  async function load() {
    setPhase("loading")
    setError("")
    setMessage("正在读取设置…")
    try {
      const data = await invoke<PreferencesValue>("load_preferences", { requests: exitRequests() })
      setSaved(data)
      setValue(data)
      setMessage("")
      setPhase("ready")
    } catch (reason) {
      setError(describe(reason))
      setMessage("")
      setPhase("unreadable")
    }
  }
  useEffect(() => { void load() }, [])

  function edit(changes: Partial<PreferencesValue>) {
    setValue({ ...value, ...changes })
    setMessage("")
    setError("")
  }

  function reset() {
    if (phase !== "ready" || !saved) return
    setValue(defaults)
    setError("")
    setMessage(differs(defaults, saved) ? "默认值尚未保存" : "已恢复默认值")
  }

  async function save() {
    if (phase === "unreadable") return load()
    if (phase !== "ready" || !dirty) return
    setPhase("saving")
    setMessage("正在保存…")
    setError("")
    try {
      await invoke("save_preferences", { preferences: value })
      setSaved(value)
      setMessage("已保存")
    } catch (reason) {
      setError(describe(reason))
      setMessage("")
    } finally {
      setPhase("ready")
    }
  }

  return { saved, value, phase, dirty, error, setError, load, edit, reset, save,
    message: message || (dirty ? "更改尚未保存" : "") }
}

export type PreferenceModel = ReturnType<typeof usePreferences>

function Startup({ locked }: { locked: boolean }) {
  const [enabled, setEnabled] = useState<boolean>()
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState("")

  async function sync(requested?: boolean) {
    setBusy(true)
    setError("")
    try {
      const current = requested === undefined
        ? await invoke<boolean>("startup_enabled")
        : await invoke<boolean>("set_startup", { enabled: requested })
      setEnabled(current)
    } catch (reason) {
      setEnabled(undefined)
      setError(describe(reason))
    } finally {
      setBusy(false)
    }
  }
  useEffect(() => { void sync() }, [])

  return (
    <section id="startup">
      <div className="setting-row">
        <label htmlFor="autostart" className="setting-label"><Power aria-hidden="true" />
          <span>登录时自动启动
            <small id="startup-tip">{busy ? "正在确认系统状态…" : "仅当前用户，更改立即生效"}</small>
          </span>
        </label>
        <Switch id="autostart" aria-describedby="startup-tip" aria-busy={busy}
          checked={enabled ?? false} disabled={locked || busy || enabled === undefined}
          onCheckedChange={sync} />
      </div>
      {error && <div className="problem" id="startup-problem">
        <span role="alert">{error}</span>
        <Button type="button" variant="outline" size="sm" id="startup-retry"
          disabled={locked} onClick={() => sync()}>重新读取</Button>
      </div>}
    </section>
  )
}

function WindowPreview({ closeToTray }: { closeToTray: boolean }) {
  return (
    <div className="desktop-preview" aria-hidden="true">
      <Vista />
      <div className="sample-window">
        <div className="sample-title"><img src="/mark.svg" alt="" /><i /><i /><i /></div>
        <div className="sample-nav"><i /><i /><i /></div>
        <div className="sample-content">
          <i />
          <div><i /><b className="on" /></div>
          <div><i /><b /></div>
          <div><i /><b className={closeToTray ? "on" : undefined} /></div>
        </div>
      </div>
    </div>
  )
}

type Props = { prefs: PreferenceModel; windows: boolean; installing: boolean }

export function Preferences({ prefs, windows, installing }: Props) {
  const { value, phase, dirty, edit, error, message } = prefs
  const [hiding, setHiding] = useState(false)
  const disabled = installing || phase !== "ready"
  const retry = phase === "unreadable"

  async function hide() {
    setHiding(true)
    try {
      await invoke("hide_to_tray")
    } catch (reason) {
      prefs.setError(describe(reason))
    } finally {
      setHiding(false)
    }
  }

  return (
    <form id="preferences" inert={installing} onSubmit={event => {
      event.preventDefault()
      if (!installing) void prefs.save()
    }}>
      <main id="general">
        <fieldset id="options" disabled={disabled}>
          <div className="setting-row">
            <h2><Paintbrush aria-hidden="true" />外观</h2>
            <Button type="button" id="defaults" variant="ghost" size="sm"
              disabled={disabled || !differs(value, defaults)} onClick={prefs.reset}>
              <RotateCcw />恢复默认值
            </Button>
          </div>
          <div className="appearance-editor">
            <WindowPreview closeToTray={value.closeToTray} />
            <div className="appearance-fields">
              <div>
                <div id="theme">界面主题</div>
                <SegmentedControl name="theme" labelledBy="theme" className="themes" disabled={disabled}
                  options={themes} value={value.theme} onValueChange={theme => edit({ theme })} />
              </div>
              <div>
                <div id="density">布局密度</div>
                <SegmentedControl name="density" labelledBy="density" disabled={disabled} options={densities}
                  value={value.compact ? "compact" : "comfortable"} onValueChange={density => edit({ compact: density === "compact" })} />
              </div>
            </div>
          </div>
          <h2 className="setting-divider"><AppWindow aria-hidden="true" />{windows ? "窗口与启动" : "窗口"}</h2>
          <div className="setting-row">
            <label htmlFor="close-to-tray" className="setting-label"><PanelBottomClose aria-hidden="true" />关闭时收起到托盘</label>
            <Switch name="closeToTray" id="close-to-tray" disabled={disabled}
              checked={value.closeToTray} onCheckedChange={closeToTray => edit({ closeToTray })} />
          </div>
        </fieldset>
        {windows && <Startup locked={installing} />}
      </main>
      <ActionBar statusId="status" status={error || message} error={!!error}
        leading={
          <Button type="button" variant="ghost" size="sm" id="hide" disabled={hiding || phase === "saving" || installing}
            aria-label="隐藏到托盘" title="隐藏到托盘" onClick={hide}><PanelBottomClose /><span>隐藏到托盘</span></Button>
        }>
        <Button type="submit" id="save" disabled={installing || (!retry && (disabled || !dirty))}>
          {retry ? "重新读取" : "保存"}
        </Button>
      </ActionBar>
    </form>
  )
}
