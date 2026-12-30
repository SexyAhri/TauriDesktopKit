// Local release rehearsal. Never uses release credentials, publishes, or starts the installer.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { mkdtemp, readFile } from "node:fs/promises"
import { join, resolve } from "node:path"
import { withTestKey } from "./local-key.mjs"

assert.equal(process.platform, "win32")
const root = resolve(import.meta.dirname, "..")
const config = JSON.parse(await readFile(join(root, "examples/control-center/src-tauri/tauri.conf.json")))
await withTestKey(async ({ buildEnv, signEnv }) => {
  const work = await mkdtemp(join(resolve(process.env.CARGO_TARGET_DIR || "target"), "qa-installer-"))
  const destination = join(work, "distribution")
  console.log("Local test output", work)
  const run = (env, file, ...options) => execFileSync("pwsh.exe", [
    "-NoProfile", "-NonInteractive", "-File", join(root, ".github/scripts/" + file + ".ps1"),
    "-Destination", destination, ...options,
  ], { cwd: root, env, stdio: "inherit", windowsHide: true })
  const params = ["-Tag", "v" + config.version, "-UpdateRepository", "test-only/kit-qa"]
  run(buildEnv, "package-release")
  run(buildEnv, "package-windows", ...params)
  run(signEnv, "sign-windows", ...params)
  run(buildEnv, "verify-update", ...params)
})
