import { feedback as localize, Messages, useMessages } from "./language"
import { useWindowAppearance } from "./useWindowAppearance"
import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import {
  AppWindow, ArrowDown, ArrowDownLeft, ArrowDownRight, ArrowLeft, ArrowRight,
  ArrowUp, ArrowUpLeft, ArrowUpRight, Fullscreen, Monitor, MousePointer2, Pin, RotateCcw,
} from "lucide-react"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import {
  Button, RadioGroup, RadioGroupItem, SegmentedControl, Select, SelectContent,
  SelectItem, SelectTrigger, SelectValue, Switch,
} from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"
import { Vista } from "./Vista"
import "./overlay.css"

const layers = [
  { value: "normal", label: "普通", id: "overlay-layer-normal", icon: <AppWindow aria-hidden /> },
  { value: "topmost", label: "置顶", id: "overlay-layer-topmost", icon: <Pin aria-hidden /> },
  { value: "desktop", label: "桌面", id: "overlay-layer-desktop", icon: <Monitor aria-hidden /> },
] as const

const anchors = [
  ["topLeft", "左上角", ArrowUpLeft], ["top", "顶部居中", ArrowUp], ["topRight", "右上角", ArrowUpRight],
  ["left", "左侧居中", ArrowLeft], ["right", "右侧居中", ArrowRight],
  ["bottomLeft", "左下角", ArrowDownLeft], ["bottom", "底部居中", ArrowDown], ["bottomRight", "右下角", ArrowDownRight],
] as const

type Options = {
  enabled: boolean
  display: string | null
  anchor: typeof anchors[number][0]
  layer: typeof layers[number]["value"]
  passThrough: boolean
  avoidFullscreen: boolean
}
type Display = { id: string; width: number; height: number; scale: number; primary: boolean }
type Status = { options: Options; displays: Display[]; visible: boolean; avoiding: boolean; error: string | null }
type Props = { active: boolean; installing: boolean }

const defaults: Options = {
  enabled: false, display: null, anchor: "top", layer: "topmost", passThrough: true, avoidFullscreen: true,
}

function ClockFace({ seconds = false }: { seconds?: boolean }) {
  const { date } = useMessages()
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    let timer: number
    const period = seconds ? 1000 : 60000
    function tick() {
      const date = new Date()
      setNow(date)
      timer = window.setTimeout(tick, period - date.getTime() % period)
    }
    tick()
    return () => clearTimeout(timer)
  }, [seconds])

  return (
    <span className="overlay-face">
      <span className="overlay-landscape"><Vista /></span>
      <time dateTime={now.toISOString()}>
        <span className="overlay-time">
          {date(now, { hourCycle: "h23", hour: "2-digit", minute: "2-digit" })}
          {seconds && <small>:{String(now.getSeconds()).padStart(2, "0")}</small>}
        </span>
        <span className="overlay-day">{date(now, { month: "short", day: "numeric" })}<span>{date(now, { weekday: "short" })}</span></span>
      </time>
    </span>
  )
}

export function ClockWindow() {
  const { messages } = useWindowAppearance("clock")
  const [seconds, setSeconds] = useState(false)
  return (
    <Messages.Provider value={messages}>
      <button type="button" id="clock-face" aria-pressed={seconds} title={messages.t("单击切换秒数")}
        onClick={() => setSeconds(previous => !previous)}>
        <ClockFace seconds={seconds} />
      </button>
    </Messages.Provider>
  )
}

function useOverlay(active: boolean) {
  const [status, setStatus] = useState<Status>()
  const [readError, setReadError] = useState("")
  const [writeError, setWriteError] = useState("")
  const [busy, setBusy] = useState(false)
  const request = useRef(0)

  useEffect(() => {
    if (!active || busy) return
    const current = ++request.current
    let timer: number
    async function refresh() {
      try {
        const next = await invoke<Status>("overlay_status")
        if (current !== request.current) return
        setStatus(next)
        setReadError("")
      } catch (reason) {
        if (current === request.current) setReadError(describe(reason))
      }
      if (current === request.current) timer = window.setTimeout(refresh, 1500)
    }
    void refresh()
    return () => {
      request.current++
      clearTimeout(timer)
    }
  }, [active, busy])

  async function change(values: Partial<Options>) {
    if (busy || !status) return
    request.current++
    setBusy(true)
    setWriteError("")
    try {
      setStatus(await invoke<Status>("set_overlay", { options: { ...status.options, ...values } }))
    } catch (reason) {
      setWriteError(describe(reason))
    } finally {
      setBusy(false)
    }
  }
  return { status, change, busy, readError, error: readError || writeError || status?.error }
}

function displayLabel(display: Display) {
  return display.width + " × " + display.height + " · " + Math.round(display.scale * 100) + "%"
}

