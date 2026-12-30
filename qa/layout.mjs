import assert from "node:assert/strict"
import { join, resolve } from "node:path"
import { readFile } from "node:fs/promises"
import { launch, ps, until } from "./windows.mjs"

const target = resolve(process.env.CARGO_TARGET_DIR || "target", "debug")
const id = "dev.kit.qa.center"
const exe = join(target, "desktop-kit-demo.exe")
const results = resolve(process.argv[2] || join(target, "qa"))
const profile = process.argv[3]
assert.match(profile, /^kit-qa-[a-z0-9-]+$/)
const state = async () => JSON.parse(await readFile(join(target, profile, "window-state.json"), "utf8")).main
const start = () => launch(exe, id, results, profile)
const size = page => page.evaluate(() => [innerWidth, innerHeight].map(n => Math.round(n * devicePixelRatio)))
const same = (a, b) => a.every((n, i) => Math.abs(n - b[i]) <= 1)

let normal
let qa = await start()
try {
  const p = qa.main
  await p.locator("#options:enabled").waitFor()
  if (await p.locator("#close-to-tray").isChecked()) {
    await p.locator("#close-to-tray").click()
    await p.locator("#save").click()
    await p.locator("#options:enabled").waitFor()
  }
  const maximized = () => p.evaluate(() => window.__TAURI__.window.getCurrentWindow().isMaximized())
  if (await maximized()) {
    await p.locator("#maximize").click()
    await until("restored", async () => !await maximized())
  }
  qa.resizeMain(762, 568)
  await until("resize", () => p.evaluate(() => innerWidth > 720 && innerWidth <= 762))
  normal = await size(p)
  const hwnd = ps("(Get-Process -Id " + qa.child.pid + ").MainWindowHandle")
  assert.match(hwnd, /^[1-9]\d*$/)
  await p.locator("#maximize").click()
  await until("maximized", maximized)
  await p.locator("#minimize").click()
  await until("minimized", () => ps(`Add-Type -Name Win -Namespace QA -MemberDefinition '
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    public static extern bool IsIconic(System.IntPtr hwnd);'
    [QA.Win]::IsIconic([IntPtr]${hwnd})`) === "True")
  qa.closeMain(hwnd)
  await qa.exited()
  console.log("after minimize", (await state()).normal.inner, (await state()).maximized)
  assert.equal((await state()).maximized, true)
  assert(same((await state()).normal.inner, normal))
  assert.deepEqual(qa.issues, [])
} finally {
  await qa.dispose()
}

qa = await start()
try {
  const p = qa.main
  await p.locator("#options:enabled").waitFor()
  await until("restored maximized", () => p.evaluate(() => window.__TAURI__.window.getCurrentWindow().isMaximized()))
  await p.locator("#maximize").click()
  await until("restored client bounds", async () => same(await size(p), normal))
  qa.closeMain()
  await qa.exited()
  assert.equal((await state()).maximized, false)
  assert(same((await state()).normal.inner, normal))
  assert.deepEqual(qa.issues, [])
  console.log("restored normal bounds", normal)
} finally {
  await qa.dispose()
}
