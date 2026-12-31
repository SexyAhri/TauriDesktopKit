// The build script supplies a unique, isolated app folder beside this executable.
import { createServer } from "node:http"
import { once } from "node:events"
import { existsSync } from "node:fs"
import assert from "node:assert/strict"
import { join, resolve } from "node:path"
import { launch, until } from "./windows.mjs"
import { checkSettings } from "./settings.mjs"
import { checkMotion } from "./motion.mjs"

const target = resolve(process.env.CARGO_TARGET_DIR || "target", "debug")
const results = resolve(process.argv[2] || join(target, "qa"))
const profile = process.argv[3]
assert.match(profile, /^kit-qa-[a-z0-9-]+$/)
const database = join(target, profile, "downloads.sqlite3")
let waiting = false
const readme = createServer((request, response) => {
  if (request.url === "/example/slow/HEAD/README.md") {
    waiting = true
    response.writeHead(200, { "Content-Type": "text/plain" })
    response.write("partial")
    return
  }
  if (request.url !== "/example/test/HEAD/README.md") response.writeHead(404).end()
  else response.writeHead(200, { "Content-Type": "text/plain" }).end("Local fixture")
}).listen(0, "127.0.0.1")
await once(readme, "listening")
readme.unref()
process.env.DESKTOP_KIT_README_TEST_PORT = String(readme.address().port)
const qa = await launch(join(target, "desktop-kit-demo.exe"), "dev.kit.qa.center", results, profile)
const { main, find, screenshot } = qa
const invoke = (page, name, args) => page.evaluate(([cmd, params]) => window.__TAURI__.core.invoke(cmd, params), [name, args])
const click = id => main.locator("#" + id).click()
async function select(id, text) {
  await click(id)
  await main.getByRole("option", { name: text, exact: true }).click()
}
async function save() {
  await click("save")
  await main.locator("#options:enabled").waitFor()
  await main.locator("#save:disabled").waitFor()
}
async function resize(width, height) {
  qa.resizeMain(width, height)
  await until("window width", () => main.evaluate(w => innerWidth <= w + 1 && innerWidth >= w - 32, width))
}
async function denied(page, name, args) {
  await assert.rejects(invoke(page, name, args), /not allowed|denied|ACL/i)
}

async function checkTitlebarBackground(page) {
  const alpha = await page.locator(".kit-titlebar").evaluate(titlebar => {
    const canvas = document.createElement("canvas")
    const context = canvas.getContext("2d")
    context.fillStyle = getComputedStyle(titlebar).backgroundColor
    context.fillRect(0, 0, 1, 1)
    return context.getImageData(0, 0, 1, 1).data[3]
  })
  assert.equal(alpha, 255, "Transparent titlebars can show native Windows caption glyphs beneath custom controls")
}

async function displayRoundTrip() {
  const list = () => invoke(main, "list_displays")
  const displays = await list()
  const origin = displays.find(display => display.current)
  assert(origin)
  await assert.rejects(invoke(main, "move_to_display", { id: "missing-monitor" }))
  if (displays.length === 1) {
    assert.equal(await main.locator("#display").count(), 0)
    return
  }
  await main.locator("#display").waitFor()
  const scale = display => Number(display.id.slice(display.id.lastIndexOf(":") + 1))
  const move = async display => {
    await invoke(main, "move_to_display", { id: display.id })
    await until("window on the selected display", async () => (await list()).some(d => d.id === display.id && d.current))
    await until("WebView scale after moving", () => main.evaluate(expected =>
      Math.abs(devicePixelRatio - expected) < .02, scale(display)))
    assert(await main.evaluate(() => innerWidth <= screen.availWidth + 1 && innerHeight <= screen.availHeight + 1))
  }
  const targets = displays.filter(display => !display.current)
  for (const target of targets) await move(target)
  await move(origin)
  console.log("Native cross-display round trip", displays.length, "scales", displays.map(scale).join(", "))
}

async function sidebar() {
  const draft = "临时便签 · 关闭窗口前保留草稿"
  const editor = main.locator("#scratch-text")
  assert.equal(await editor.count(), 0, "The editor should mount on first visit")
  await click("nav-text")
  await editor.fill(draft)
  const panel = main.locator("#panel-text")
  const original = await panel.boundingBox()
  await main.locator("#nav-text").press("Control+Shift+s")
  await main.locator("#toggle-sidebar[aria-expanded=false]:focus").waitFor()
  await main.locator("#kit-nav").waitFor({ state: "hidden" })
  assert((await panel.boundingBox()).width > original.width)
  await resize(372, 475)
  await main.locator("#kit-nav[aria-orientation=horizontal]").waitFor()
  assert(await main.locator("#toggle-sidebar").isHidden())
  await click("nav-general")
  await main.locator("#options:enabled").waitFor()
  await click("nav-text")
  await editor.waitFor()
  await resize(736, 559)
  await main.locator("#toggle-sidebar[aria-expanded=false]").waitFor()
  await screenshot(main, "sidebar-collapsed")
  await click("toggle-sidebar")
  await main.locator("#kit-nav[aria-orientation=vertical]").waitFor()
  await until("editor width after expanding the sidebar", async () => (await panel.boundingBox()).width === original.width)
  qa.closeMain()
  const dialog = main.getByRole("alertdialog")
  await dialog.waitFor()
  await main.keyboard.press("Escape")
  await dialog.waitFor({ state: "hidden" })
  assert.equal(await editor.inputValue(), draft)
  await editor.fill("")
  await click("nav-general")
  console.log("Sidebar focus, narrow tabs, deferred editor and unsaved close cancellation passed")
}

