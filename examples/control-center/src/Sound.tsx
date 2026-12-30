import { feedback as localize, useMessages } from "./language"
import { useEffect, useState } from "react"
import { Channel, invoke } from "@tauri-apps/api/core"
import { AudioLines, Mic, MicOff, Pause, Play, RefreshCw, SkipBack, SkipForward, Speaker, Volume1, Volume2, VolumeX } from "lucide-react"
import { Slider } from "radix-ui"
import { ActionBar } from "@tauri-desktop-kit/react-shell"
import {
  Button, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Switch,
} from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"
import { useDevices, usePlayback, type Device, type Track } from "./useSound"
import { Vista } from "./Vista"
import "./sound.css"

type Playback = ReturnType<typeof usePlayback>
type Devices = ReturnType<typeof useDevices>
type Frame = { bands: number[]; rms: number }
type Reading = ({ type: "frame" } & Frame) | { type: "stopped" } | { type: "failed"; error: unknown }

function Cover({ track }: { track?: Track | null }) {
  const [failed, setFailed] = useState(false)
  return (
    <div className="sound-cover" aria-hidden>
      {track?.cover && !failed
        ? <img src={track.cover} alt="" onError={() => setFailed(true)} />
        : <Vista />}
    </div>
  )
}

function NowPlaying({ source }: { source: Playback }) {
  const { t } = useMessages()
  const track = source.value
  const blocked = source.busy || !!source.readError
  const toggle = track?.playing ? t("暂停") : t("播放")
  const detail = track && [track.artist, track.album].filter(Boolean).join(" · ")
  return (
    <div aria-label={t("当前播放")} className="sound-player" aria-busy={source.busy}>
      <Cover key={track?.token} track={track} />
      <div className="sound-track">
        <strong id="track-title" title={track?.title}>
          {track ? track.title || t("未命名媒体") :
            source.readError ? t("播放信息不可用") : track === null ? t("暂无播放内容") : t("正在读取…")}
        </strong>
        {track
          ? <span id="track-detail" title={detail || undefined}>{detail || (track.playing ? t("正在播放") : t("未播放"))}</span>
          : !source.readError && track === null && <span>{t("在播放器中播放音乐或视频")}</span>}
      </div>
      {track && (
        <div role="group" aria-label={t("播放控制")} className="sound-transport">
          <Button id="sound-previous" variant="ghost" size="icon-sm" aria-label={t("上一首")} title={t("上一首")}
            disabled={blocked || !track.canPrevious} onClick={() => source.control("previous")}>
            <SkipBack aria-hidden />
          </Button>
          <Button id="sound-toggle" size="icon" aria-label={toggle} title={toggle}
            disabled={blocked || !(track.playing ? track.canPause : track.canPlay)}
            onClick={() => source.control(track.playing ? "pause" : "play")}>
            {track.playing ? <Pause aria-hidden /> : <Play aria-hidden />}
          </Button>
          <Button id="sound-next" variant="ghost" size="icon-sm" aria-label={t("下一首")} title={t("下一首")}
            disabled={blocked || !track.canNext} onClick={() => source.control("next")}>
            <SkipForward aria-hidden />
          </Button>
        </div>
      )}
    </div>
  )
}

