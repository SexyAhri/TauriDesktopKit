import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { describe } from "./errors"
import { useLanguage, type Language } from "./language"

type Saved = Appearance & { language: Language }

export function useWindowAppearance(target: "logs" | "clock") {
  const [error, setError] = useState("")
  const [attempt, setAttempt] = useState(0)
  const [language, setLanguage] = useState<Language>("system")
  const messages = useLanguage(language)

  useEffect(() => {
    let active = true
    let changed = false
    let stop: UnlistenFn | undefined
    function apply(value: Saved) {
      setLanguage(value.language)
      if (target === "logs") applyAppearance(value)
    }
    // Subscribe first. A delayed read may never overwrite a newer event.
    async function connect() {
      try {
        stop = await listen<Saved>("appearance-changed", ({ payload }) => {
          if (!active) return
          changed = true
          apply(payload)
          setError("")
        }, { target })
      } catch (reason) {
        if (active) setError(describe(reason))
      }
      if (!active) return stop?.()
      const saved = await invoke<Saved>("window_appearance")
      if (active && !changed) apply(saved)
    }
    void connect().catch(reason => {
      if (active && !changed) setError(describe(reason))
    })
    return () => {
      active = false
      stop?.()
    }
  }, [attempt, target])

  return { messages, error, retry() { setError(""); setAttempt(n => n + 1) } }
}