async function logTable(page, name) {
  const table = page.locator("#events table")
  await table.waitFor()
  const search = page.locator("#log-search")
  await page.keyboard.press("Control+f")
  await page.locator("#log-search:focus").waitFor()
  await search.fill("test.missing.key")
  await page.locator("#log-reset").click()
  assert.equal(await search.inputValue(), "")
  const time = table.locator("th[data-column=time]")
  if (!await time.getAttribute("aria-sort")) await time.locator("button").press("Enter")
  if (await time.getAttribute("aria-sort") === "descending") await time.locator("button").press("Enter")
  assert.equal(await table.locator("th[data-column=time]").getAttribute("aria-sort"), "ascending")
  await table.locator("th[data-column=level] button").press("Enter")
  assert.equal(await table.locator("th[data-column=level]").getAttribute("aria-sort"), "descending")
  const first = table.locator("tbody tr").first()
  await first.focus()
  await page.keyboard.press("ArrowDown")
  await page.keyboard.press("Enter")
  await page.locator("#log-detail").waitFor()
  assert.equal(await table.locator("tbody tr:nth-child(2):focus[aria-current]").count(), 1)
  await screenshot(page, name + "-detail")
  await page.keyboard.press("Escape")
  await page.locator("#log-detail").waitFor({ state: "hidden" })
  await page.keyboard.press("End")
  assert.equal(await table.locator("tbody tr:last-child:focus").count(), 1)
  await page.keyboard.press("Home")
  await page.keyboard.press("Space")
  await page.locator("#log-detail").waitFor()
  await page.locator("#close-detail").click()
  assert.equal(await table.locator("tbody tr:first-child:focus").count(), 1)
  await search.fill("app.start")
  await first.waitFor()
  assert(await page.evaluate(() => document.getElementById("events").scrollWidth <= document.getElementById("events").clientWidth + 1))
  await search.fill("")
  await page.locator("#refresh").click()
  await first.waitFor()
}

async function downloads() {
  await click("nav-downloads")
  const input = main.locator("#download-repo:enabled")
  await input.fill("invalid")
  await input.press("Enter")
  await main.locator("#download-repo-error").waitFor()
  await until("invalid field focused", () => input.evaluate(e => document.activeElement === e))
  assert.equal(await input.getAttribute("aria-invalid"), "true")
  assert.equal(await input.getAttribute("aria-describedby"), "download-repo-error")
  await screenshot(main, "download-invalid")
  await input.fill("example/test")
  await click("download-start")
  const entry = main.locator("li[data-repo='example/test'][data-state=ready]")
  await entry.waitFor()
  await entry.locator("[data-action=read]").click()
  await main.getByText("Local fixture", { exact: true }).waitFor()
  await click("download-back")
  const dialog = main.getByRole("alertdialog")
  for (const id of ["download-cache-clear", "download-history-clear"]) {
    await click(id)
    await dialog.waitFor()
    assert.equal(await dialog.locator("button:focus:not([data-confirm])").count(), 1)
    await main.keyboard.press("Escape")
    await dialog.waitFor({ state: "hidden" })
    assert.equal(await entry.count(), 1)
    await click(id)
    await dialog.locator("[data-confirm]").click()
    await dialog.waitFor({ state: "hidden" })
    if (id === "download-cache-clear") {
      assert.equal(await entry.count(), 1)
      assert.equal(await entry.locator("[data-action=read]").count(), 0)
    } else assert.equal(await entry.count(), 0)
  }
  await click("nav-general")
}

