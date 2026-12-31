// Opt-in, attended Windows test. This never changes display settings or requests sleep.
import assert from "node:assert/strict"
import { mkdir, writeFile } from "node:fs/promises"
import { join, resolve } from "node:path"
import { setTimeout as sleep } from "node:timers/promises"
import { launch, ps, until } from "./windows.mjs"

const [binaryPath, resultPath, profile] = process.argv.slice(2)
assert(binaryPath && resultPath && /^kit-qa-[a-z0-9-]+$/.test(profile ?? ""),
  "Pass the isolated dev.kit.qa.center executable, a new results directory and its compiled profile.")
const binary = resolve(binaryPath)
const results = resolve(resultPath)
await mkdir(results)
let qa
const evidence = []
const waitForOperator = 15 * 60 * 1000
const scale = display => Number(display.id.slice(display.id.lastIndexOf(":") + 1))
const info = displays => displays.map(d => ({ width: d.width, height: d.height, scale: scale(d) }))

async function phase(next, recorded) {
  if (recorded) evidence.push(recorded)
  await writeFile(join(results, "status.json"), JSON.stringify({ next, evidence }, null, 2) + "\n")
  console.log("Hardware check", next)
}

async function open() {
  qa = await launch(binary, "dev.kit.qa.center", results, profile)
  await qa.main.locator("#options:enabled").waitFor()
  if (await qa.main.locator("#close-to-tray").isChecked()) {
    await qa.main.locator("#close-to-tray").click()
    await qa.main.locator("#save").click()
    await qa.main.locator("#save:disabled").waitFor()
  }
}

const displays = () => qa.main.evaluate(() => window.__TAURI__.core.invoke("list_displays"))

async function visibleOn(expected) {
  await until("connected screen and DPI", async () => {
    const current = (await displays()).find(d => d.current)
    return current?.id === expected.id &&
      qa.main.evaluate(value => Math.abs(devicePixelRatio - value) < .02, scale(expected))
  })
  await qa.main.locator("#options:enabled").waitFor()
  assert(await qa.main.evaluate(() => document.visibilityState === "visible" &&
    innerWidth <= screen.availWidth + 1 && innerHeight <= screen.availHeight + 1))
}

async function move(display) {
  await qa.main.evaluate(id => window.__TAURI__.core.invoke("move_to_display", { id }), display.id)
  await visibleOn(display)
}

async function close() {
  qa.closeMain()
  await qa.exited()
  assert.deepEqual(qa.issues, [])
  await qa.dispose()
  qa = undefined
}

try {
  await open()
  const initial = await displays()
  assert(initial.length === 2 && initial.some(d => d.current), "Use two connected monitors and start with both enabled.")
  await phase("set-secondary-scale", { start: info(initial) })
  const mixed = await until("operator to choose mixed DPI", async () => {
    const enabled = await displays()
    return enabled.length === 2 && new Set(enabled.map(scale)).size === 2 && enabled
  }, waitForOperator)
  const [lower, higher] = mixed.toSorted((a, b) => scale(a) - scale(b))
  await move(higher)
  await move(lower)
  await move(higher)

  await phase("disconnect-test-monitor", { mixedDpi: info(mixed) })
  const stillConnected = await until("operator to disconnect the test monitor", async () => {
    const enabled = await displays()
    return enabled.length === 1 && enabled[0].id !== higher.id && enabled[0]
  }, waitForOperator)
  await visibleOn(stillConnected)
  await close()
  await open()
  await visibleOn(stillConnected)

  await phase("reconnect-test-monitor", { disconnectedAndRestored: info([stillConnected]) })
  const restored = await until("operator to reconnect the test monitor", async () => {
    const enabled = await displays()
    return enabled.length === 2 && enabled
  }, waitForOperator)
  await move(restored.find(d => d.id !== stillConnected.id) ?? restored[1])

  await qa.main.locator("#nav-text").click()
  const draft = "休眠恢复测试 · 独立便签"
  await qa.main.locator("#scratch-text").fill(draft)
  const host = qa.child.pid
  const start = new Date().toISOString()
  await phase("sleep-and-wake", { reconnected: info(restored) })
  const resumed = await until("Windows to report a resume from sleep", async () => {
    await sleep(2000)
    try {
      return ps(`$time = [DateTime]::Parse('${start}').ToLocalTime()
      try {
        Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Microsoft-Windows-Power-Troubleshooter'; Id=1; StartTime=$time} -MaxEvents 1 -ErrorAction Stop |
          ForEach-Object { $_.RecordId }
      } catch {
        if ($_.FullyQualifiedErrorId -ne 'NoMatchingEventsFound,Microsoft.PowerShell.Commands.GetWinEventCommand') { throw }
        exit 0
      }`)
    } catch (error) {
      if (error.code !== "ETIMEDOUT") throw error
    }
  }, waitForOperator)
  assert(qa.alive() && qa.child.pid === host)
  await qa.reconnect()
  assert.equal(await qa.main.locator("#scratch-text").inputValue(), draft)
  await qa.main.locator("#scratch-text").fill("")
  await qa.main.locator("#nav-general").click()
  await qa.main.locator("#options:enabled").waitFor()

  await phase("restore-original-scaling", { resumedAndDraftRetained: Boolean(resumed) })
  const normal = await until("operator to restore original scaling", async () => {
    const enabled = await displays()
    return enabled.length === 2 &&
      enabled.map(scale).sort().join(",") === initial.map(scale).sort().join(",") && enabled
  }, waitForOperator)
  await visibleOn(normal.find(d => d.current))
  await close()
  await phase("complete", { restored: info(normal) })
} catch (error) {
  await phase("stopped", { reason: error.message })
  throw error
} finally {
  await qa?.dispose()
}
