import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { describe } from "./errors"

type AppInfo = {
  name: string
  version: string
  identifier: string
  platform: string
  arch: string
  tauriVersion: string
  debug: boolean
}

export function useApplicationInfo() {
  const [data, setData] = useState<AppInfo>()
  const [error, setError] = useState("")

  async function load() {
    setError("")
    try {
      setData(await invoke<AppInfo>("application_info"))
    } catch (reason) {
      setError(describe(reason))
    }
  }
  useEffect(() => { void load() }, [])
  return { data, error, load }
}
