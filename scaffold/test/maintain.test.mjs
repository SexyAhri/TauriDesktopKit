import assert from "node:assert/strict"
import test from "node:test"
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync,
  symlinkSync, writeFileSync, unlinkSync, linkSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join, resolve } from "node:path"
import { spawnSync } from "node:child_process"
import { generate, packages, version } from "../generate.mjs"
import { maintain } from "../maintain.mjs"
import { inspectDependency } from "../cargo.mjs"
import { catalogPath, digest, firstRelease, json } from "../catalog.mjs"
import { commit, projectRoot } from "../changes.mjs"

const kit = resolve(import.meta.dirname, "../..")
const git = "https://example.invalid/kit.git"
const cargo = "src-tauri/Cargo.toml"
const main = "src-tauri/src/main.rs"
const file = (root, path) => readFileSync(join(root, path), "utf8")
const write = (root, path, text) => writeFileSync(join(root, path), text)
const cmd = (root, command, options = {}, ...names) => maintain(command, root, options, names)
function app(t, options = {}) {
  const parent = resolve(tmpdir())
  const workspace = mkdtempSync(join(parent, "kit-maintain-"))
  t.after(() => {
    assert.equal(dirname(workspace), parent)
    rmSync(workspace, { recursive: true, force: true })
  })
  const path = join(workspace, "studio-notes")
  generate(path, options)
  return path
}

function snapshot(root) {
  const result = {}
  for (const entry of readdirSync(root, { withFileTypes: true, recursive: true })) {
    const path = join(entry.parentPath, entry.name).slice(root.length + 1).replaceAll("\\", "/")
    if (entry.isFile() && !path.startsWith(".cache/")) result[path] = readFileSync(join(root, path)).toString("base64")
  }
  return result
}

test("module preview is read-only, deltas are idempotent and nested rollback restores bytes", t => {
  const root = app(t)
  const initial = snapshot(root)
  const target = ["plugins", "events", "window-state", "single-instance"]
  const preview = cmd(root, "add", { "dry-run": true }, ...target)
  assert.equal(preview.changes.length, 3)
  assert.deepEqual(snapshot(root), initial)
  assert(!existsSync(join(root, ".cache")))
  const change = cmd(root, "add", {}, ...target)
  assert.deepEqual(change.changes, preview.changes)
  assert.match(file(root, main), /WindowState/)
  assert.match(file(root, main), /instance::builder/)
  assert(!cmd(root, "add", {}, ...target).changes.length)
  assert.deepEqual(cmd(root, "doctor").errors, [])
  assert.throws(() => cmd(root, "remove", {}, "preferences"), /必须保留/)
  assert.throws(() => cmd(root, "add", {}, "missing"), /未知模块/)
  cmd(root, "remove", {}, "window-state,single-instance")
  assert.doesNotMatch(file(root, main), /WindowState|instance::builder/)
  cmd(root, "rollback")
  assert.match(file(root, main), /WindowState/)
  cmd(root, "rollback")
  assert.deepEqual(snapshot(root), initial)
  assert.throws(() => cmd(root, "rollback"), /没有可回滚/)
})

test("required tray and widget features cannot be removed", t => {
  for (const template of ["tray", "widget"]) {
    const root = app(t, { template })
    for (const id of ["tray", "single-instance", ...(template === "widget" ? ["overlay"] : [])]) {
      assert.throws(() => cmd(root, "remove", {}, id), /必须保留/)
    }
    assert.throws(() => cmd(root, "upgrade", { vendor: true, git }), /不能/)
    assert(!existsSync(join(root, ".cache")))
  }
})

