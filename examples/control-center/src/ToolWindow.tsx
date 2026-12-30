import { useEffect, useState, type ReactNode } from "react"
import { invoke } from "@tauri-apps/api/core"
import { listenToWindow } from "@tauri-desktop-kit/react-window"

// The native close action hides this tool briefly. Unmount its timers, log
// data, appearance subscriptions and local controls until the host reopens it.
export function ToolWindow({ children }: { children: ReactNode }) {
  const [active, setActive] = useState(true)
  useEffect(() => {
    let changed = false
    const subscription = listenToWindow<boolean>("tool-activity", next => {
      changed = true
      setActive(next)
    })
    // An early close may have happened before the listener was registered.
    void subscription.ready.then(() => invoke<boolean>("tool_active")).then(next => {
      if (!changed) setActive(next)
    }).catch(() => { /* Window destruction may interrupt either request. */ })
    return () => {
      changed = true
      subscription.dispose()
    }
  }, [])
  return active ? children : null
}
