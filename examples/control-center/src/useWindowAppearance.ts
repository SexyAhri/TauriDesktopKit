import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { listenToWindow } from "@tauri-desktop-kit/react-window"
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"
import { describe } from "./errors"
import { useLanguage, type Language } from "./language"
import { useMaterial, type Material } from "./useMaterial"

type Saved = Appearance & { language: Language; material: Material }

export function useWindowAppearance(target: "logs" | "clock") {
  const [error, setError] = useState("")
  const [attempt, setAttempt] = useState(0)
  const [language, setLanguage] = useState<Language>("system")
  const messages = useLanguage(language)
  const [background, setBackground] = useState<Saved>()
  useMaterial(background?.material, background?.theme)

  useEffect(() => {
    let active = true
    let changed = false
    function apply(value: Saved) {
      setLanguage(value.language)
      if (target === "logs") {
        applyAppearance(value)
        setBackground(value)
      }
    }
    // Subscribe first. A delayed read may never overwrite a newer event.
    const subscription = listenToWindow<Saved>("appearance-changed", value => {
      changed = true
      apply(value)
      setError("")
    })
    async function connect() {
      await subscription.ready.catch(reason => {
        if (active) setError(describe(reason))
      })
      if (!active) return
      const saved = await invoke<Saved>("window_appearance")
      if (active && !changed) apply(saved)
    }
    void connect().catch(reason => {
      if (active && !changed) setError(describe(reason))
    })
    return () => {
      active = false
      subscription.dispose()
    }
  }, [attempt, target])

  return { messages, error, retry() { setError(""); setAttempt(n => n + 1) } }
}