test("switch source, preserve user files and scripts and restore each step including v1 shim", t => {
  const root = app(t, { template: "widget", window: "native" })
  const pkg = JSON.parse(file(root, "package.json"))
  pkg.scripts.custom = "this-script-must-not-run"
  write(root, "package.json", json(pkg))
  write(root, "src/brand.ts", "my own brand")
  write(root, "src/local.txt", "business")
  write(root, "src/main.tsx", file(root, "src/main.tsx") + "// user\n")
  write(root, "src-tauri/Cargo.lock", "# user lock")
  const before = snapshot(root)
  const steps = [{ git, tag: "v1.1.0" }, { kit }, { "registry-version": "2.0.0" }, { vendor: true }]
  for (const options of steps) {
    const preview = cmd(root, "diff", options)
    assert(preview.changes.length)
    assert.deepEqual(cmd(root, "upgrade", options).changes, preview.changes)
    assert.deepEqual(cmd(root, "doctor").errors, [])
    assert.equal(file(root, "src/local.txt"), "business")
    assert.match(file(root, "src/main.tsx"), /\/\/ user/)
    assert.equal(JSON.parse(file(root, "package.json")).scripts.custom, pkg.scripts.custom)
    assert.equal(file(root, "src-tauri/Cargo.lock"), "# user lock")
    assert.equal(existsSync(join(root, "src-tauri/src/exit.rs")), !!options.git)
    if (options.git) assert.throws(() => cmd(root, "add", {}, "plugins"), /不支持/)
    assert.equal(cmd(root, "diff").changes.length, 0)
  }
  for (const _ of steps) cmd(root, "rollback")
  assert.deepEqual(snapshot(root), before)
})

test("edits to an affected file or an untracked replacement block the whole batch", t => {
  const root = app(t)
  const source = "vendor/tauri-desktop-kit/src/lib.rs"
  write(root, source, "// local modification\n")
  const initial = snapshot(root)
  const report = cmd(root, "upgrade", { git, tag: "v1.1.0" })
  assert.deepEqual(report.conflicts, [source])
  assert.deepEqual(snapshot(root), initial)
  assert.deepEqual(cmd(root, "doctor").modified, [source])
  assert.equal(cmd(root, "upgrade").changes.length, 0)
  assert(!existsSync(join(root, ".cache")))
  write(root, main, "// custom")
  assert.deepEqual(cmd(root, "add", {}, "window-state").conflicts, [main])
  assert(!file(root, cargo).includes("window-state"))
  const other = app(t, { git, rev: "c".repeat(40) })
  mkdirSync(join(other, "vendor/tauri-desktop-kit/src"), { recursive: true })
  write(other, source, "untracked source")
  assert.deepEqual(cmd(other, "upgrade", { vendor: true }).conflicts, [source])
  assert.equal(file(other, source), "untracked source")
})

test("rollback refuses subsequent edits and does not partially revert other changes", t => {
  const root = app(t)
  const before = snapshot(root)
  cmd(root, "add", {}, "plugins")
  const after = file(root, cargo)
  write(root, cargo, after + "# user edit\n")
  const edited = snapshot(root)
  assert.throws(() => cmd(root, "rollback"), /回滚冲突/)
  assert.deepEqual(snapshot(root), edited)
  write(root, cargo, after)
  assert(cmd(root, "rollback", { "dry-run": true }).changes.length)
  assert.equal(file(root, cargo), after)
  cmd(root, "rollback")
  assert.deepEqual(snapshot(root), before)
})

test("links, unknown paths and stale write plans never modify another file", t => {
  const root = app(t)
  const outside = join(dirname(root), "separate")
  mkdirSync(outside)
  const target = join(outside, "Cargo.toml")
  writeFileSync(target, "outside")
  assert.throws(() => commit(root, [{ path: "../separate/Cargo.toml", before: "outside", after: null }]))
  assert.throws(() => commit(root, [{ path: cargo, before: "obsolete", after: null }]))
  const folder = join(root, "src-tauri")
  renameSync(folder, join(root, "original"))
  symlinkSync(outside, folder, process.platform === "win32" ? "junction" : "dir")
  assert.throws(() => cmd(root, "doctor"), /链接/)
  assert.throws(() => projectRoot(folder))
  unlinkSync(folder)
  renameSync(join(root, "original"), folder)
  unlinkSync(join(root, cargo))
  linkSync(target, join(root, cargo))
  assert.throws(() => cmd(root, "doctor"), /链接/)
  assert.equal(readFileSync(target, "utf8"), "outside")
})

