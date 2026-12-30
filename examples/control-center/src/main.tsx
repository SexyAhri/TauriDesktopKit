import { createRoot } from "react-dom/client"
import { isTauri } from "@tauri-apps/api/core"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { ToolWindow } from "./ToolWindow"

const label = isTauri() ? getCurrentWindow().label : "main"
const root = createRoot(document.getElementById("root")!)

if (label === "clock") {
  const { ClockWindow } = await import("./ClockFace")
  root.render(<ToolWindow><ClockWindow /></ToolWindow>)
} else if (label === "logs") {
  const { LogWindow } = await import("./LogWindow")
  root.render(<ToolWindow><LogWindow /></ToolWindow>)
} else {
  const { App } = await import("./App")
  root.render(<App />)
}
