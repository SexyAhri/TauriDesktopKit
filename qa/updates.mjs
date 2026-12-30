// Exercise the real updater and WebView2 with a fresh local key and inert
// UTF-8 bytes. No installer is invoked, no production key is accepted.
import assert from "node:assert/strict"
import { randomUUID } from "node:crypto"
import { once } from "node:events"
import { createServer } from "node:http"
import { readFile, rm, writeFile } from "node:fs/promises"
import { execFileSync } from "node:child_process"
import { join, resolve } from "node:path"
import { withTestKey } from "./local-key.mjs"
import { launch, until } from "./windows.mjs"

assert.equal(process.platform, "win32")
const target = resolve(process.env.CARGO_TARGET_DIR || "target")
const root = resolve(import.meta.dirname, "..")
const identifier = "dev.kit.qa.updates"
const profile = "kit-qa-" + randomUUID()
const results = resolve(process.argv[2] || join(target, "qa", profile))
const payload = Buffer.from("Desktop Kit non-executable integration test\n")
const release = "9.9.1"
const cache = join(target, "debug", profile, "caches", "pending-update.bin")
const signed = await withTestKey(async ({ folder, pubkey, sign }) => {
  const text = join(folder, "payload.txt")
  await writeFile(text, payload, { flag: "wx" })
  sign("--app-version", release, text)
  return { pubkey, signature: (await readFile(text + ".sig", "utf8")).trim() }
})
let mode = "valid"
let checks = 0
let downloads = 0
const server = createServer((request, response) => {
  response.setHeader("Connection", "close")
  if (request.url === "/latest") {
    checks++
    if (mode === "offline") return response.destroy()
    if (mode === "slow-check") return
    const version = mode === "older" ? "0.0.1" : mode === "mismatch" ? "9.9.2" : release
    response.writeHead(200, { "Content-Type": "application/json" })
    response.end(JSON.stringify({ version, notes: "Signed test fixture", signature: signed.signature,
      url: origin + "/payload" }))
  } else if (request.url === "/payload") {
    downloads++
    response.writeHead(200, { "Content-Type": "application/octet-stream", "Content-Length": payload.length })
    if (mode === "slow-download") return response.write(payload.subarray(0, 3))
    response.end(payload)
  } else response.writeHead(404).end()
}).listen(0, "127.0.0.1")
await once(server, "listening")
const origin = "http://127.0.0.1:" + server.address().port
server.unref()

const config = {
  identifier,
  app: { appDirectoriesOverride: profile, withGlobalTauri: true },
  plugins: { updater: { pubkey: signed.pubkey, endpoints: [origin + "/latest"], requireSignedVersion: true } },
}
execFileSync("cargo", ["build", "--locked", "-p", "desktop-kit-demo"], {
  cwd: root, env: { ...process.env, TAURI_CONFIG: JSON.stringify(config) }, stdio: "inherit", windowsHide: true,
})

async function run(test) {
  const qa = await launch(join(target, "debug/desktop-kit-demo.exe"), identifier, results, profile)
  const main = qa.main
  const click = id => main.locator("#" + id).click()
  const state = () => main.evaluate(() => window.__TAURI__.core.invoke("update_status"))
  const phase = expected => until("update " + expected, async () => {
    const value = await state()
    return value?.phase === expected && (!value.loading || expected === "downloading") && value
  })
  const policy = async (value, index) => {
    await click("update-policy")
    await main.getByRole("option").nth(index).click()
    await until("policy " + value, async () => (await state()).policy === value)
  }
  try {
    await main.locator("#options:enabled").waitFor()
    if (await main.locator("#close-to-tray").isChecked()) {
      await click("close-to-tray")
      await click("save")
      await main.locator("#options:enabled").waitFor()
    }
    await click("nav-about")
    await main.locator("#updates").waitFor()
    await test({ main, qa, click, state, phase, policy })
    qa.closeMain()
    await qa.exited()
    assert.deepEqual(qa.issues, [])
  } finally {
    await qa.dispose()
  }
}

try {
  await run(async ({ click, phase, policy, main, qa }) => {
    assert.equal((await phase("idle")).policy, "manual")
    assert.equal(checks, 0)
    mode = "offline"
    await click("update-check")
    assert.equal((await phase("failed")).error.code, "update.check")
    mode = "slow-check"
    await click("update-check")
    await phase("checking")
    await click("update-cancel")
    await phase("cancelled")
    mode = "older"
    await click("update-check")
    await phase("current")
    mode = "mismatch"
    await click("update-check")
    await phase("available")
    await click("update-download")
    assert.equal((await phase("failed")).error.code, "update.signature")
    await main.locator("#update-status.error").waitFor()
    await qa.screenshot(main, "update-mismatch")
    await policy("check", 1)
    console.log("manual, offline, cancel, older and signature mismatch passed")
  })
  const previous = downloads
  mode = "slow-download"
  await run(async ({ phase, policy, click }) => {
    await phase("available")
    assert.equal(downloads, previous)
    await click("update-download")
    await phase("downloading")
    await until("partial body", () => downloads > previous)
    await click("update-cancel")
    await phase("cancelled")
    await policy("download", 2)
    console.log("automatic check and streaming cancellation passed")
  })
  mode = "valid"
  await run(async ({ phase, click, main, qa }) => {
    const ready = await phase("ready")
    assert.equal(ready.version, release)
    assert.equal(ready.downloaded, payload.length)
    await click("nav-general")
    await click("compact")
    await click("nav-about")
    await main.locator("#update-install:disabled").waitFor()
    await click("update-preferences")
    await click("comfortable")
    await click("nav-about")
    await click("update-install")
    const dialog = main.getByRole("alertdialog")
    await dialog.waitFor()
    await qa.screenshot(main, "update-confirmation")
    await main.keyboard.press("Escape")
    await dialog.waitFor({ state: "hidden" })
    assert.equal((await phase("ready")).notice, null)
    console.log("automatic download, unsaved preferences and installation cancellation passed")
  })
  const attempts = checks
  mode = "offline"
  await run(async ({ phase, main, qa }) => {
    assert.equal((await phase("ready")).notes, null)
    assert.equal(checks, attempts)
    qa.resizeMain(366, 500)
    await until("narrow about", () => main.evaluate(() => innerWidth < 380))
    await main.locator("#update-install:enabled").waitFor()
    await qa.screenshot(main, "update-recovered")
    console.log("offline restart verified the cached package without network")
  })
  const damaged = await readFile(cache)
  damaged[damaged.length - 1] ^= 1
  await writeFile(cache, damaged)
  mode = "valid"
  await run(async ({ phase, click, policy }) => {
    assert.equal((await phase("idle")).notice.code, "update.cache.invalid")
    assert.equal(checks, attempts)
    await click("update-check")
    await phase("available")
    await click("update-download")
    await phase("ready")
    await click("update-discard")
    await phase("idle")
    await assert.rejects(readFile(cache), { code: "ENOENT" })
    await policy("manual", 0)
    console.log("corrupt cache, retry, discard and manual policy passed")
  })
} finally {
  server.closeAllConnections()
  server.close()
}