test("journal and manifest cannot write arbitrary project files", t => {
  const root = app(t)
  cmd(root, "add", {}, "plugins")
  const path = ".cache/desktop-kit/00000001.json"
  const journal = JSON.parse(file(root, path))
  journal.entries.push({ path: "public/mark.svg", original: "replaced", expected: digest(file(root, "public/mark.svg")) })
  write(root, path, json(journal))
  const before = snapshot(root)
  assert.throws(() => cmd(root, "rollback"), /非法/)
  assert.deepEqual(snapshot(root), before)
  const catalog = JSON.parse(file(root, catalogPath))
  catalog.vendor["vendor/../../x"] = "invalid"
  write(root, catalogPath, json(catalog))
  assert.throws(() => cmd(root, "upgrade", { kit }), /未知项目文件/)
})

test("recognized release fingerprints never trust local release numbers alone", t => {
  const root = app(t)
  unlinkSync(join(root, catalogPath))
  write(root, "README.md", "由 create-tauri-desktop-kit 1.1.0 生成。模板为 desktop，应用标识为 dev.test.notes。")
  const source = "vendor/tauri-desktop-kit/src/lib.rs"
  write(root, source, "local patch")
  const before = snapshot(root)
  assert(cmd(root, "upgrade").conflicts.includes(source))
  assert.deepEqual(snapshot(root), before)
  assert(firstRelease.features.includes("downloads"))
  assert(!firstRelease.features.includes("plugins"))
})

test("upgrade previews a documented old Rust requirement and rollback restores the host", t => {
  const root = app(t, { git, tag: "v1.1.0" })
  const original = file(root, cargo).replace('tag = "v1.1.0"', 'tag = "v1.1.0", version = "0.1"')
  write(root, cargo, original)
  const before = snapshot(root)
  const preview = cmd(root, "diff", { vendor: true })
  assert.deepEqual(preview.requirement, { from: "0.1", to: version.split(".").slice(0, 2).join(".") })
  assert.deepEqual(snapshot(root), before)
  assert.deepEqual(cmd(root, "upgrade", { vendor: true }).changes, preview.changes)
  assert.equal(cmd(root, "version").requirement, preview.requirement.to)
  assert.deepEqual(cmd(root, "doctor").errors, [])
  assert.equal(cmd(root, "diff").changes.length, 0)
  cmd(root, "rollback")
  assert.deepEqual(snapshot(root), before)
})

test("a path version constraint is checked even when the path stays the same", t => {
  const root = app(t)
  const original = file(root, cargo)
  const withVersion = range => original.replace('tauri-desktop-kit = {', 'tauri-desktop-kit = { version = "' + range + '",')
  write(root, cargo, withVersion("=0.1.0"))
  const before = snapshot(root)
  assert(cmd(root, "doctor").errors.some(line => line.includes("=0.1.0")))
  const report = cmd(root, "upgrade")
  assert(report.conflicts.some(path => path.includes(cargo)))
  assert.deepEqual(snapshot(root), before)
  const major = version.split(".")[0]
  for (const range of ["*", major, "^" + major + ".0", "~" + version, "=" + version, major + ".*"]) {
    write(root, cargo, withVersion(range))
    assert.deepEqual(cmd(root, "doctor").errors, [])
    assert.deepEqual(cmd(root, "diff").conflicts, [])
    assert.equal(cmd(root, "upgrade").changes.length, 0)
    assert.equal(file(root, cargo), withVersion(range))
  }
  write(root, cargo, withVersion(">=1, <4"))
  assert(cmd(root, "doctor").warnings.some(line => line.includes(">=1, <4")))
  assert.equal(cmd(root, "upgrade").changes.length, 0)
})

test("an in-place upgrade changes only the version value in a commented path table", t => {
  const root = app(t)
  const manifest = "vendor/tauri-desktop-kit/Cargo.toml"
  const data = "vendor/versions.json"
  const catalog = JSON.parse(file(root, catalogPath))
  const versions = JSON.parse(file(root, data))
  versions.rust["tauri-desktop-kit"] = firstRelease.rust
  write(root, data, json(versions))
  write(root, manifest, file(root, manifest).replace('version = "' + version + '"', 'version = "' + firstRelease.rust + '"'))
  for (const path of [manifest, data]) catalog.vendor[path] = digest(file(root, path))
  write(root, catalogPath, json(catalog))
  const table = '[dependencies.tauri-desktop-kit]\r\npath = "../vendor/tauri-desktop-kit"\r\n' +
    'version = "^0.1.0" # host constraint\r\nfeatures = ["preferences"]\r\n'
  write(root, cargo, table)
  const preview = cmd(root, "diff")
  assert.deepEqual(preview.requirement, { from: "^0.1.0", to: "^" + version })
  assert.deepEqual(cmd(root, "upgrade").changes, preview.changes)
  assert.equal(file(root, cargo), table.replace("^0.1.0", "^" + version))
  assert.deepEqual(cmd(root, "doctor").errors, [])
  cmd(root, "rollback")
  assert.equal(file(root, cargo), table)
})

