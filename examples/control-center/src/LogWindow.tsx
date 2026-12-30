import { Button } from "@tauri-desktop-kit/react-ui"
import { feedback, Messages } from "./language"
import { Logs } from "./Logs"
import { Titlebar } from "./Titlebar"
import { useWindowAppearance } from "./useWindowAppearance"

export function LogWindow() {
  const { messages, error, retry } = useWindowAppearance("logs")
  const { t } = messages
  return (
    <Messages.Provider value={messages}>
      <Titlebar title={t("运行记录")} pinnable />
      {error && (
        <div id="appearance-error" className="problem px-(--side)">
          <span role="alert">{t("外观同步失败。")}{feedback(t, error)}</span>
          <Button variant="outline" size="sm" onClick={retry}>{t("重试")}</Button>
        </div>
      )}
      <Logs />
    </Messages.Provider>
  )
}
