import { createRoot } from "react-dom/client"
import { isTauri } from "@tauri-apps/api/core"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { App } from "./App"
import { LogWindow } from "./LogWindow"
import { ClockWindow } from "./Overlay"
import { ToolWindow } from "./ToolWindow"
import "./index.css"
import "./app.css"

const label = isTauri() ? getCurrentWindow().label : "main"
createRoot(document.getElementById("root")!).render(
  label === "main" ? <App /> :
    <ToolWindow>{label === "clock" ? <ClockWindow /> : <LogWindow />}</ToolWindow>,
)
