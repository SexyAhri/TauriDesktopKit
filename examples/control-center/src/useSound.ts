import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { describe } from "./errors"

export type Device = {
  id: string
  name: string
  kind: "output" | "input"
  default: boolean
  volume: number | null
  muted: boolean | null
}

export type Track = {
  token: string
  title: string
  artist: string
  album: string
  cover: string | null
  playing: boolean
  canPlay: boolean
  canPause: boolean
  canPrevious: boolean
  canNext: boolean
}

type Change = { volume: number } | { muted: boolean }
type Action = "previous" | "play" | "pause" | "next"

async function readTrack(previous?: Track | null) {
  const next = await invoke<Track | null>("current_media", { previous: previous?.token })
  if (next && previous?.token === next.token) next.cover = previous.cover
  return next
}
const readDevices = () => invoke<Device[]>("audio_devices")

// 命令开始时作废之前的读取，完成后总是向系统重新取值。
function useSnapshot<T>(read: (previous?: T) => Promise<T>, interval: number) {
  const [value, setValue] = useState<T>()
  const [readError, setReadError] = useState("")
  const [writeError, setWriteError] = useState("")
  const [busy, setBusy] = useState(false)
  const [version, setVersion] = useState(0)
  const previous = useRef<T | undefined>(undefined)
  const generation = useRef(0)

  useEffect(() => {
    if (busy) return
    let timer: number
    async function refresh() {
      clearTimeout(timer)
      const current = ++generation.current
      if (document.hidden) return
      try {
        const next = await read(previous.current)
        if (current !== generation.current) return
        previous.current = next
        setValue(next)
        setReadError("")
      } catch (reason) {
        if (current !== generation.current) return
        setReadError(describe(reason))
      }
      timer = window.setTimeout(refresh, interval)
    }
    void refresh()
    document.addEventListener("visibilitychange", refresh)
    return () => {
      document.removeEventListener("visibilitychange", refresh)
      clearTimeout(timer)
      generation.current++
    }
  }, [read, interval, version, busy])

  function reload() {
    setWriteError("")
    setVersion(n => n + 1)
  }

  async function write(command: string, params: Record<string, unknown>) {
    if (busy || readError) return
    generation.current++
    setBusy(true)
    setWriteError("")
    try {
      await invoke(command, params)
    } catch (reason) {
      setWriteError(describe(reason))
    } finally {
      setBusy(false)
      setVersion(n => n + 1)
    }
  }
  return { value, readError, error: readError || writeError, busy, reload, write }
}

export function usePlayback() {
  const source = useSnapshot(readTrack, 1200)
  function control(action: Action) {
    if (source.value) void source.write("control_media", { token: source.value.token, action })
  }
  return { ...source, control }
}

export function useDevices() {
  const source = useSnapshot(readDevices, 2600)
  const [selection, setSelection] = useState({ input: "", output: "" })

  function list(kind: Device["kind"]) {
    const devices = source.value?.filter(device => device.kind === kind) ?? []
    const selected = selection[kind]
    const current = selected ? devices.find(device => device.id === selected) :
      devices.find(device => device.default) ?? devices[0]
    return {
      kind, devices, current,
      missing: !!selected && !current,
      select: (id: string) => setSelection(previous => ({ ...previous, [kind]: id })),
    }
  }
  const output = list("output")
  function adjust(change: Change) {
    if (output.current) void source.write("adjust_output", { id: output.current.id, change })
  }
  return { ...source, adjust, output, input: list("input") }
}
