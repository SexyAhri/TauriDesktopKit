// Run on an interactive Windows x64 desktop with WebView2 and the QA dependencies.
// This executes only the two disposable installers built by this run.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { randomBytes } from "node:crypto"
import { existsSync, readFileSync } from "node:fs"
import { mkdir, mkdtemp, readFile, realpath } from "node:fs/promises"
import { createServer } from "node:http"
import { once } from "node:events"
import { join, resolve } from "node:path"
import { withTestKey } from "./local-key.mjs"
import { launch, ps, until } from "./windows.mjs"

assert.equal(process.platform, "win32")
assert.equal(process.arch, "x64")
const root = resolve(import.meta.dirname, "..")
const app = join(root, "examples/control-center")
const target = resolve(process.env.CARGO_TARGET_DIR || join(root, "target"))
await mkdir(target, { recursive: true })
const work = process.argv[2] ? resolve(process.argv[2]) : await mkdtemp(join(target, "qa-install-"))
if (process.argv[2]) await mkdir(work)
assert.equal(await realpath(work), work, "Use a real directory with no redirection")
assert(!/["\r\n]/u.test(work), "Use a plain install path")
// The Windows updater leaves its staging installer on disk after handoff.
const temp = join(work, "temp")
await mkdir(temp)
process.env.TEMP = process.env.TMP = temp
const build = join(work, "target")
const installed = join(work, "installed")
const profile = join(work, "profile")
const preferences = join(profile, "preferences.json")
const executable = join(installed, "desktop-kit-demo.exe")
const uninstall = join(installed, "uninstall.exe")
const id = randomBytes(8).toString("hex")
const identifier = "dev.kit.qa.install-" + id
const productName = "Desktop Kit Install QA " + id
const versions = ["1.0.0", "1.0.1"]
const [initialVersion, upgradeVersion] = versions
const literal = value => "'" + value.replaceAll("'", "''") + "'"
console.log("Isolated NSIS installation evidence", work)

let payload, signature
const server = createServer((request, response) => {
  if (!payload) return response.writeHead(503).end()
  if (request.url === "/latest.json") {
    response.setHeader("Content-Type", "application/json")
    return response.end(JSON.stringify({
      version: upgradeVersion, url: origin + "/upgrade.exe", signature,
    }))
  }
  if (request.url === "/upgrade.exe") {
    response.setHeader("Content-Length", payload.length)
    return response.end(payload)
  }
  response.writeHead(404).end()
}).listen(0, "127.0.0.1")
await once(server, "listening")
const origin = "http://127.0.0.1:" + server.address().port
server.unref()

function buildInstaller(version, pubkey, buildEnv) {
  const config = JSON.stringify({
    identifier, productName, version,
    app: { appDirectoriesOverride: profile, withGlobalTauri: true },
    bundle: { windows: { webviewInstallMode: { type: "skip" } } },
    plugins: { updater: {
      pubkey, endpoints: [origin + "/latest.json"], requireSignedVersion: true,
      windows: { installMode: "quiet" },
    } },
  })
  execFileSync(process.execPath, [
    join(app, "node_modules/@tauri-apps/cli/tauri.js"), "build",
    "--debug", "--ci", "--no-sign", "--bundles", "nsis", "--config", config, "--", "--locked",
  ], {
    cwd: app, env: { ...buildEnv, CARGO_TARGET_DIR: build }, stdio: "inherit", windowsHide: true,
  })
  const output = join(build, "debug")
  const nsi = readFileSync(join(output, "nsis/x64/installer.nsi"), "utf8")
  for (const value of [
    '!define ARCH "x64"', '!define INSTALLMODE "currentUser"', '!define ALLOWDOWNGRADES "false"',
    '!define MANUFACTURER "kit"',
    '!define BUNDLEID "' + identifier + '"', '!define PRODUCTNAME "' + productName + '"',
    '!define VERSION "' + version + '"',
  ]) assert(nsi.includes(value), "Unexpected NSIS configuration: " + value)
  const exe = readFileSync(join(output, "desktop-kit-demo.exe"))
  for (const text of [identifier, profile, origin, pubkey]) {
    assert(exe.includes(Buffer.from(text)) || exe.includes(Buffer.from(text, "utf16le")),
      "Missing isolated installer configuration")
  }
  const bundle = join(output, "bundle/nsis", productName + "_" + version + "_x64-setup.exe")
  assert(existsSync(bundle), bundle)
  return bundle
}

function runInstaller(file, args) {
  // NSIS requires /D= last and unquoted, even when its value contains spaces.
  execFileSync(file, args, { windowsVerbatimArguments: true, windowsHide: true, timeout: 90000 })
}

function productVersion() {
  if (!existsSync(executable)) return ""
  return ps("(Get-Item -LiteralPath " + literal(executable) + ").VersionInfo.ProductVersion")
}

const processMatch = "Get-Process | Where-Object { $_.ProcessName -eq 'desktop-kit-demo' -and $_.Path -ieq " +
  literal(executable) + " }"
const ownedWindows = () => ps(processMatch +
  " | Where-Object { $_.MainWindowHandle.ToInt64() -ne 0 } | Select-Object -ExpandProperty Id")
const ownedProcesses = () => ps(processMatch + " | Select-Object -ExpandProperty Id")
const registration = "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + productName
const installerMemo = "HKCU:\\Software\\kit\\" + productName

function installedRegistration() {
  return ps("if(Test-Path -LiteralPath " + literal(registration) + ") { (Get-ItemProperty -LiteralPath " +
    literal(registration) + ").DisplayVersion }")
}

async function closeInstalled() {
  if (ownedProcesses()) {
    ps(processMatch + " | ForEach-Object { [void]$_.CloseMainWindow() }")
    await until("the isolated installed app to close", () => !ownedProcesses())
  }
}

async function uninstallIsolated() {
  await closeInstalled()
  if (existsSync(uninstall)) {
    assert.equal(await realpath(uninstall), uninstall, "The isolated uninstall path was redirected")
    const version = installedRegistration()
    assert(versions.includes(version), "Refusing to uninstall anything outside the test registration")
    assert.equal(productVersion(), version, "Refusing to uninstall an unexpected executable")
    runInstaller(uninstall, ["/S"])
    await until("uninstaller to remove the registered app", () =>
      !existsSync(executable) && !existsSync(uninstall) && !installedRegistration(), 30000)
  }
  if (!existsSync(executable) && !installedRegistration()) {
    // Silent uninstall preserves NSIS's install-location memo along with app data.
    ps(`$path = ${literal(installerMemo)}
      if (Test-Path -LiteralPath $path) {
        $memo = Get-Item -LiteralPath $path
        if ($memo.GetValue('') -ine ${literal(installed)} -or $memo.SubKeyCount -ne 0 -or
          ($memo.GetValueNames() | Where-Object { $_ -notin @('', 'Installer Language') })) {
          throw 'Refusing to remove unexpected installer metadata'
        }
        $memo.Close()
        Remove-Item -LiteralPath $path
      }`)
  }
}

let failed = false
try {
  const installer = await withTestKey(async ({ pubkey, buildEnv, sign }) => {
    const initial = buildInstaller(initialVersion, pubkey, buildEnv)
    const upgrade = buildInstaller(upgradeVersion, pubkey, buildEnv)
    sign("--app-version", upgradeVersion, upgrade)
    payload = await readFile(upgrade)
    signature = (await readFile(upgrade + ".sig", "utf8")).trim()
    return initial
  })
  assert.equal(installedRegistration(), "", "The generated test identity must be unused")
  assert.equal(ps("Test-Path -LiteralPath " + literal(installerMemo)), "False")
  assert(!existsSync(installed) && !existsSync(profile), "Start without installed files or profile data")
  runInstaller(installer, ["/S", "/D=" + installed])
  assert.equal(await realpath(executable), executable)
  assert.equal(productVersion(), initialVersion)
  assert.equal(installedRegistration(), initialVersion)
  console.log("Current-user NSIS clean install passed", initialVersion)

  let saved
  const baseline = await launch(executable, identifier, join(work, "browser"))
  try {
    const main = baseline.main
    const click = id => main.locator("#" + id).click()
    const info = () => main.evaluate(() => window.__TAURI__.core.invoke("application_info"))
    assert.equal((await info()).version, initialVersion)
    assert.equal((await info()).identifier, identifier)
    await main.locator("#options:enabled").waitFor()
    await click("theme-light")
    await click("compact")
    if (await main.locator("#close-to-tray").isChecked()) await click("close-to-tray")
    await click("save")
    await main.locator("#save:disabled").waitFor()
    saved = await readFile(preferences)
    assert.deepEqual(
      (({ theme, compact, closeToTray }) => ({ theme, compact, closeToTray }))(JSON.parse(saved).data),
      { theme: "light", compact: true, closeToTray: false },
    )
    await click("nav-about")
    await click("update-check")
    await click("update-download")
    await main.locator("#update-install:enabled").waitFor()
    const state = await main.evaluate(() => window.__TAURI__.core.invoke("update_status"))
    assert.equal(state.phase, "ready")
    assert.equal(state.version, upgradeVersion)
    assert.equal(state.downloaded, payload.length)
    await click("update-install")
    const confirm = main.getByRole("alertdialog").locator("[data-confirm]")
    await confirm.waitFor()
    await confirm.click().catch(error => { if (baseline.alive()) throw error })
    await baseline.exited()
    assert.deepEqual(baseline.issues, [])
  } finally { await baseline.dispose() }

  await until("actual NSIS overwrite and restart", () =>
    productVersion() === upgradeVersion && installedRegistration() === upgradeVersion && ownedWindows(), 120000)
  assert.equal(await realpath(executable), executable)
  assert.deepEqual(await readFile(preferences), saved)
  console.log("In-app signed update invoked NSIS and restarted the installed app", upgradeVersion)

  // The updater-launched instance must exit before opening the same installed app with CDP.
  await closeInstalled()
  const upgraded = await launch(executable, identifier, join(work, "browser"))
  try {
    const { main } = upgraded
    const info = await main.evaluate(() => window.__TAURI__.core.invoke("application_info"))
    assert.equal(info.version, upgradeVersion)
    assert.equal(info.identifier, identifier)
    await main.locator("html[data-theme=light].compact #options:enabled").waitFor()
    assert.equal(await main.locator("#close-to-tray").isChecked(), false)
    await main.locator("#nav-about").click()
    await main.locator("#update-check").click()
    await until("updated app to recognize its own release", () =>
      main.evaluate(async () => (await window.__TAURI__.core.invoke("update_status")).phase === "current"))
    upgraded.closeMain()
    await upgraded.exited()
    assert.deepEqual(upgraded.issues, [])
  } finally { await upgraded.dispose() }

  await uninstallIsolated()
  assert.deepEqual(await readFile(preferences), saved, "Uninstall must preserve the isolated saved preferences")
  console.log("Upgraded app read the saved preferences. Uninstall removed its files and HKCU registration, keeping its data.")
} catch (error) {
  failed = true
  throw error
} finally {
  server.closeAllConnections()
  server.close()
  try {
    await uninstallIsolated()
  } catch (error) {
    if (!failed) throw error
    console.error("Additional failure while cleaning up the isolated installer fixture:", error)
  }
}
