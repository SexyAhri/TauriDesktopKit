import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import type { Appearance } from "@tauri-desktop-kit/theme"

export const materials = { solid: "实色", mica: "云母", acrylic: "亚克力" }
export type Material = keyof typeof materials
const reasons = {
  unsupported: "此系统不支持所选背景，已使用实色。",
  highContrast: "高对比度模式下使用实色。",
  transparencyDisabled: "系统透明效果已关闭，已使用实色。",
  unavailable: "无法应用系统背景，已使用实色。",
}
type Applied = { material: Material; fallback: keyof typeof reasons | null }

export function useMaterial(material?: Material, theme?: Appearance["theme"]) {
  const [notice, setNotice] = useState("")
  useEffect(() => {
    if (!material || !theme) return
    let sequence = 0
    const system = matchMedia("(prefers-color-scheme: dark)")
    const contrast = matchMedia("(forced-colors: active)")
    const root = document.documentElement
    const apply = () => {
      const id = ++sequence
      const dark = theme === "dark" || (theme === "system" && system.matches)
      if (material === "solid" || contrast.matches) delete root.dataset.material
      void invoke<Applied>("apply_material", { material, dark }).then(result => {
        if (id !== sequence) return
        if (result.material === "solid" || contrast.matches) delete root.dataset.material
        else root.dataset.material = result.material
        setNotice(result.fallback ? reasons[result.fallback] : "")
      }).catch(() => {
        if (id !== sequence) return
        delete root.dataset.material
        setNotice(material === "solid" ? "" : reasons.unavailable)
      })
    }
    apply()
    if (material !== "solid") {
      window.addEventListener("focus", apply)
      system.addEventListener("change", apply)
      contrast.addEventListener("change", apply)
    }
    return () => {
      sequence++
      window.removeEventListener("focus", apply)
      system.removeEventListener("change", apply)
      contrast.removeEventListener("change", apply)
    }
  }, [material, theme])
  return notice
}