function DevicePicker({ group, disabled }: { group: Devices["output"]; disabled: boolean }) {
  const { t } = useMessages()
  const { kind, current, devices, missing, select } = group
  const label = kind === "output" ? t("输出设备") : t("输入设备")
  const id = "sound-" + kind
  return (
    <div className="sound-field">
      <label className="setting-label" htmlFor={id}>
        {kind === "output" ? <Speaker aria-hidden /> : <Mic aria-hidden />}{label}
      </label>
      {devices.length > 0
        ? <Select value={current?.id ?? ""} onValueChange={select} disabled={disabled}>
            <SelectTrigger id={id} size="sm" title={current?.name}>
              <SelectValue placeholder={t("设备已断开，请重新选择")} />
            </SelectTrigger>
            <SelectContent className="sound-device-menu" position="popper" align="end">
              {devices.map((device, index) => (
                <SelectItem key={device.id} value={device.id}>
                  <span className="sound-device-name">{device.name || t("{device} {index}", { device: label, index: index + 1 })}</span>
                  {device.default && <span className="sound-default">{t("默认")}</span>}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        : <span className="sound-unavailable">{missing ? t("设备已断开") : t("未找到{device}", { device: label })}</span>}
    </div>
  )
}

function OutputLevel({ device, source }: { device: Device; source: Devices }) {
  const { t } = useMessages()
  const [draft, setDraft] = useState<number>()
  const volume = draft ?? device.volume
  const mute = device.muted ? t("取消静音") : t("静音")
  const disabled = source.busy || !!source.readError
  const Icon = device.muted ? VolumeX : volume && volume > 45 ? Volume2 : Volume1
  return (
    <div className="sound-level">
      <Button id="sound-mute" variant="ghost" size="icon-sm" aria-label={mute} title={mute}
        disabled={disabled || device.muted === null} aria-pressed={device.muted ?? undefined}
        onClick={() => source.adjust({ muted: !device.muted })}>
        <Icon aria-hidden />
      </Button>
      {volume === null ? <span>{t("无法读取音量")}</span> :
        <>
          <Slider.Root className="sound-slider" value={[volume]} min={0} max={100} step={1}
            disabled={disabled} onValueChange={values => setDraft(values[0])}
            onValueCommit={([level]) => { setDraft(undefined); source.adjust({ volume: level }) }}
            onPointerCancel={() => setDraft(undefined)} onBlur={() => setDraft(undefined)}>
            <Slider.Track><Slider.Range /></Slider.Track>
            <Slider.Thumb aria-label={t("输出设备音量")} aria-valuetext={volume + "%"} id="sound-volume" />
          </Slider.Root>
          <span className="sound-percent">{volume}%</span>
        </>}
    </div>
  )
}

function Spectrum({ device }: { device?: Device }) {
  const { t } = useMessages()
  const [enabled, setEnabled] = useState(false)
  const [frame, setFrame] = useState<Frame>()
  const [error, setError] = useState("")
  const id = device?.id
  useEffect(() => {
    if (!enabled || !id) return
    let active = true
    function fail(reason: unknown) {
      if (!active) return
      setError(describe(reason))
      setEnabled(false)
    }
    const frames = new Channel<Reading>(reading => {
      if (!active) return
      if (reading.type === "failed") fail(reading.error)
      else if (reading.type === "stopped") setEnabled(false)
      else setFrame(reading)
    })
    void invoke("start_spectrum", { id, frames }).catch(fail)
    return () => {
      active = false
      void invoke("stop_spectrum", { channel: frames.id }).catch(reason => setError(describe(reason)))
    }
  }, [enabled, id])

  return (
    <div className="sound-analysis">
      <div className="sound-spectrum-row">
        <label className="setting-label" htmlFor="sound-spectrum"><AudioLines aria-hidden />{t("实时频谱")}</label>
        {enabled && <span className="sound-db" id="sound-db">
          {!frame ? t("正在连接…") : frame.rms > 0.00001 ? (20 * Math.log10(frame.rms)).toFixed(1) + " dBFS" : t("暂无信号")}
        </span>}
        <Switch id="sound-spectrum" aria-label={t("实时频谱")} checked={enabled} disabled={!id}
          onCheckedChange={value => { setFrame(undefined); setError(""); setEnabled(value) }} />
      </div>
      {enabled && <div className="sound-chart">
        <svg viewBox="0 0 320 44" preserveAspectRatio="none" role="img" aria-label={t("输出频谱")}>
          {[1, 21, 43].map(y => <line key={y} x1="0" y1={y} x2="320" y2={y} />)}
          {frame?.bands.map((value, i) => {
            const height = 1 + 42 * value
            return <rect key={i} x={i * 10 + 1} y={44 - height} width="7" height={height} rx=".9" />
          })}
        </svg>
        <div aria-hidden><span>40 Hz</span><span>800 Hz</span><span>16 kHz</span></div>
      </div>}
      {error && <div className="sound-error" role="alert">{localize(t, error)}</div>}
    </div>
  )
}

function InputLevel({ device }: { device: Device }) {
  const { t } = useMessages()
  const Icon = device.muted ? MicOff : Mic
  return (
    <div className="sound-input-state">
      <Icon aria-hidden />
      {device.muted === null ? t("静音状态未知") : device.muted ? t("已静音") : t("未静音")}
      <span>{device.volume === null ? t("音量未知") : t("输入音量 {value}%", { value: device.volume })}</span>
    </div>
  )
}

export default function Sound() {
  const { t } = useMessages()
  const playback = usePlayback()
  const devices = useDevices()
  const { output, input, busy, readError } = devices
  const pending = (!devices.value && !readError) || (playback.value === undefined && !playback.readError)
  return (
    <section className="sound" aria-label={t("声音")}>
      <div className="sound-scroll">
        <NowPlaying source={playback} />
        {playback.error && <div className="sound-error" role="alert">{localize(t, playback.error)}</div>}
        {devices.value && <>
          <div className="sound-output">
            <DevicePicker group={output} disabled={busy || !!readError} />
            {output.current && <OutputLevel key={"volume:" + output.current.id} device={output.current} source={devices} />}
            <Spectrum key={"spectrum:" + (readError || output.current?.id)} device={readError ? undefined : output.current} />
          </div>
          <div className="sound-input">
            <DevicePicker group={input} disabled={busy || !!readError} />
            {input.current && <InputLevel device={input.current} />}
          </div>
        </>}
        {devices.error && <div className="sound-error" role="alert">{localize(t, devices.error)}</div>}
      </div>
      <ActionBar statusId="sound-status" status={pending ? t("正在读取…") : t("选择设备不会更改系统默认项")}>
        <Button id="sound-refresh" variant="ghost" size="sm" disabled={busy || playback.busy || pending}
          onClick={() => { devices.reload(); playback.reload() }}>
          <RefreshCw aria-hidden />{t("刷新")}
        </Button>
      </ActionBar>
    </section>
  )
}
