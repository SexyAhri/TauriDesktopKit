// Use check-performance.ps1 to build an optimized, isolated executable first.
import assert from "node:assert/strict"
import { existsSync } from "node:fs"
import { appendFile, writeFile } from "node:fs/promises"
import { join, resolve } from "node:path"
import { setTimeout as wait } from "node:timers/promises"
import { launch, ps, until } from "./windows.mjs"
import { idleCpu, processTree, waitForExit } from "./resources.mjs"

const folder = resolve(process.argv[2])
const profile = process.argv[3]
const [starts, cycles, minutes, rebuilds = 0] = process.argv.slice(4).map(Number)
assert.match(profile, /^kit-qa-[a-z0-9-]+$/)
assert([starts, cycles, minutes, rebuilds].every(Number.isSafeInteger))
assert(rebuilds >= 0 && rebuilds <= 100)
assert(starts >= 1 && starts <= 20 && cycles >= 2 && cycles <= 200 && minutes >= 0 && minutes <= 1440)
const exe = join(folder, "desktop-kit-demo.exe")
const id = rebuilds ? "dev.kit.qa.rebuild" : "dev.kit.qa.performance"
assert(!existsSync(join(folder, profile)) && !existsSync(join(folder, "webview-" + id)),
  "Choose a new profile and results directory for a fresh start")
const journal = join(folder, "samples.jsonl")
await writeFile(journal, "", { flag: "wx" })
const report = { starts: [], pages: {}, tabs: [], windows: [], snapshots: [], idle: [], exits: [] }
const round = x => Math.round(x * 10) / 10
const record = async (type, values) => {
  report[type].push(values)
  await appendFile(journal, JSON.stringify({ type, ...values }) + "\n")
}

async function resources(page) {
  return page.evaluate(() => {
    const assets = performance.getEntriesByType("resource")
      .filter(entry => new URL(entry.name).origin === location.origin)
      .map(entry => ({ file: new URL(entry.name).pathname, bytes: entry.decodedBodySize }))
    const size = suffix => assets.filter(asset => asset.file.endsWith(suffix)).reduce((n, a) => n + a.bytes, 0)
    return { assets, js: size(".js"), css: size(".css"), nodes: document.querySelectorAll("*").length }
  })
}

const ready = {
  logs: "#log-filter", text: "#scratch-text:enabled", downloads: "#download-repo:enabled",
  overlay: "#overlay-enabled:enabled", about: "#metadata", general: "#options:enabled",
}
async function switchTab(page, name) {
  // Measure from the DOM click to the next frame after a visible, usable control.
  const ms = await page.evaluate(async ([tab, selector]) => {
    const start = performance.now()
    const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
    document.getElementById("nav-" + tab).click()
    do {
      await frame()
      if (document.querySelector(selector)?.getClientRects().length) {
        await frame()
        return performance.now() - start
      }
    } while (performance.now() - start < 8000)
    throw Error("No usable panel " + tab)
  }, [name, ready[name]])
  return round(ms)
}

async function sample(qa, stage, pids) {
  const data = processTree(qa.child.pid)
  const at = performance.now()
  for (const p of data.processes) pids.set(p.pid, p)
  const values = { stage, at, views: qa.context.pages().length, ...data }
  await record("snapshots", values)
  const gpu = data.processes.filter(p => p.role === "gpu-process").reduce((sum, p) => sum + p.private, 0)
  console.log(stage, values.views, "views,", round(data.total.private / 1048576),
    "MiB private,", round(gpu / 1048576), "MiB GPU process,", data.host.handles, "host handles,", data.total.handles, "tree handles")
  return values
}

async function tray(qa) {
  const hwnd = qa.mainHandle()
  const visible = () => ps(`Add-Type -Name Win -Namespace QA -MemberDefinition '
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    public static extern bool IsWindowVisible(System.IntPtr hwnd);'
    [QA.Win]::IsWindowVisible([IntPtr]${hwnd})`) === "True"
  await qa.main.locator("#hide").click()
  await until("hidden in tray", () => !visible())
  await qa.main.evaluate(() => window.__TAURI__.core.invoke("reveal_editor"))
  await until("restored from tray", visible)
}

async function windows(qa, cycle, pids) {
  const { main } = qa
  const retained = qa.context.pages().filter(page => page !== main)
  await main.locator("#nav-logs").click()
  const start = performance.now()
  await main.locator("#open-log-window").click()
  const logs = await qa.find("logs")
  await logs.locator("#log-filter").waitFor()
  const logMs = round(performance.now() - start)
  await main.locator("#nav-overlay").click()
  const clockStart = performance.now()
  await main.locator("#overlay-enabled:enabled").click()
  const clock = await qa.find("clock")
  await clock.locator("#clock-face").waitFor()
  const clockMs = round(performance.now() - clockStart)
  await main.locator("#overlay-enabled[aria-checked=true]:enabled").waitFor()
  assert.equal(qa.context.pages().length, 3)
  if (retained.length === 2) {
    assert(retained.includes(logs) && retained.includes(clock), "Expected the same tool windows during rapid reuse")
  }
  if (cycle === 1) {
    report.pages.logs = await resources(logs)
    report.pages.clock = await resources(clock)
    await sample(qa, "three-windows", pids)
  }
  await main.locator("#overlay-enabled").click()
  await clock.locator("#root:empty").waitFor({ state: "attached" })
  await logs.locator("#close").click()
  await logs.locator("#root:empty").waitFor({ state: "attached" })
  await main.locator("#nav-general").click()
  await main.locator("#options:enabled").waitFor()
  await record("windows", { cycle, logMs, clockMs, reused: retained.length === 2 })
  assert.deepEqual(qa.issues, [])
}

