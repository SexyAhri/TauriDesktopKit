import assert from "node:assert/strict"
import { execFileSync, spawn } from "node:child_process"
import { once } from "node:events"
import { mkdir, readFile, writeFile } from "node:fs/promises"
import { createServer } from "node:net"
import { dirname, join, resolve } from "node:path"
import { setTimeout as wait } from "node:timers/promises"
import { chromium } from "playwright-core"

export async function until(description, read, timeout = 15000) {
  const start = Date.now()
  do {
    const result = await read()
    if (result) return result
    await wait(60)
  } while (Date.now() - start < timeout)
  throw Error("Timed out waiting for " + description)
}

export function ps(script) {
  return execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command",
    "$ErrorActionPreference='Stop'; " + script], { encoding: "utf8", windowsHide: true, timeout: 15000 }).trim()
}

// Use an isolated WebView2 directory and an ephemeral loopback port per process.
// Never attach to an existing app, a user's browser or a production identifier.
export async function openHost(executable, identifier, workspace, profile) {
  assert.equal(process.platform, "win32")
  assert.match(identifier, /^dev\.kit\.(check|qa)\.[a-z\d.-]+$/)
  const exe = resolve(executable)
  const bin = await readFile(exe)
  assert(bin.includes(Buffer.from(identifier)) || bin.includes(Buffer.from(identifier, "utf16le")),
    "Build the isolated QA identifier first")
  if (profile !== undefined) {
    assert.match(profile, /^kit-qa-[a-z0-9-]+$/)
    assert(bin.includes(Buffer.from(profile)), "Build the requested QA profile first")
  }
  const portProbe = createServer().listen(0, "127.0.0.1")
  await once(portProbe, "listening")
  const { port } = portProbe.address()
  await new Promise(resolve => portProbe.close(resolve))
  await mkdir(workspace, { recursive: true })
  const start = performance.now()
  // The QA control center uses its isolated app directory and the WebView2 API
  // when the runtime ignores user-scoped WEBVIEW2_* settings on an elevated host.
  const child = spawn(exe, [], { cwd: dirname(exe), windowsHide: true, stdio: ["ignore", "ignore", "pipe"], env: {
    ...process.env,
    DESKTOP_KIT_QA_WEBVIEW2_PORT: String(port),
    WEBVIEW2_USER_DATA_FOLDER: resolve(workspace, "webview-" + identifier),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-address=127.0.0.1 --remote-debugging-port=" + port,
  } })
  let stderr = ""
  child.stderr.setEncoding("utf8")
  child.stderr.on("data", value => { stderr = (stderr + value).slice(-1600) })
  await once(child, "spawn")
  const alive = () => child.exitCode === null && child.signalCode === null
  const exited = async () => {
    await until("normal exit", () => !alive(), 8000)
    assert.equal(child.exitCode, 0)
  }
  let lastProbe = "no response"
  async function debuggerEndpoint() {
    const endpoint = await until("isolated WebView2", async () => {
      assert(alive(), "QA process exited while waiting for a webview")
      try {
        const response = await fetch("http://127.0.0.1:" + port + "/json/version", {
          redirect: "error", signal: AbortSignal.timeout(800),
        })
        lastProbe = "HTTP " + response.status
        return response.ok && (await response.json()).webSocketDebuggerUrl
      } catch (error) {
        lastProbe = error.cause?.code ?? error.name
        return null
      }
    })
    const ws = new URL(endpoint)
    assert(ws.protocol === "ws:" && ["localhost", "127.0.0.1"].includes(ws.hostname) && Number(ws.port) === port)
    ws.hostname = "127.0.0.1"
    return ws
  }
  try {
    return { child, start, alive, exited, ws: await debuggerEndpoint(), debuggerEndpoint }
  } catch (e) {
    if (alive() && process.env.RUNNER_ENVIRONMENT === "github-hosted") {
      try {
        const details = ps(`$p = Get-Process -Id ${child.pid}
          $children = @(Get-CimInstance Win32_Process -Filter 'ParentProcessId = ${child.pid}')
          $listeners = @(Get-NetTCPConnection -State Listen -LocalPort ${port} -ErrorAction SilentlyContinue)
          [pscustomobject]@{ hasWindow = [bool]$p.MainWindowHandle; session = $p.SessionId;
            children = @($children | Select-Object -ExpandProperty Name);
            listeners = @($listeners | Select-Object -ExpandProperty OwningProcess) } | ConvertTo-Json -Compress`)
        console.error("Isolated host startup:", details, "local probe:", lastProbe)
      } catch {
        console.error("Isolated host diagnostics unavailable. Local probe:", lastProbe)
      }
    }
    if (stderr) console.error(stderr)
    if (alive()) child.kill()
    throw e
  }
}

