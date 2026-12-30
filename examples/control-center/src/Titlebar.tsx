import type { ReactNode } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Titlebar as WindowTitlebar } from "@tauri-desktop-kit/react-shell"

type TitlebarProps = { title?: string; pinnable?: boolean; children?: ReactNode }

export function Titlebar({ title, pinnable = false, children }: TitlebarProps) {
  return (
    <WindowTitlebar
      icon={<img src="/mark.svg" width={20} height={20} alt="" draggable={false} />}
      title={title ?? <span className="wordmark">Desktop <i>Kit</i></span>}
      pinnable={pinnable}
      requestClose={() => invoke("close_current_window")}
      setPinned={enabled => invoke("set_log_pin", { enabled })}>
      {children}
    </WindowTitlebar>
  )
}