async function idle(qa, pids, stage, ms) {
  const first = await sample(qa, stage + "-begin", pids)
  await wait(ms)
  const last = await sample(qa, stage + "-end", pids)
  await record("idle", { stage, duration: last.at - first.at, ...idleCpu(first, last) })
}

async function exercise(qa, pids) {
  const { main } = qa
  await idle(qa, pids, "startup-idle", 10000)
  const draft = "QA — 未另存的文本"
  for (let round = 1; round <= 5; round++) {
    const timing = {}
    for (const key of Object.keys(ready)) {
      timing[key] = await switchTab(main, key)
      if (key === "text") {
        const editor = main.locator("#scratch-text")
        if (round === 1) await editor.fill(draft)
        else assert.equal(await editor.inputValue(), draft)
      }
    }
    await record("tabs", { round, ...timing })
  }
  await tray(qa)
  for (let cycle = 1; cycle <= cycles; cycle++) {
    await windows(qa, cycle, pids)
    if (cycle === 1 || cycle % 4 === 0 || cycle === cycles) {
      await wait(1500)
      await sample(qa, "cycle-" + cycle, pids)
    }
  }
  await until("idle tools released", () => qa.context.pages().length === 1)
  await idle(qa, pids, "settled-idle", 10000)
  for (let minute = 1; minute <= minutes; minute++) {
    await idle(qa, pids, "minute-" + minute, 60000)
    if (minute % 5 === 0) await windows(qa, cycles + minute / 5, pids)
  }
  if (minutes) {
    await until("idle tools released", () => qa.context.pages().length === 1)
    await idle(qa, pids, "long-idle", 10000)
  }
  for (let n = 1; n <= rebuilds; n++) {
    await windows(qa, cycles + Math.floor(minutes / 5) + n, pids)
    assert(!report.windows.at(-1).reused)
    await until("expired tool windows " + n, () => qa.context.pages().length === 1)
    await wait(1500)
    await sample(qa, "rebuild-" + n, pids)
  }
  if (rebuilds) await idle(qa, pids, "rebuild-idle", 30000)
  await main.locator("#close").click()
  const dialog = main.getByRole("alertdialog")
  await dialog.waitFor()
  await main.keyboard.press("Escape")
  await dialog.waitFor({ state: "hidden" })
  await main.locator("#nav-text").click()
  assert.equal(await main.locator("#scratch-text").inputValue(), draft)
  await main.locator("#scratch-text").fill("")
  await main.locator("#nav-general").click()
  await main.locator("#options:enabled").waitFor()
}

for (let run = 1; run <= starts; run++) {
  const qa = await launch(exe, id, folder, profile)
  const pids = new Map()
  try {
    const { main } = qa
    await main.locator("#options:enabled").waitFor()
    await main.locator("#nav-text").waitFor()
    const rendered = await main.evaluate(async () => {
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      return { documentMs: performance.now(), firstPaint: performance.getEntriesByName("first-contentful-paint")[0]?.startTime }
    })
    const readyMs = round(performance.now() - qa.start)
    const app = await main.evaluate(() => window.__TAURI__.core.invoke("application_info"))
    assert.equal(app.identifier, id)
    assert.equal(app.debug, false)
    const stats = await resources(main)
    assert(stats.js > 0)
    await record("starts", { run, freshProfile: run === 1, readyMs, ...rendered, js: stats.js })
    console.log("start", run, readyMs, "ms,", stats.js, "bytes JS")
    if (run === 1) {
      report.version = app.version
      report.pages.main = stats
      if (await main.locator("#close-to-tray").isChecked()) {
        await main.locator("#close-to-tray").click()
        await main.locator("#save").click()
        await main.locator("#options:enabled").waitFor()
        await main.locator("#save:disabled").waitFor()
      }
    }
    assert(!await main.locator("#close-to-tray").isChecked())
    if (run === starts) await exercise(qa, pids)
    else await sample(qa, "exit-" + run, pids)
    await main.locator("#close").click().catch(e => { if (!main.isClosed()) throw e })
    await qa.exited()
    await waitForExit(pids.values())
    assert.deepEqual(qa.issues, [])
    await record("exits", { run, observedProcessesReleased: pids.size })
  } finally {
    await qa.dispose()
  }
}
await writeFile(join(folder, "performance.json"), JSON.stringify(report, null, 2) + "\n", { flag: "wx" })
console.log("All initializations, page and window cycles, draft checks and exit checks passed.")
