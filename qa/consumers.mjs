// Run after check-consumers.ps1 on a Windows desktop with WebView2.
import { spawn } from "node:child_process"
import assert from "node:assert/strict"
import { once } from "node:events"
import { join, resolve } from "node:path"
import { launch, ps, until } from "./windows.mjs"

const target = resolve(process.env.CARGO_TARGET_DIR || "target")
const results = resolve(process.argv[2] || join(target, "qa"))
for (const preset of ["desktop", "tray", "widget"]) {
  const exe = join(target, "debug", "kit-" + preset + ".exe")
  const draft = "临时便签 " + Date.now()
  const saved = draft + " · saved"
  const qa = await launch(exe, "dev.kit.check." + preset, results)
  try {
    const { main, child } = qa
    const note = main.locator("#note")
    const dialog = main.getByRole("alertdialog")
    await note.fill(saved)
    await main.locator("#language").click()
    await main.getByRole("option", { name: "English", exact: true }).click()
    await main.locator("html[lang=en-US]").waitFor()
    await note.press("Control+s")
    await main.getByText("Saved", { exact: true }).waitFor()
    qa.resizeMain(340, 400)
    await until("narrow window", () => main.evaluate(() => innerWidth <= 340))
    await qa.screenshot(main, preset + "-narrow")
    assert(await main.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      [...document.querySelectorAll(".tools button,.kit-action-bar button")].every(button => {
        const bounds = button.getBoundingClientRect()
        return bounds.left >= 0 && bounds.right <= innerWidth + 1
      })), "Controls must fit the narrow window")
    qa.resizeMain(640, 480)
    await note.fill(draft)
    await main.locator("#reload").click()
    await dialog.waitFor()
    await main.keyboard.press("Escape")
    await dialog.waitFor({ state: "hidden" })
    assert.equal(await note.inputValue(), draft)
    if (preset === "desktop") {
      await main.locator("#close").click()
      await dialog.waitFor()
      await main.keyboard.press("Escape")
      await dialog.waitFor({ state: "hidden" })
      qa.closeMain()
    } else {
      // MainWindowHandle can switch to the single-instance plugin's helper
      // after the editor hides. Query the exact original window instead.
      const handle = ps("(Get-Process -Id " + child.pid + ").MainWindowHandle")
      assert.match(handle, /^[1-9]\d*$/)
      const visible = () => ps(`Add-Type -Name Win -Namespace QA -MemberDefinition '
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern bool IsWindowVisible(System.IntPtr hwnd);'
        [QA.Win]::IsWindowVisible([IntPtr]${handle})`) === "True"
      qa.closeMain()
      await until("hidden in tray", () => !visible())
      const second = spawn(exe, [], { windowsHide: true, stdio: "ignore" })
      try {
        const [exit] = await once(second, "exit", { signal: AbortSignal.timeout(8000) })
        assert.equal(exit, 0)
      } finally {
        if (second.exitCode === null) second.kill()
      }
      await until("reopened by second instance", visible)
      assert.equal(await note.inputValue(), draft)
      if (preset === "widget") {
        await main.locator("#toggle-clock").click()
        const clock = await qa.find("clock")
        await clock.locator(".clock[lang=en-US]").waitFor()
        await main.locator("#toggle-clock[aria-pressed=true]:enabled").waitFor()
        await main.locator("#save").click()
        await main.locator("#reload:enabled").waitFor()
        await main.locator("#save:disabled").waitFor()
        await main.reload()
        await main.locator("#toggle-clock[aria-pressed=true]:enabled").waitFor()
        assert.equal(await note.inputValue(), draft)
        await main.locator("#toggle-clock").click()
        await until("clock destruction", () => clock.isClosed())
        await note.fill(draft + "!")
      }
      await main.locator("#quit").click()
    }
    await dialog.waitFor()
    assert(await dialog.locator("button:first-child").evaluate(button => button === document.activeElement))
    await qa.screenshot(main, preset + "-exit")
    await dialog.locator("[data-confirm]").click()
    await qa.exited()
    assert.deepEqual(qa.issues, [])
  } finally {
    await qa.dispose()
  }
  const restarted = await launch(exe, "dev.kit.check." + preset, results)
  try {
    await restarted.main.locator("#note:enabled").waitFor()
    assert.equal(await restarted.main.locator("html").getAttribute("lang"), "en-US")
    assert.equal(await restarted.main.locator("#note").inputValue(), preset === "widget" ? draft : saved)
    if (preset === "desktop") restarted.closeMain()
    else await restarted.main.locator("#quit").click()
    await restarted.exited()
    assert.deepEqual(restarted.issues, [])
    console.log(preset, "passed")
  } finally {
    await restarted.dispose()
  }
}
