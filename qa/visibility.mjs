// Playwright enables focus emulation for its pages. Use a plain CDP session
// to observe the real WebView2 visibility lifecycle without that override.
import assert from "node:assert/strict"
import { once } from "node:events"
import { resolve } from "node:path"
import { openHost, until } from "./windows.mjs"

const exe = resolve(process.env.CARGO_TARGET_DIR || "target", "debug/desktop-kit-demo.exe")
const [work, profile] = process.argv.slice(2)
assert.match(profile, /^kit-qa-[a-z0-9-]+$/)
const { ws, child, alive, exited } = await openHost(exe, "dev.kit.qa.center", work, profile)
const socket = new WebSocket(ws)
let id = 0
const attached = new Map()
try {
  await once(socket, "open", { signal: AbortSignal.timeout(8000) })
  async function request(method, params = {}, sessionId) {
    const number = ++id
    const timeout = AbortSignal.timeout(5000)
    socket.send(JSON.stringify({ id: number, method, params, sessionId }))
    // Calls are serialized so an unrelated target event can simply be skipped.
    for (;;) {
      const [event] = await once(socket, "message", { signal: timeout })
      const response = JSON.parse(event.data)
      if (response.id !== number) continue
      assert(!response.error, response.error?.message)
      return response.result
    }
  }
  async function read(session, expression) {
    const value = await request("Runtime.evaluate", { expression, returnByValue: true }, session)
    assert(!value.exceptionDetails, value.exceptionDetails?.text)
    return value.result.value
  }
  const find = name => until(name, async () => {
    const { targetInfos } = await request("Target.getTargets")
    for (const { targetId, type } of targetInfos) {
      if (type !== "page") continue
      if (!attached.has(targetId)) {
        const { sessionId } = await request("Target.attachToTarget", { targetId, flatten: true })
        attached.set(targetId, sessionId)
      }
      const session = attached.get(targetId)
      if (await read(session, "window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label") === name) return session
    }
  })
  const main = await find("main")
  const click = (selector, session = main) => until(selector, () => read(session,
    "(() => { const node = document.querySelector(" + JSON.stringify(selector) + "); " +
    "if (!node || node.disabled || !node.getClientRects().length) return false; node.click(); return true })()"))
  const open = async () => {
    await click("#nav-logs")
    await click("#open-log-window")
    await click("#nav-overlay")
    await click("#overlay-enabled[aria-checked=false]")
  }
  await open()
  const logs = await find("logs")
  const clock = await find("clock")
  const check = async hidden => {
    for (const [session, selector] of [[logs, "#log-filter"], [clock, "#clock-face"]]) {
      const state = hidden ? "#root:empty" : selector
      await until(selector + " hidden=" + hidden, () => read(session,
        "document.hidden === " + hidden + " && !!document.querySelector(" + JSON.stringify(state) + ")"), 4000)
    }
    assert.equal(await read(clock, "document.hasFocus()"), false)
  }
  await check(false)
  await click("#overlay-enabled[aria-checked=true]")
  await click("#close", logs)
  await check(true)
  await open()
  await check(false)
  await click("#close", logs)
  await click("#overlay-enabled[aria-checked=true]")
  await check(true)
  await click("#close")
  await exited()
  console.log("Native WebView2 visibility, non-activating clock, rapid wake and exit passed")
} finally {
  socket.close()
  if (alive()) child.kill()
}
