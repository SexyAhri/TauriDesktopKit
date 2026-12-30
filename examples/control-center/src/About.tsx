import { feedback as localize, useMessages } from "./language"
import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "@tauri-desktop-kit/react-ui"
import { describe } from "./errors"
import { Updates, type UpdateProps } from "./Updates"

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

const platforms: Record<string, string> = { windows: "Windows", macos: "macOS", linux: "Linux" }

export function About({ info, ...updates }: UpdateProps & { info: ReturnType<typeof useApplicationInfo> }) {
  const { t } = useMessages()
  const { data, error, load } = info
  return (
    <section id="about" tabIndex={0} aria-labelledby="nav-about">
      <div className="app-identity">
        <img src="/mark.svg" width={56} height={56} alt="" draggable={false} />
        <div>
          <h2 id="product-name">{data?.name || "Desktop Kit"}</h2>
          <span id="version">{data && "v" + data.version + (data.debug ? t(" · 开发版") : t(" · 正式版"))}</span>
        </div>
      </div>
      <Updates {...updates} />
      {data && <dl id="metadata">
        <div><dt>{t("应用标识")}</dt><dd>{data.identifier}</dd></div>
        <div><dt>{t("运行平台")}</dt><dd>{platforms[data.platform] ?? data.platform} · {data.arch}</dd></div>
        <div><dt>{t("Tauri 版本")}</dt><dd>{data.tauriVersion}</dd></div>
      </dl>}
      {error && <div id="info-problem" className="problem"><span role="alert">{localize(t, error)}</span>
        <Button variant="outline" size="sm" id="info-retry" onClick={load}>{t("重新读取")}</Button>
      </div>}
    </section>
  )
}