export async function launch(executable, identifier, workspace, profile) {
  const { child, start, alive, exited, ws, debuggerEndpoint } = await openHost(executable, identifier, workspace, profile)
  const issues = []
  let browser
  let context
  let main
  async function dispose() {
    await browser?.close().catch(() => {})
    if (alive()) child.kill()
  }
  try {
    function watch(page) {
      page.on("pageerror", e => issues.push(e.message))
      page.on("console", m => { if (m.type() === "error") issues.push(m.text()) })
    }
    const find = label => until("webview " + label, async () => {
      assert(alive())
      for (const page of context.pages()) {
        const actual = await page.evaluate(() => window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label).catch(() => null)
        if (actual === label) return page
      }
    })
    async function attach(endpoint) {
      browser = await chromium.connectOverCDP(endpoint.href, {timeout: 12000})
      context = browser.contexts()[0]
      context.setDefaultTimeout(8000)
      context.pages().forEach(watch)
      context.on("page", watch)
      main = await find("main")
    }
    async function reconnect() {
      // Closing a CDP connection detaches Playwright from the running host.
      await browser.close()
      await attach(await debuggerEndpoint())
    }
    await attach(ws)
    let primary
    function mainHandle() {
      assert(alive())
      primary ??= ps("(Get-Process -Id " + child.pid + ").MainWindowHandle")
      assert.match(primary, /^[1-9]\d*$/)
      return primary
    }
    function closeMain(handle = mainHandle()) {
      assert(alive())
      // A minimized host's single-instance helper can become MainWindowHandle.
      assert.match(handle, /^[1-9]\d*$/)
      assert.equal(ps(`Add-Type -Name Win -Namespace QA -MemberDefinition '
          [System.Runtime.InteropServices.DllImport("user32.dll")]
          public static extern uint GetWindowThreadProcessId(System.IntPtr hwnd, out uint process);
          [System.Runtime.InteropServices.DllImport("user32.dll")]
          public static extern bool PostMessage(System.IntPtr hwnd, int msg, System.IntPtr wp, System.IntPtr lp);'
          [uint32]$owner = 0
          [void][QA.Win]::GetWindowThreadProcessId([IntPtr]${handle}, [ref]$owner)
          if ($owner -ne ${child.pid}) { throw 'Unexpected HWND owner' }
          [QA.Win]::PostMessage([IntPtr]${handle}, 16, [IntPtr]::Zero, [IntPtr]::Zero)`), "True")
    }
    function resizeMain(width, height, handle = mainHandle()) {
      assert.match(handle, /^[1-9]\d*$/)
      assert(alive() && Number.isSafeInteger(width) && Number.isSafeInteger(height))
      assert(width >= 320 && height >= 300 && width <= 1600 && height <= 1100)
      const result = ps(`Add-Type -Name Win -Namespace QA -MemberDefinition '
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern bool SetWindowPos(System.IntPtr hwnd, System.IntPtr after, int x, int y, int w, int h, int flags);
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern System.IntPtr SetThreadDpiAwarenessContext(System.IntPtr ctx);
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern uint GetWindowThreadProcessId(System.IntPtr hwnd, out uint process);
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        public static extern uint GetDpiForWindow(System.IntPtr hwnd);'
        [void][QA.Win]::SetThreadDpiAwarenessContext([IntPtr](-4))
        $window = [IntPtr]${handle}
        [uint32]$owner = 0
        [void][QA.Win]::GetWindowThreadProcessId($window, [ref]$owner)
        if ($owner -ne ${child.pid}) { throw 'Unexpected HWND owner' }
        $scale = [QA.Win]::GetDpiForWindow($window) / 96.0
        [QA.Win]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, ($scale * ${width}), ($scale * ${height}), 22)`)
      assert.equal(result, "True")
    }
    async function screenshot(page, name) {
      const session = await context.newCDPSession(page)
      try {
        const { data } = await session.send("Page.captureScreenshot", { format: "png" })
        await writeFile(join(workspace, name + ".png"), Buffer.from(data, "base64"))
      } finally {
        await session.detach()
      }
    }
    return {
      get main() { return main },
      get context() { return context },
      start, child, alive, exited, mainHandle, closeMain, resizeMain, find, screenshot, dispose, issues, reconnect,
    }
  } catch (e) {
    await dispose()
    throw e
  }
}
