// The build script supplies a unique, isolated app folder beside this executable.
import assert from "node:assert/strict"
import { join, resolve } from "node:path"
import { launch, until } from "./windows.mjs"

const target = resolve(process.env.CARGO_TARGET_DIR || "target", "debug")
const results = resolve(process.argv[2] || join(target, "qa"))
const profile = process.argv[3]
assert.match(profile, /^kit-qa-[a-z0-9-]+$/)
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
  await click("open-log-window")
  const logs = await find("logs")
  await logs.locator("#log-filter").waitFor()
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
  await select("material", "Mica")
  const applied = () => main.evaluate(() =>
    document.documentElement.dataset.material || (document.getElementById("material-notice") && "solid"))
  const mica = await until("Mica or explained fallback", applied)
  assert(["mica", "solid"].includes(mica))
  for (const child of [clock, logs]) assert.equal(await child.locator("html").getAttribute("lang"), "zh-CN")
  await save()
  for (const child of [clock, logs]) await child.locator("html[lang=en-US]").waitFor()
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
  await resize(736, 559)
  await select("material", "Solid")
  await click("theme-light")
  await select("language", "简体中文")
  await save()
  for (const page of [main, logs, clock]) await page.locator("html[lang=zh-CN]:not([data-material])").waitFor()
  await click("nav-overlay")
  await click("overlay-enabled")
  await until("clock close", () => clock.isClosed())
  await logs.locator("#close").click()
  await until("logs close", () => logs.isClosed())
  qa.closeMain()
  await qa.exited()
  assert.deepEqual(qa.issues, [])
} finally {
  await qa.dispose()
}