test("custom pins cannot silently disappear during source changes", t => {
  const root = app(t, { git, tag: "v1.1.0" })
  const original = file(root, cargo).replace('tag = "v1.1.0"', 'tag = "v1.1.0", version = "=0.1.0"')
  write(root, cargo, original)
  const before = snapshot(root)
  assert(cmd(root, "upgrade", { vendor: true }).conflicts.some(path => path.includes("=0.1.0")))
  assert.deepEqual(snapshot(root), before)
  cmd(root, "upgrade", { git, rev: "c".repeat(40) })
  assert.equal(cmd(root, "version").requirement, "=0.1.0")
  assert.match(file(root, cargo), /version = "=0\.1\.0"/)
})

test("doctor detects a stale npm link target even at the same path", t => {
  const root = app(t)
  const lock = { packages: { "": JSON.parse(file(root, "package.json")) } }
  for (const name of packages) {
    const id = "@tauri-desktop-kit/" + name
    const resolved = "vendor/packages/" + name
    lock.packages["node_modules/" + id] = { link: true, resolved }
    lock.packages[resolved] = { name: id, version }
  }
  function npmWarnings() {
    write(root, "package-lock.json", json(lock))
    return cmd(root, "doctor").warnings.filter(line => line.includes("package-lock.json"))
  }
  assert.deepEqual(npmWarnings(), [])
  lock.packages["vendor/packages/react-ui"].version = "0.5.0"
  assert.equal(npmWarnings().length, 1)
  lock.packages["vendor/packages/react-ui"].version = version
  lock.packages["node_modules/@tauri-desktop-kit/react-ui"].resolved = "vendor/packages/theme"
  assert.equal(npmWarnings().length, 1)
})

test("TOML preserves comments, default-features and unrelated dependencies with CRLF", () => {
  const source = "[dependencies.tauri-desktop-kit]\r\npath = \"../vendor/tauri-desktop-kit\" # kit\r\ndefault-features = false\r\nfeatures = [\r\n  \"tray\",\r\n]\r\n\r\n[features]\r\nhost = []\r\n"
  const dep = inspectDependency(source, kit)
  const text = dep.edit(["tray", "events"], { git, tag: "v2.0.0" })
  const updated = inspectDependency(text, kit)
  assert.deepEqual(updated.features, ["tray", "events"])
  assert.deepEqual(updated.source, { mode: "git", git, tag: "v2.0.0" })
  assert(text.includes("# kit"))
  assert(text.endsWith("[features]\r\nhost = []\r\n"))
  assert(text.includes("default-features = false"))
  assert.throws(() => inspectDependency(source + source, kit), /唯一/)
  assert.throws(() => inspectDependency(source.replace("path", "workspace"), kit), /未知/)
  assert.throws(() => inspectDependency(source.replace("path", "git"), kit), /--git/)
})

test("public CLI reports machine-readable plans and non-zero conflicts", t => {
  const root = app(t)
  const run = (...args) => spawnSync(process.execPath, [join(kit, "scaffold/cli.mjs"), ...args, "--json"], {
    cwd: root, windowsHide: true, timeout: 20000, encoding: "utf8",
  })
  assert.deepEqual(JSON.parse(run("doctor").stdout).errors, [])
  assert.equal(JSON.parse(run("version").stdout).template, "desktop")
  assert.equal(JSON.parse(run("add", "events", "--dry-run").stdout).preview, true)
  assert.equal(run("add", "--features", "events,plugins").status, 0)
  assert.equal(run("remove", "plugins").status, 0)
  write(root, main, "custom")
  const result = run("add", "window-state")
  assert.equal(result.status, 2)
  assert.deepEqual(JSON.parse(result.stdout).conflicts, [main])
  assert.equal(run("add", "unknown").status, 1)
})
