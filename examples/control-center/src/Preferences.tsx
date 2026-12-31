import { useEffect, useLayoutEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { useExitRequests } from "@tauri-desktop-kit/react-window"
import {
  AlignJustify, AppWindow, ListChevronsUpDown, Monitor, Moon,
  History, Languages, Layers2, Paintbrush, PanelBottomClose, Power, RotateCcw, Sun, Wind,
} from "lucide-react"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import {
  Button, ConfirmDialog, Notice, SegmentedControl, Select, SelectContent, SelectItem,
  SelectTrigger, SelectValue, Switch,
} from "@tauri-desktop-kit/react-ui"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { describe } from "./errors"
import { Vista } from "./Vista"
import { DisplayPicker } from "./DisplayPicker"
import { materials, useMaterial, type Material } from "./useMaterial"
import { feedback, useMessages, type Language } from "./language"

const themes = [
  { value: "system", id: "theme-system", label: "跟随系统", icon: <Monitor aria-hidden /> },
  { value: "light", id: "theme-light", label: "浅色", icon: <Sun aria-hidden /> },
  { value: "dark", id: "theme-dark", label: "深色", icon: <Moon aria-hidden /> },
] as const

const densities = [
  { value: "comfortable", id: "comfortable", label: "宽松", icon: <ListChevronsUpDown aria-hidden /> },
  { value: "compact", id: "compact", label: "紧凑", icon: <AlignJustify aria-hidden /> },
] as const

type PreferencesValue = Required<Appearance> & {
  language: Language
  material: Material
  closeToTray: boolean
}

type Backup = { value: PreferencesValue; damaged: boolean }
const languages = { system: "跟随系统", "zh-CN": "简体中文", "en-US": "English" }
const defaults: PreferencesValue = {
  theme: "system", language: "system", material: "solid", compact: false, closeToTray: true, reduceMotion: false,
}

function differs(a: PreferencesValue, b: PreferencesValue) {
  return a.theme !== b.theme || a.compact !== b.compact || a.closeToTray !== b.closeToTray ||
    a.language !== b.language || a.material !== b.material || a.reduceMotion !== b.reduceMotion
}

export function usePreferences(onExit: () => void) {
  const exitRequests = useExitRequests(onExit)
  const [saved, setSaved] = useState<PreferencesValue>()
  const [value, setValue] = useState(defaults)
  const [phase, setPhase] = useState<"loading" | "unreadable" | "saving" | "ready">("loading")
  const [message, setMessage] = useState("")
  const [error, setError] = useState("")
  const [conflict, setConflict] = useState(false)
  const dirty = !!saved && differs(value, saved)

  useLayoutEffect(() => {
    applyAppearance(value)
  }, [value.theme, value.compact, value.reduceMotion])

  async function load() {
    setPhase("loading")
    setConflict(false)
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
      setConflict(false)
      setMessage("已保存")
    } catch (reason) {
      setConflict((reason as { code?: string })?.code === "settings.changed")
      setError(describe(reason))
      setMessage("")
    } finally {
      setPhase("ready")
    }
  }

  async function restore() {
    const previous = phase
    setPhase("saving")
    try {
      const result = await invoke<{ value: PreferencesValue; preserved: boolean }>("restore_preferences")
      setSaved(result.value)
      setValue(result.value)
      setError("")
      setConflict(false)
      setMessage(result.preserved ? "已恢复备份，原文件已单独保留" : "已恢复备份")
      setPhase("ready")
    } catch (reason) {
      setError(describe(reason))
      setPhase(previous)
    }
  }

  return { saved, value, phase, dirty, error, conflict, setError, setMessage, load, edit, reset, save, restore,
    message: message || (dirty ? "更改尚未保存" : "") }
}

export type PreferenceModel = ReturnType<typeof usePreferences>

