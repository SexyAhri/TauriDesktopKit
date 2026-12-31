import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react"
import { Button, Tabs, TabsContent, TabsList, TabsTrigger } from "@tauri-desktop-kit/react-ui"
import { PanelLeft } from "lucide-react"
import { Tooltip } from "radix-ui"

export interface ShellPage<Key extends string = string> {
  id: Key
  label: string
  icon?: ReactNode
  content: ReactNode
  keepMounted?: boolean
  /** With keepMounted, wait for the first visit before mounting the content. */
  mountOnEnter?: boolean
  position?: "end"
}

export interface DesktopShellProps<Key extends string = string> {
  value: Key
  onValueChange: (value: Key) => void
  pages: readonly ShellPage<Key>[]
  navigationLabel: string
  renderTitlebar: (toggle: ReactNode) => ReactNode
  sidebarLabels?: { show: string; hide: string }
  sidebarShortcut?: boolean
  defaultSidebarOpen?: boolean
}

const narrowQuery = "(max-width: 560px)"
function subscribe(change: () => void) {
  const narrow = window.matchMedia(narrowQuery)
  narrow.addEventListener("change", change)
  return () => narrow.removeEventListener("change", change)
}
const isNarrow = () => window.matchMedia(narrowQuery).matches

function OnFirstVisit({ active, children }: { active: boolean; children: ReactNode }) {
  const [visited, setVisited] = useState(active)
  useEffect(() => { if (active) setVisited(true) }, [active])
  return active || visited ? children : null
}

export function DesktopShell<Key extends string>({
  value, onValueChange, pages, navigationLabel, renderTitlebar,
  sidebarLabels = { show: "显示侧边栏", hide: "隐藏侧边栏" },
  sidebarShortcut = true, defaultSidebarOpen = true,
}: DesktopShellProps<Key>) {
  const horizontal = useSyncExternalStore(subscribe, isNarrow)
  const [open, setOpen] = useState(defaultSidebarOpen)
  const collapsed = !horizontal && !open
  const nav = useRef<HTMLDivElement>(null)
  const toggle = useRef<HTMLButtonElement>(null)
  const action = open ? sidebarLabels.hide : sidebarLabels.show

  useEffect(() => {
    if (horizontal || !sidebarShortcut) return
    function onShortcut(event: KeyboardEvent) {
      if (event.defaultPrevented || event.isComposing || event.altKey || event.metaKey ||
        !event.ctrlKey || !event.shiftKey || event.code !== "KeyS") return
      event.preventDefault()
      if (event.repeat) return
      if (nav.current?.contains(document.activeElement)) toggle.current?.focus()
      setOpen(previous => !previous)
    }
    window.addEventListener("keydown", onShortcut)
    return () => window.removeEventListener("keydown", onShortcut)
  }, [horizontal, sidebarShortcut])

  const button = !horizontal && (
    <Tooltip.Provider delayDuration={350}>
      <Tooltip.Root>
        <Tooltip.Trigger asChild>
          <Button ref={toggle} id="toggle-sidebar" className="kit-toggle" variant="ghost" size="icon-sm" type="button"
            aria-label={action} aria-controls="kit-nav" aria-expanded={open}
            aria-keyshortcuts={sidebarShortcut ? "Control+Shift+S" : undefined}
            data-tauri-drag-region="false" onClick={() => setOpen(previous => !previous)}>
            <PanelLeft aria-hidden="true" />
          </Button>
        </Tooltip.Trigger>
        <Tooltip.Portal>
          <Tooltip.Content className="sidebar-hint kit-sidebar-hint" align="start" side="bottom" sideOffset={6} collisionPadding={8}>
            {action}{sidebarShortcut && <kbd>Ctrl+Shift+S</kbd>}
          </Tooltip.Content>
        </Tooltip.Portal>
      </Tooltip.Root>
    </Tooltip.Provider>
  )

  return (
    <div className="kit-shell">
      {renderTitlebar(button)}
      <Tabs className="kit-tabs" value={value} onValueChange={id => onValueChange(id as Key)}
        orientation={horizontal ? "horizontal" : "vertical"}>
        <div className="kit-sidebar" data-collapsed={collapsed || undefined}>
          <TabsList ref={nav} id="kit-nav" className="kit-nav" aria-label={navigationLabel} inert={collapsed}>
            {pages.map(({ id, label, icon, position }) => (
              <TabsTrigger key={id} id={"nav-" + id} value={id} aria-controls={"panel-" + id}
                data-position={position} aria-label={label} title={label}>
                {icon}<span>{label}</span>
              </TabsTrigger>
            ))}
          </TabsList>
        </div>
        {pages.map(({ id, keepMounted, mountOnEnter, content }) => (
          <TabsContent key={id} forceMount={keepMounted || undefined} hidden={value !== id} value={id}
            id={"panel-" + id} aria-labelledby={"nav-" + id} className="kit-panel">
            {keepMounted && mountOnEnter
              ? <OnFirstVisit active={value === id}>{content}</OnFirstVisit>
              : content}
          </TabsContent>
        ))}
      </Tabs>
    </div>
  )
}
