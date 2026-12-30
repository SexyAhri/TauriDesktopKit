import { lazy, startTransition, Suspense, useState } from "react"
import { AudioLines, Download, FilePenLine, Info, Logs as LogIcon, PanelsTopLeft, Settings2 } from "lucide-react"
import { DesktopShell } from "@tauri-desktop-kit/react-shell"
import { ConfirmDialog } from "@tauri-desktop-kit/react-ui"
import { invoke } from "@tauri-apps/api/core"
import { feedback, Messages, useLanguage, useTrayLanguage } from "./language"
import { describe } from "./errors"
import { Titlebar } from "./Titlebar"
import { Preferences, usePreferences } from "./Preferences"
import { useApplicationInfo } from "./useApplicationInfo"

const About = lazy(() => import("./About").then(page => ({ default: page.About })))
const Logs = lazy(() => import("./Logs").then(page => ({ default: page.Logs })))
const TextTools = lazy(() => import("./TextTools").then(page => ({ default: page.TextTools })))
const Downloads = lazy(() => import("./Downloads").then(page => ({ default: page.Downloads })))
const Overlay = lazy(() => import("./Overlay").then(page => ({ default: page.Overlay })))
const Sound = lazy(() => import("./Sound"))

export function App() {
  const [tab, setTab] = useState<"general" | "logs" | "text" | "downloads" | "overlay" | "sound" | "about">("general")
  const [installing, setInstalling] = useState(false)
  const [unsavedText, setUnsavedText] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [exitError, setExitError] = useState("")
  const prefs = usePreferences(requestExit)
  const info = useApplicationInfo()
  const messages = useLanguage(prefs.value.language)
  useTrayLanguage(prefs.saved?.language, prefs.setError)
  const { t } = messages

  function exit() {
    void invoke("confirm_exit").catch(reason => {
      setConfirming(true)
      setExitError(describe(reason))
    })
  }

  function requestExit() {
    if (installing || prefs.phase === "saving") return
    if (!prefs.dirty && !unsavedText) return exit()
    setExitError("")
    setConfirming(true)
    void invoke("reveal_editor").catch(reason => setExitError(describe(reason)))
  }

  function openPreferences() {
    setTab("general")
    requestAnimationFrame(() => {
      const target = document.querySelector<HTMLElement>("#save:enabled") ?? document.getElementById("panel-general")
      target?.focus()
    })
  }

  return (
    <Messages.Provider value={messages}>
      <Suspense fallback={<div className="kit-loading" role="status">{t("正在读取…")}</div>}>
        <DesktopShell value={tab} onValueChange={id => startTransition(() => setTab(id))} navigationLabel={t("设置分类")}
          sidebarLabels={{ show: t("显示侧边栏"), hide: t("隐藏侧边栏") }}
          renderTitlebar={toggle => <Titlebar>{toggle}</Titlebar>}
          pages={[
            {
              id: "general", label: t("常规"), icon: <Settings2 aria-hidden />, keepMounted: true,
              content: <Preferences prefs={prefs} windows={info.data?.platform === "windows"} installing={installing} />,
            },
            {
              id: "logs", label: t("运行记录"), icon: <LogIcon aria-hidden />, keepMounted: true,
              content: tab === "logs" ? <Logs canOpenWindow /> : null,
            },
            ...(info.data?.platform === "windows" ? [{
              id: "text" as const, label: t("文本"), icon: <FilePenLine aria-hidden />, keepMounted: true, mountOnEnter: true,
              content: <TextTools active={tab === "text"} installing={installing} onDirty={setUnsavedText} />,
            }, {
              id: "downloads" as const, label: t("下载"), icon: <Download aria-hidden />, keepMounted: true, mountOnEnter: true,
              content: <Downloads active={tab === "downloads"} installing={installing} />,
            }, {
              id: "overlay" as const, label: t("浮窗"), icon: <PanelsTopLeft aria-hidden />, keepMounted: true, mountOnEnter: true,
              content: <Overlay active={tab === "overlay"} installing={installing} />,
            }, {
              id: "sound" as const, label: t("声音"), icon: <AudioLines aria-hidden />, keepMounted: true,
              content: tab === "sound" ? <Sound /> : null,
            }] : []),
            {
              id: "about", label: t("关于"), icon: <Info aria-hidden />, position: "end", keepMounted: true, mountOnEnter: true,
              content: <About info={info} prefs={prefs} active={tab === "about"}
                onInstalling={setInstalling} openPreferences={openPreferences}
                unsavedText={unsavedText} openText={() => setTab("text")} />,
            },
          ]}
        />
      </Suspense>
      <ConfirmDialog open={confirming} title={t("确定退出？")} destructive
        description={t(unsavedText && prefs.dirty ? "未另存的文本和未保存的设置将被丢弃。"
          : unsavedText ? "未另存的文本将被丢弃。" : prefs.dirty ? "未保存的设置将被丢弃。" : "请重试退出。")}
        error={feedback(t, exitError)} cancelLabel={t("继续编辑")} confirmLabel={t("退出")}
        onCancel={() => setConfirming(false)} onConfirm={exit} />
    </Messages.Provider>
  )
}
