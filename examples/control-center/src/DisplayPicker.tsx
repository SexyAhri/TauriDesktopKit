import { useEffect, useState } from "react"
import { MonitorUp } from "lucide-react"
import { invoke } from "@tauri-apps/api/core"
import { listenToWindow } from "@tauri-desktop-kit/react-window"
import { Button, Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@tauri-desktop-kit/react-ui"
import { useMessages } from "./language"

type Display = { id: string; current: boolean; width: number; height: number }

export function DisplayPicker({ disabled }: { disabled: boolean }) {
  const { t } = useMessages()
  const [displays, setDisplays] = useState<Display[]>([])
  const [moving, setMoving] = useState(false)
  const [refresh, setRefresh] = useState(0)
  const [error, setError] = useState(false)
  useEffect(() => {
    let sequence = 0
    let timer: number
    const read = () => {
      const n = ++sequence
      void invoke<Display[]>("list_displays").then(value => {
        if (n === sequence) setDisplays(value)
      }).catch(() => { if (n === sequence) setError(true) })
    }
    const schedule = () => {
      clearTimeout(timer)
      timer = window.setTimeout(read, 180)
    }
    read()
    const move = listenToWindow("tauri://move", schedule)
    void move.ready.catch(() => { /* Focus and resize also refresh the list. */ })
    window.addEventListener("focus", schedule)
    window.addEventListener("resize", schedule)
    return () => {
      sequence++
      clearTimeout(timer)
      move.dispose()
      window.removeEventListener("focus", schedule)
      window.removeEventListener("resize", schedule)
    }
  }, [refresh])

  async function move(id: string) {
    if (!id || moving) return
    setMoving(true)
    setError(false)
    try {
      await invoke("move_to_display", { id })
    } catch {
      setError(true)
    } finally {
      setMoving(false)
      setRefresh(n => n + 1)
    }
  }
  if (displays.length < 2 && !error) return null
  return <>
    {displays.length > 1 && <div className="setting-row">
      <label htmlFor="display" className="setting-label"><MonitorUp aria-hidden />{t("移至显示器")}</label>
      <Select value={displays.find(item => item.current)?.id ?? ""} disabled={disabled || moving} onValueChange={move}>
        <SelectTrigger id="display" size="sm"><SelectValue placeholder={t("选择显示器")} /></SelectTrigger>
        <SelectContent position="popper">
          {displays.map(({ id, width, height }, index) =>
            <SelectItem key={id} value={id}>{index + 1} · {width} × {height}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>}
    {error && <div className="problem">
      <span role="alert">{t("显示器状态已变化，请重新选择。")}</span>
      <Button type="button" size="sm" variant="outline" disabled={disabled || moving}
        onClick={() => { setError(false); setRefresh(n => n + 1) }}>{t("重新读取")}</Button>
    </div>}
  </>
}
