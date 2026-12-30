import assert from "node:assert/strict"
import { randomUUID } from "node:crypto"
import { mkdir, mkdtemp, readFile, rm } from "node:fs/promises"
import { spawnSync } from "node:child_process"
import { join, resolve } from "node:path"

// Test signing uses a new disposable identity for each run. The private key is
// available to the CLI signer only, never to npm, cargo or the app under test.
export async function withTestKey(test) {
  const app = resolve(import.meta.dirname, "../examples/control-center")
  const target = resolve(process.env.CARGO_TARGET_DIR || "target")
  await mkdir(target, { recursive: true })
  const folder = await mkdtemp(join(target, "qa-signing-"))
  const key = join(folder, "test.key")
  const environment = Object.fromEntries(Object.entries(process.env).filter(([key]) =>
    !/^(TAURI_SIGNING_|DESKTOP_KIT_UPDATE_|TAURI_CONFIG$)/i.test(key)))
  const password = randomUUID()
  const signer = (env, ...args) => {
    const proc = spawnSync(process.execPath, [join(app, "node_modules/@tauri-apps/cli/tauri.js"), "signer", ...args],
      { cwd: app, env, stdio: "ignore", windowsHide: true, timeout: 30000 })
    assert.equal(proc.status, 0, "Could not create the temporary signing fixture")
  }
  try {
    signer(environment, "generate", "--ci", "--write-keys", key, "--password", password)
    const pubkey = (await readFile(key + ".pub", "utf8")).trim()
    const buildEnv = { ...environment, DESKTOP_KIT_UPDATE_PUBLIC_KEY: pubkey }
    const signEnv = { ...buildEnv, TAURI_SIGNING_PRIVATE_KEY_PATH: key, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password }
    return await test({ folder, pubkey, buildEnv, signEnv, sign: (...args) => signer(signEnv, "sign", ...args) })
  } finally {
    assert.equal(resolve(folder, ".."), target)
    await rm(folder, { recursive: true, force: true })
  }
}