function Startup({ locked }: { locked: boolean }) {
  const { t } = useMessages()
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
          <span>{t("登录时自动启动")}
            <small id="startup-tip">{t(busy ? "正在确认系统状态…" : "仅当前用户，更改立即生效")}</small>
          </span>
        </label>
        <Switch id="autostart" aria-describedby="startup-tip" aria-busy={busy}
          checked={enabled ?? false} disabled={locked || busy || enabled === undefined}
          onCheckedChange={sync} />
      </div>
      {error && <div className="problem" id="startup-problem">
        <span role="alert">{feedback(t, error)}</span>
        <Button type="button" variant="outline" size="sm" id="startup-retry"
          disabled={locked} onClick={() => sync()}>{t("重新读取")}</Button>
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
  const { t } = useMessages()
  const { value, phase, dirty, edit, error, message } = prefs
  const [hiding, setHiding] = useState(false)
  const [checking, setChecking] = useState(false)
  const [backup, setBackup] = useState<Backup>()
  const [backupOpen, setBackupOpen] = useState(false)
  const [reloading, setReloading] = useState(false)
  const disabled = installing || phase !== "ready"
  const fallback = useMaterial(windows ? value.material : undefined, value.theme)
  const retry = phase === "unreadable"

  async function preview() {
    setChecking(true)
    try {
      const found = await invoke<Backup | null>("preview_preferences")
      if (found) {
        setBackup(found)
        setBackupOpen(true)
      }
      else if (retry) prefs.setError("尚无设置备份")
      else {
        prefs.setError("")
        prefs.setMessage("尚无设置备份")
      }
    } catch (reason) {
      prefs.setError(describe(reason))
    } finally {
      setChecking(false)
    }
  }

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
            <h2><Paintbrush aria-hidden="true" />{t("外观")}</h2>
            <Button type="button" id="defaults" variant="ghost" size="sm"
              disabled={disabled || !differs(value, defaults)} onClick={prefs.reset}>
              <RotateCcw />{t("恢复默认值")}
            </Button>
          </div>
          <div className="appearance-editor">
            <WindowPreview closeToTray={value.closeToTray} />
            <div className="appearance-fields">
              <div>
                <div id="theme">{t("界面主题")}</div>
                <SegmentedControl name="theme" labelledBy="theme" className="themes" disabled={disabled}
                  options={themes.map(item => ({ ...item, label: t(item.label) }))} value={value.theme} onValueChange={theme => edit({ theme })} />
              </div>
              <div>
                <div id="density">{t("布局密度")}</div>
                <SegmentedControl name="density" labelledBy="density" disabled={disabled} options={densities.map(item => ({ ...item, label: t(item.label) }))}
                  value={value.compact ? "compact" : "comfortable"} onValueChange={density => edit({ compact: density === "compact" })} />
              </div>
            </div>
          </div>
          <div className="appearance-options">
            <div className="setting-row">
              <label htmlFor="language" className="setting-label"><Languages aria-hidden />{t("显示语言")}</label>
              <Select value={value.language} disabled={disabled}
                onValueChange={language => edit({ language: language as Language })}>
                <SelectTrigger id="language" size="sm"><SelectValue /></SelectTrigger>
                <SelectContent position="popper">
                  {Object.entries(languages).map(([id, label]) =>
                    <SelectItem key={id} value={id}>{t(label)}</SelectItem>)}
                </SelectContent>
              </Select>
            </div>
            {windows && <div className="setting-row">
              <label htmlFor="material" className="setting-label"><Layers2 aria-hidden />{t("窗口材质")}</label>
              <Select value={value.material} disabled={disabled}
                onValueChange={material => edit({ material: material as Material })}>
                <SelectTrigger id="material" size="sm" aria-describedby={fallback ? "material-notice" : undefined}>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent position="popper">
                  {Object.entries(materials).map(([id, label]) =>
                    <SelectItem key={id} value={id}>{t(label)}</SelectItem>)}
                </SelectContent>
              </Select>
            </div>}
          </div>
          {windows && fallback && <div className="material-notice" role="status" id="material-notice">{t(fallback)}</div>}
          <h2 className="setting-divider"><AppWindow aria-hidden="true" />{t(windows ? "窗口与启动" : "窗口")}</h2>
          <DisplayPicker disabled={disabled} />
          <div className="appearance-options">
            <div className="setting-row">
              <label htmlFor="close-to-tray" className="setting-label"><PanelBottomClose aria-hidden="true" />{t("关闭时收起到托盘")}</label>
              <Switch name="closeToTray" id="close-to-tray" disabled={disabled}
                checked={value.closeToTray} onCheckedChange={closeToTray => edit({ closeToTray })} />
            </div>
            <div className="setting-row" title={t("未开启时跟随系统动效设置")}>
              <label htmlFor="reduce-motion" className="setting-label"><Wind aria-hidden />{t("减弱动效")}</label>
              <Switch name="reduceMotion" id="reduce-motion" disabled={disabled}
                checked={value.reduceMotion} onCheckedChange={reduceMotion => edit({ reduceMotion })} />
            </div>
          </div>
        </fieldset>
        {windows && <Startup locked={installing} />}
      </main>
      <ActionBar statusId="status" error={!!error}
        status={!error && phase === "ready" && message && !dirty
          ? <Notice key={message} tone={message === "尚无设置备份" ? "info" : "success"}
              duration={message.includes("原文件") ? 0 : 4000} dismissLabel={t("关闭提示")}
              onDismiss={() => prefs.setMessage("")}>{feedback(t, message)}</Notice>
          : feedback(t, error || message)}
        leading={
          <div className="preferences-tools">
          <Button type="button" variant="ghost" size="sm" id="hide" disabled={hiding || phase === "saving" || installing}
            aria-label={t("隐藏到托盘")} title={t("隐藏到托盘")} onClick={hide}><PanelBottomClose /><span>{t("隐藏到托盘")}</span></Button>
          <Button type="button" variant="ghost" size="icon-sm" id="preview-backup"
            disabled={checking || phase === "loading" || phase === "saving" || installing}
            aria-label={t("查看备份")} title={t("查看备份")} onClick={preview}><History /></Button>
          </div>
        }>
        {prefs.conflict && <Button type="button" variant="outline" size="sm" disabled={disabled}
          id="reload-settings" onClick={() => setReloading(true)}>{t("重新读取")}</Button>}
        <Button type="submit" id="save" disabled={installing || checking || (!retry && (disabled || !dirty || prefs.conflict))}>
          {t(retry ? "重新读取" : "保存")}
        </Button>
      </ActionBar>
      <ConfirmDialog open={reloading} title={t("重新读取")} description={t("未保存的设置将被丢弃。")}
        cancelLabel={t("继续编辑")} confirmLabel={t("重新读取")} destructive
        onCancel={() => setReloading(false)} onConfirm={() => { setReloading(false); void prefs.load() }} />
      {backup && <ConfirmDialog open={backupOpen} title={t("恢复设置备份？")}
        description={<>
          <span className="backup-summary">{[
            t(themes.find(item => item.value === backup.value.theme)!.label),
            t(backup.value.compact ? "紧凑" : "宽松"),
            t(languages[backup.value.language]),
            t(materials[backup.value.material]),
            t(backup.value.reduceMotion ? "减弱动效" : "系统动效"),
            t(backup.value.closeToTray ? "关闭时收起到托盘" : "关闭时退出"),
          ].join(" · ")}</span>
          {t(backup.damaged ? "当前文件已损坏，恢复前会单独保留原件。"
            : dirty ? "未保存的设置会被丢弃，当前文件会保留为备份。" : "当前设置将保留为备份。")}
        </>}
        cancelLabel={t("取消")} confirmLabel={t("恢复备份")} busy={phase === "saving"}
        onCancel={() => setBackupOpen(false)} onConfirm={async () => { await prefs.restore(); setBackupOpen(false) }} />}
    </form>
  )
}
