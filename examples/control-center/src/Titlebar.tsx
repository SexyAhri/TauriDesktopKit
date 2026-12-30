import "./index.css"
import "./app.css"
import type { ReactNode } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Titlebar as WindowTitlebar } from "@tauri-desktop-kit/react-shell"
import { useMessages } from "./language"

type TitlebarProps = { title?: string; pinnable?: boolean; children?: ReactNode }

export function Titlebar({ title, pinnable = false, children }: TitlebarProps) {
  const { t } = useMessages()
  return (
    <WindowTitlebar
      icon={<img src="/mark.svg" width={20} height={20} alt="" draggable={false} />}
      title={title ?? <span className="wordmark">Desktop <i>Kit</i></span>}
      pinnable={pinnable}
      labels={{ pin: t("置顶"), unpin: t("取消置顶"), minimize: t("最小化"), maximize: t("最大化"),
        restore: t("还原"), close: t("关闭"), failed: t("窗口操作失败，请重试。") }}
      requestClose={() => invoke("close_current_window")}
      setPinned={enabled => invoke("set_log_pin", { enabled })}>
      {children}
    </WindowTitlebar>
  )
}