try {
  await main.locator("#options:enabled").waitFor()
  qa.mainHandle()
  await displayRoundTrip()
  await resize(736, 559)
  await select("language", "简体中文")
  await click("theme-light")
  if (await main.locator("#save").isEnabled()) await save()
  await screenshot(main, "main-light")
  await sidebar()
  await checkMotion(qa)
  await click("nav-logs")
  await logTable(main, "logs")
  await click("open-log-window")
  const logs = await find("logs")
  await logs.locator("#log-filter").waitFor()
  await denied(main, "tool_active")
  await logTable(logs, "secondary")
  await denied(logs, "application_info")
  await denied(logs, "list_displays")
  await click("nav-overlay")
  await click("overlay-enabled")
  const clock = await find("clock")
  await clock.locator("#clock-face").waitFor()
  await denied(clock, "apply_material", { material: "solid", dark: false })
  await click("nav-general")
  await select("language", "English")
  await click("theme-dark")
  await click("reduce-motion")
  await main.locator("html[data-reduce-motion]").waitFor()
  assert.equal(await main.locator("#save").evaluate(e => getComputedStyle(e).transitionDuration), "0s")
  await select("material", "Mica")
  const applied = () => main.evaluate(() =>
    document.documentElement.dataset.material || (document.getElementById("material-notice") && "solid"))
  const mica = await until("Mica or explained fallback", applied)
  assert(["mica", "solid"].includes(mica))
  await checkTitlebarBackground(main)
  for (const child of [clock, logs]) assert.equal(await child.locator("html").getAttribute("lang"), "zh-CN")
  await save()
  for (const child of [clock, logs]) await child.locator("html[lang=en-US]").waitFor()
  await logs.locator("html[data-reduce-motion]").waitFor()
  await main.locator("#status .kit-notice button").click()
  assert.equal(await main.locator("#status .kit-notice").count(), 0)
  if (mica === "mica") await logs.locator("html[data-material=mica]").waitFor()
  await select("material", "Acrylic")
  const acrylic = await until("Acrylic or explained fallback", async () => {
    const value = await applied()
    return value !== "mica" && value
  })
  assert(["acrylic", "solid"].includes(acrylic))
  await save()
  if (acrylic === "acrylic") await logs.locator("html[data-material=acrylic]").waitFor()
  await checkTitlebarBackground(main)
  await checkTitlebarBackground(logs)
  assert.equal(await clock.locator("html[data-material]").count(), 0)
  console.log("System backdrops", mica, acrylic)
  await screenshot(main, "main-dark")
  await resize(372, 475)
  await screenshot(main, "main-narrow")
  assert(await main.evaluate(() => [...document.querySelectorAll("#general button,.kit-action-bar button")]
    .every(button => button.getBoundingClientRect().right <= innerWidth + 1)))
  await click("nav-logs")
  await logTable(main, "logs-narrow")
  await click("nav-general")
  await resize(736, 559)
  await select("material", "Solid")
  await click("reduce-motion")
  await click("theme-light")
  await select("language", "简体中文")
  await save()
  for (const page of [main, logs, clock]) await page.locator("html[lang=zh-CN]:not([data-material])").waitFor()
  await logs.locator("#log-search").fill("temporary")
  await click("nav-overlay")
  await click("overlay-enabled")
  await logs.locator("#close").click()
  for (const page of [logs, clock]) {
    await page.locator("#root:empty").waitFor({ state: "attached" })
    assert.equal(await invoke(page, "tool_active"), false)
  }
  await click("nav-general")
  await select("language", "English")
  await save()
  await click("nav-overlay")
  await click("overlay-enabled")
  await click("nav-logs")
  await click("open-log-window")
  assert.equal(await find("clock"), clock)
  assert.equal(await find("logs"), logs)
  await clock.locator("html[lang=en-US] #clock-face").waitFor()
  await logs.locator("html[lang=en-US] #log-filter").waitFor()
  assert.equal(await logs.locator("#log-search").inputValue(), "")
  for (const page of [logs, clock]) assert.equal(await invoke(page, "tool_active"), true)
  await logs.keyboard.press("Control+f")
  await logs.locator("#log-search:focus").waitFor()
  await logs.keyboard.type("resumed")
  assert.equal(await logs.locator("#log-search").inputValue(), "resumed")
  await logs.locator("#close").click()
  await click("nav-overlay")
  await click("overlay-enabled")
  await until("both tools released after idle", () => logs.isClosed() && clock.isClosed())
  await click("nav-general")
  await select("language", "简体中文")
  await save()
  await click("nav-logs")
  await click("open-log-window")
  const fresh = await find("logs")
  assert.notEqual(fresh, logs)
  await fresh.locator("html[lang=zh-CN] #log-filter").waitFor()
  await fresh.locator("#close").click()
  console.log("Tool suspension, reuse, latest settings, expiration and recreation passed")
  assert(!existsSync(database), "Visiting other pages should not initialize the download database")
  await downloads()
  assert(existsSync(database))
  await click("nav-downloads")
  await main.locator("#download-repo:enabled").fill("example/slow")
  await click("download-start")
  await until("download streaming", () => waiting)
  await main.locator("li[data-repo='example/slow'][data-state=running]").waitFor()
  qa.closeMain()
  await qa.exited()
  assert.deepEqual(qa.issues, [])
} finally {
  readme.closeAllConnections()
  readme.close()
  await qa.dispose()
}

const restarted = await launch(join(target, "desktop-kit-demo.exe"), "dev.kit.qa.center", results, profile)
try {
  await restarted.main.locator("#options:enabled").waitFor()
  await restarted.main.locator("#nav-downloads").click()
  await restarted.main.locator("li[data-repo='example/slow'][data-state=interrupted]").waitFor()
  await checkSettings(restarted, target, profile)
  restarted.closeMain()
  await restarted.exited()
  assert.deepEqual(restarted.issues, [])
  console.log("Lazy storage and interrupted download recovery passed")
} finally {
  await restarted.dispose()
}
