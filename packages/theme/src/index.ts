export type Appearance = {
  theme: "light" | "dark" | "system"
  compact: boolean
  /** true always reduces motion. Omit or set false to follow the OS. */
  reduceMotion?: boolean
}

/** 只更新指定根元素。系统配色由 CSS 跟随，保存与跨窗口同步归宿主。 */
export function applyAppearance({ theme, compact, reduceMotion }: Appearance, root: HTMLElement = document.documentElement) {
  root.dataset.theme = theme
  root.classList.toggle("compact", compact)
  root.toggleAttribute("data-reduce-motion", !!reduceMotion)
}
