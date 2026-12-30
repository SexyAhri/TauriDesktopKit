// Exercise a real release, not a fixture generated from today's template.
// Use --desktop only in an interactive Windows session after npm ci --prefix qa.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { createHash, randomUUID } from "node:crypto"
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { version } from "../scaffold/generate.mjs"
import { firstRelease } from "../scaffold/catalog.mjs"

const [dist, directory, ...flags] = process.argv.slice(2)
assert(dist && directory && flags.every(arg => arg === "--desktop"),
  "Usage: node qa/check-migration.mjs <distribution> <new workspace> [--desktop]")
assert.equal(process.platform, "win32")
const root = resolve(import.meta.dirname, "..")
const work = resolve(directory)
const source = join(work, "old")
const packed = join(work, "package")
const project = join(work, "kit-migration")
const identifier = "dev.kit.qa.migration"
const profile = "kit-qa-migration-" + randomUUID()
const target = resolve(process.env.CARGO_TARGET_DIR || join(root, "target"))
const env = { ...process.env, CARGO_TARGET_DIR: target,
  TAURI_CONFIG: JSON.stringify({ app: { appDirectoriesOverride: profile } }) }
const options = { cwd: project, windowsHide: true, env, encoding: "utf8", timeout: 900000 }
const run = (file, args, cwd = project) => execFileSync(file, args, { ...options, cwd, stdio: "inherit" })
const cli = (command, ...args) => JSON.parse(execFileSync(process.execPath, [
  join(packed, "scaffold/cli.mjs"), command, project, "--json", ...args,
], options))
const file = path => readFileSync(join(project, path), "utf8")
const write = (path, text) => writeFileSync(join(project, path), text)
const read = path => JSON.parse(file(path))

// Skip generated folders before traversal. In particular, don't follow npm links.
function snapshot() {
  const files = {}
  function visit(prefix) {
    for (const item of readdirSync(join(project, prefix), { withFileTypes: true })) {
      const name = prefix + item.name
      if ([".cache", "node_modules", "dist", "src-tauri/gen", "src-tauri/target",
        "src-tauri/Cargo.lock", "package-lock.json"].includes(name)) continue
      if (item.isDirectory()) visit(name + "/")
      else {
        assert(item.isFile(), name)
        files[name] = createHash("sha256").update(readFileSync(join(project, name))).digest("hex")
      }
    }
  }
  visit("")
  return files
}

mkdirSync(work)
mkdirSync(source)
// The exact release object is enough, including in forks without a local tag.
const revision = firstRelease.revision
assert.match(revision, /^[a-f0-9]{40}$/)
assert.equal(execFileSync("git", ["cat-file", "-t", revision],
  { ...options, cwd: process.cwd() }).trim(), "commit", "The original v1.1.0 commit must be available")
const archive = join(work, "baseline.tar")
run("git", ["archive", "--format=tar", "-o", archive, revision], process.cwd())
run("tar", ["-xf", archive, "-C", source], work)
run("tar", ["-xzf", resolve(dist, "create-tauri-desktop-kit-" + version + ".tgz"), "-C", work], work)
run(process.execPath, [join(source, "scaffold/cli.mjs"), project, "--yes", "--template", "widget",
  "--identifier", identifier, "--features", "window-state"], work)
const manifest = "src-tauri/Cargo.toml"
write(manifest, file(manifest).replace('path = "../vendor/tauri-desktop-kit"', '$&, version = "0.1"'))
write("src/brand.ts", file("src/brand.ts") + "// Business code must survive upgrades and rollback.\n")
const before = snapshot()
assert.equal(cli("version").requirement, "0.1")
assert.equal(cli("version").generator, firstRelease.version)

async function build(stage, expected) {
  console.log("Checking", stage)
  run("pwsh.exe", ["-NoProfile", "-NonInteractive", "-Command",
    "$ErrorActionPreference='Stop'; $PSNativeCommandUseErrorActionPreference=$true; " +
    "npm.cmd install --prefer-offline --no-audit --no-fund; npm.cmd run build"])
  run("cargo", ["build", "--manifest-path", manifest])
  run("cargo", ["tree", "--locked", "--manifest-path", manifest, "-p", "tauri-desktop-kit", "--depth", "0"])
  const report = cli("doctor")
  assert.equal(report.rust, expected)
  assert.equal(report.locked, expected)
  assert.deepEqual(report.errors, [])
  assert.deepEqual(report.warnings.filter(text => !text.includes("v1.1.0")), [])
  assert.equal(read("src-tauri/tauri.conf.json").identifier, identifier)
  assert.equal(read("package.json").version, "0.1.0")
  assert.equal(snapshot()["src/brand.ts"], before["src/brand.ts"])
  if (flags.includes("--desktop")) {
    const { verify } = await import("./migration-desktop.mjs")
    await verify(join(target, "debug/kit-migration.exe"), identifier, work, profile, stage)
  }
}

function change(command, ...args) {
  const original = snapshot()
  const locks = () => [file("package-lock.json"), file("src-tauri/Cargo.lock")]
  const previous = locks()
  const preview = command === "rollback" ? cli(command, "--dry-run") : cli("diff", ...args)
  assert.deepEqual(snapshot(), original)
  assert(preview.changes.length)
  assert.deepEqual(preview.conflicts, [])
  assert.deepEqual(cli(command, ...args).changes, preview.changes)
  assert.deepEqual(locks(), previous)
  if (command === "upgrade") assert.deepEqual(cli("diff", ...args).changes, [])
}

await build("original", firstRelease.rust)
assert.deepEqual(snapshot(), before)
change("upgrade")
assert.notEqual(cli("version").requirement, "0.1")
const baseOnly = snapshot()
for (const key of ["src/main.tsx", "src-tauri/src/main.rs", "src-tauri/tauri.conf.json"]) {
  assert.equal(baseOnly[key], before[key])
}
await build("base", version)
change("upgrade", "--refresh-template")
assert(existsSync(join(project, "src/messages.ts")))
await build("template", version)
change("rollback")
assert.deepEqual(snapshot(), baseOnly)
change("rollback")
assert.deepEqual(snapshot(), before)
await build("restored", firstRelease.rust)
assert.deepEqual(snapshot(), before)
console.log("Restored", Object.keys(before).length, "source files after two upgrades and two rollbacks")
