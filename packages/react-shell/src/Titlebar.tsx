import type { ReactNode } from "react";
import {
  useWindowControls,
  type WindowControlsOptions,
} from "@tauri-desktop-kit/react-window";
import { Button } from "@tauri-desktop-kit/react-ui";
import { Copy, Minus, Pin, Square, X } from "lucide-react";

const defaultLabels = {
  pin: "置顶",
  unpin: "取消置顶",
  minimize: "最小化",
  maximize: "最大化",
  restore: "还原",
  close: "关闭",
  failed: "窗口操作失败，请重试。",
};

export interface TitlebarProps extends WindowControlsOptions {
  title: ReactNode;
  icon?: ReactNode;
  children?: ReactNode;
  labels?: Partial<typeof defaultLabels>;
}

export function Titlebar({
  title,
  icon,
  children,
  labels,
  ...options
}: TitlebarProps) {
  const {
    maximized,
    pinned,
    pinning,
    failed,
    minimize,
    toggleMaximize,
    close,
    togglePin,
  } = useWindowControls(options);
  const text = { ...defaultLabels, ...labels };
  const maximizeTitle = maximized ? text.restore : text.maximize;
  return (
    <>
      <header className="titlebar kit-titlebar" data-tauri-drag-region="deep">
        {children}
        {icon && (
          <span className="kit-title-icon" aria-hidden="true">
            {icon}
          </span>
        )}
        <strong>{title}</strong>
        {options.pinnable && (
          <Button
            type="button"
            variant="ghost"
            className="kit-window-button"
            id="pin"
            aria-label={text.pin}
            aria-pressed={pinned}
            aria-busy={pinning}
            aria-disabled={pinning}
            title={pinned ? text.unpin : text.pin}
            onClick={togglePin}
          >
            <Pin aria-hidden fill={pinned ? "currentColor" : "none"} />
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          className="kit-window-button"
          id="minimize"
          aria-label={text.minimize}
          title={text.minimize}
          onClick={minimize}
        >
          <Minus />
        </Button>
        <Button
          type="button"
          variant="ghost"
          className="kit-window-button"
          id="maximize"
          aria-label={maximizeTitle}
          title={maximizeTitle}
          onClick={toggleMaximize}
        >
          {maximized ? <Copy /> : <Square />}
        </Button>
        <Button
          type="button"
          variant="ghost"
          className="kit-window-button"
          id="close"
          aria-label={text.close}
          title={text.close}
          onClick={close}
        >
          <X />
        </Button>
      </header>
      {failed && (
        <div className="kit-window-error" id="window-error" role="alert">
          {text.failed}
        </div>
      )}
    </>
  );
}
