// The build script supplies a unique, isolated app folder beside this executable.
import { createServer } from "node:http"
import { once } from "node:events"
import { existsSync } from "node:fs"
import assert from "node:assert/strict"
import { join, resolve } from "node:path"
import { launch, until } from "./windows.mjs"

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
  const displays = await invoke(main, "list_displays")
  assert(displays.length && displays.some(d => d.current))
  await assert.rejects(invoke(main, "move_to_display", { id: "missing-monitor" }))
  await invoke(main, "move_to_display", { id: displays.find(d => d.current).id })
  if (displays.length > 1) await main.locator("#display").waitFor()
  else assert.equal(await main.locator("#display").count(), 0)

  await resize(736, 559)
  await select("language", "简体中文")
  await click("theme-light")
  if (await main.locator("#save").isEnabled()) await save()
  await screenshot(main, "main-light")
  await click("nav-logs")
  await logTable(main, "logs")
  await click("open-log-window")
  const logs = await find("logs")
  await logs.locator("#log-filter").waitFor()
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
  assert.equal(await clock.locator("html[data-material]").count(), 0)
  console.log("Displays", displays.length, "system backdrops", mica, acrylic)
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
  await click("nav-overlay")
  await click("overlay-enabled")
  await until("clock close", () => clock.isClosed())
  await logs.locator("#close").click()
  await until("logs close", () => logs.isClosed())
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
  restarted.closeMain()
  await restarted.exited()
  assert.deepEqual(restarted.issues, [])
  console.log("Lazy storage and interrupted download recovery passed")
} finally {
  await restarted.dispose()
}
