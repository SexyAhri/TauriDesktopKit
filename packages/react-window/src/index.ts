import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react"
import { Channel, isTauri } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"
import { getCurrentWindow } from "@tauri-apps/api/window"

/** Subscribe to the current webview window only. Disposal is synchronous
 * even when the native registration is still pending. Await ready for errors. */
export function listenToWindow<T>(event: string, receive: (payload: T) => void) {
  let disposed = false
  let stop: UnlistenFn | undefined
  const ready = listen<T>(event, ({ payload }) => {
    if (!disposed) receive(payload)
  }, { target: { kind: "WebviewWindow", label: getCurrentWindow().label } }).then(unlisten => {
    if (disposed) unlisten()
    else stop = unlisten
  })
  return {
    ready,
    dispose() {
      if (disposed) return
      disposed = true
      stop?.()
      stop = undefined
    },
  }
}

/** Create one channel per initialization. Rust drops the old channel on rebind.
 * The decision always uses the last committed draft, even after many edits. */
export function useExitRequests(onRequest: () => void) {
  const current = useRef(onRequest)
  useLayoutEffect(() => { current.current = onRequest }, [onRequest])
  return useCallback(() => new Channel<null>(() => current.current()), [])
}

export interface WindowControlsOptions {
  pinnable?: boolean
  /** 可由宿主在请求关闭时校验调用来源或保护未保存的工作。 */
  requestClose?: () => Promise<void>
  /** 可交给宿主命令验证目标窗口，避免向 WebView 授予通用置顶写权限。 */
  setPinned?: (enabled: boolean) => Promise<void>
}

/** 只操作当前窗口。关闭、唤起和布局持久化策略由宿主决定。 */
export function useWindowControls({ pinnable = false, requestClose, setPinned }: WindowControlsOptions = {}) {
  const [maximized, setMaximized] = useState(false)
  const [pinned, showPinned] = useState(false)
  const [pinning, setPinning] = useState(false)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    if (!isTauri()) return
    const current = getCurrentWindow()
    let active = true
    let timer: number | undefined
    let revision = 0
    async function refresh() {
      const request = ++revision
      try {
        const state = await current.isMaximized()
        if (active && request === revision) setMaximized(state)
      } catch {
        if (active) setFailed(true)
      }
    }
    function onResize() {
      window.clearTimeout(timer)
      timer = window.setTimeout(refresh, 80)
    }
    window.addEventListener("resize", onResize)
    void refresh()
    if (pinnable) {
      void current.isAlwaysOnTop().then(
        top => { if (active) showPinned(top) },
        () => { if (active) setFailed(true) },
      )
    }
    return () => {
      active = false
      window.clearTimeout(timer)
      window.removeEventListener("resize", onResize)
    }
  }, [pinnable])

  async function run(action: (current: ReturnType<typeof getCurrentWindow>) => Promise<void>) {
    try {
      setFailed(false)
      await action(getCurrentWindow())
    } catch {
      setFailed(true)
    }
  }

  return {
    maximized, pinned: pinnable && pinned, pinning, failed,
    minimize: () => run(current => current.minimize()),
    close: () => run(current => requestClose ? requestClose() : current.close()),
    toggleMaximize: () => run(async current => {
      await current.toggleMaximize()
      setMaximized(await current.isMaximized())
    }),
    togglePin: () => run(async current => {
      if (!pinnable || pinning) return
      setPinning(true)
      try {
        const enabled = !(await current.isAlwaysOnTop())
        if (setPinned) await setPinned(enabled)
        else await current.setAlwaysOnTop(enabled)
        showPinned(await current.isAlwaysOnTop())
      } finally {
        setPinning(false)
      }
    }),
  }
}