export function Overlay({ active, installing }: Props) {
  const { t } = useMessages()
  const { status, change, busy, readError, error } = useOverlay(active && !installing)
  const options = status?.options ?? defaults
  const displays = status?.displays ?? []
  const selected = displays.find(display => display.id === options.display)
  const primary = displays.find(display => display.primary)
  const desktop = options.layer === "desktop"
  const locked = !status || !!readError || busy || installing
  const placementLocked = locked || !displays.length
  const unchanged = (Object.keys(defaults) as (keyof Options)[]).every(key => defaults[key] === options[key])
  const message = !status ? t("正在读取…") : status.avoiding ? t("全屏避让中") :
    options.enabled && !status.visible ? t("时钟已隐藏") : t("仅本次运行有效")

  return (
    <section className="overlay-settings" aria-label={t("浮窗设置")} inert={installing} aria-busy={busy}>
      <div className="overlay-scroll">
        <div className="overlay-header">
          {active && <ClockFace />}
          <label htmlFor="overlay-enabled" className="overlay-toggle">
            <span>{t("显示")}<span>{t("时钟")}</span></span>
            <Switch id="overlay-enabled" aria-label={t("显示时钟")}
              disabled={locked || (!options.enabled && !displays.length)} checked={options.enabled}
              onCheckedChange={enabled => change({ enabled })} />
          </label>
        </div>
        <div className="overlay-placement">
          <div className="overlay-fields">
            <div>
              <label htmlFor="overlay-display">{t("显示器")}</label>
              <Select disabled={placementLocked} value={options.display ?? "primary"}
                onValueChange={value => change({ display: value === "primary" ? null : value })}>
                <SelectTrigger id="overlay-display" size="sm">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="primary">{t("跟随主屏")}{primary && " · " + displayLabel(primary)}</SelectItem>
                  {options.display && !selected && (
                    <SelectItem value={options.display} disabled>
                      {displays.length ? t("原屏已断开 · 暂用主屏") : t("原屏已断开")}
                    </SelectItem>
                  )}
                  {displays.map((item, index) => (
                    <SelectItem key={item.id} value={item.id}>
                      {t("显示器")} {index + 1} · {displayLabel(item)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <div>
              <div id="overlay-layer-label">{t("窗口层级")}</div>
              <SegmentedControl name="overlay-layer" labelledBy="overlay-layer-label"
                disabled={placementLocked} options={layers.map(item => ({ ...item, label: t(item.label) }))} value={options.layer} onValueChange={layer => change({ layer })} />
            </div>
          </div>
          <div>
            <div className="overlay-position-label">
              <span id="overlay-position-label">{t("吸附位置")}</span>
              <span>{t(anchors.find(([value]) => value === options.anchor)?.[1] ?? "")}</span>
            </div>
            <RadioGroup aria-labelledby="overlay-position-label" className="overlay-anchors" value={options.anchor}
              disabled={placementLocked} onValueChange={anchor => change({ anchor: anchor as Options["anchor"] })}>
              {anchors.map(([value, label, Icon]) => (
                <label key={value} title={t(label)}>
                  <RadioGroupItem id={"overlay-anchor-" + value} value={value} aria-label={t(label)} />
                  <Icon aria-hidden />
                </label>
              ))}
              <Monitor aria-hidden />
            </RadioGroup>
          </div>
        </div>
        <div className="setting-row">
          <label className="setting-label" htmlFor="overlay-pass">
            <MousePointer2 aria-hidden />
            <span>{t("鼠标穿透")}
              {desktop ? <small>{t("桌面层始终允许穿透")}</small> :
                !options.passThrough && <small>{t("单击时钟可切换秒数")}</small>}
            </span>
          </label>
          <Switch id="overlay-pass" aria-label={t("鼠标穿透")} disabled={placementLocked || desktop}
            checked={desktop || options.passThrough} onCheckedChange={passThrough => change({ passThrough })} />
        </div>
        <div className="setting-row">
          <label className="setting-label" htmlFor="overlay-avoid"><Fullscreen aria-hidden />{t("全屏时自动隐藏")}</label>
          <Switch id="overlay-avoid" disabled={placementLocked} checked={options.avoidFullscreen}
            onCheckedChange={avoidFullscreen => change({ avoidFullscreen })} />
        </div>
      </div>
      <ActionBar statusId="overlay-status" status={localize(t, error) || message} error={!!error}>
        <Button id="overlay-reset" size="sm" variant="ghost" disabled={locked || unchanged}
          title={t("关闭时钟并恢复默认设置")} onClick={() => change(defaults)}>
          <RotateCcw />{t("恢复默认")}
        </Button>
      </ActionBar>
    </section>
  )
}
