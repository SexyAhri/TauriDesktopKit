import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"
import { Button } from "@tauri-desktop-kit/react-ui"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { describe } from "./errors"
import { Logs } from "./Logs"
import { Titlebar } from "./Titlebar"

export function LogWindow() {
  const [error, setError] = useState("")
  const [attempt, setAttempt] = useState(0)

  useEffect(() => {
    let active = true
    let changed = false
    let stop: UnlistenFn | undefined

    // 先订阅保存事件。读取期间若收到了更新，旧的读取结果不能覆盖它。
    async function connect() {
      try {
        stop = await listen<Appearance>("appearance-changed", ({ payload }) => {
          if (!active) return
          changed = true
          applyAppearance(payload)
          setError("")
        }, { target: "logs" })
      } catch (reason) {
        if (active) setError(describe(reason))
      }
      if (!active) return stop?.()
      const saved = await invoke<Appearance>("window_appearance")
      if (active && !changed) applyAppearance(saved)
    }

    void connect().catch((reason: unknown) => {
      if (active && !changed) setError(describe(reason))
    })
    return () => {
      active = false
      stop?.()
    }
  }, [attempt])

  return (
    <>
      <Titlebar title="运行记录" pinnable />
      {error && (
        <div id="appearance-error" className="problem px-(--side)">
          <span role="alert">外观同步失败。{error}</span>
          <Button variant="outline" size="sm" onClick={() => {
            setError("")
            setAttempt(n => n + 1)
          }}>重试</Button>
        </div>
      )}
      <Logs />
    </>
  )
}
