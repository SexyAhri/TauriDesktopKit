// Source and distribution must describe the same release. No npm installation required.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { readFileSync, readdirSync } from "node:fs"
import { join, relative, resolve } from "node:path"
import { packages, renderProject, vendorFiles, version } from "../scaffold/generate.mjs"

const root = resolve(import.meta.dirname, "..")
const read = file => readFileSync(join(root, file), "utf8").replaceAll("\r\n", "\n")
const json = file => JSON.parse(read(file))
const app = "examples/control-center/"
const prefix = "@tauri-desktop-kit/"
const cargoVersion = file => read(file).match(/^version\s*=\s*"([^"]+)"/m)?.[1]
const cargoLock = read("Cargo.lock").split("[[package]]\n")
const npmLock = json(app + "package-lock.json")
const config = json(app + "src-tauri/tauri.conf.json")
const frontend = json(app + "package.json")

assert.match(version, /^(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/)
for (const [crate, file] of [["tauri-desktop-kit", "Cargo.toml"], ["desktop-kit-demo", app + "src-tauri/Cargo.toml"]]) {
  assert.equal(cargoVersion(file), version, file)
  const entries = cargoLock.filter(entry => entry.startsWith('name = "' + crate + '"\n'))
  assert.equal(entries.length, 1, crate + " in Cargo.lock")
  assert.equal(entries[0].split("\n")[1], 'version = "' + version + '"', crate + " in Cargo.lock")
}
assert.equal(config.version, version, "tauri.conf.json")
assert.equal(config.app.withGlobalTauri, undefined, "QA global must stay disabled")
assert.equal(config.app.appDirectoriesOverride, undefined, "Do not publish a test profile")
assert.equal(config.plugins?.updater, undefined, "Inject a release update source only at build time")
assert.equal(frontend.version, version, "Control center package.json")
assert.equal(npmLock.version, version, "Control center lockfile")
assert.equal(npmLock.packages[""].version, version, "Control center lockfile root")
assert.deepEqual(readdirSync(join(root, "packages"), { withFileTypes: true })
  .filter(item => item.isDirectory()).map(item => item.name).sort(), [...packages].sort())

const expected = { generator: version, rust: { "tauri-desktop-kit": version }, npm: {} }
for (const name of packages) {
  const id = prefix + name
  const path = "../../packages/" + name
  const pkg = json("packages/" + name + "/package.json")
  assert.equal(pkg.name, id)
  assert.equal(pkg.version, version, id)
  assert.equal(pkg.license, "MIT", id)
  for (const [key, requirement] of Object.entries(pkg.peerDependencies ?? {})) {
    if (key.startsWith(prefix)) assert.equal(requirement, "^" + version, id + " peer " + key)
  }
  assert.equal(frontend.dependencies[id], "file:" + path)
  assert.equal(npmLock.packages[""].dependencies[id], "file:" + path)
  assert.equal(npmLock.packages["node_modules/" + id].resolved, path)
  assert.equal(npmLock.packages[path].version, version, id + " lock")
  assert.deepEqual(npmLock.packages[path].peerDependencies, pkg.peerDependencies, id + " locked peers")
  expected.npm[id] = version
}

const files = vendorFiles()
assert.deepEqual(JSON.parse(files.get("vendor/versions.json")), expected)
if (process.argv[3]) {
  const entries = execFileSync("tar", ["-tf", resolve(process.argv[3])], { encoding: "utf8", windowsHide: true })
    .trimEnd().split(/\r?\n/)
  const included = [
    "package.json", "LICENSE", "README.md", "docs/CREATE.md",
    ...["package.json", "tsconfig.json", "vite.config.ts"].map(path => app + path),
    "scaffold/v1.1.0.json",
    ...readdirSync(join(root, "scaffold")).filter(file => file.endsWith(".mjs")).map(file => "scaffold/" + file),
    ...readdirSync(join(root, "scaffold/templates")).filter(file => file.endsWith(".tpl")).map(file => "scaffold/templates/" + file),
    ...[...files.keys()].filter(key => !key.endsWith("/LICENSE") && key !== "vendor/versions.json")
      .map(key => key.replace(/^vendor\/(tauri-desktop-kit\/)?/, "")),
  ]
  assert.deepEqual(entries.sort(), included.map(key => "package/" + key).sort(), "Unexpected CLI archive contents")
}
const host = renderProject(join(root, "release-test")).files
for (const key of ["package.json", "src-tauri/tauri.conf.json"]) {
  assert.equal(JSON.parse(host.get(key)).version, "0.1.0", "Independent host " + key)
}
assert.match(host.get("src-tauri/Cargo.toml"), /^version = "0\.1\.0"$/m)
if (process.argv[2]) {
  const exported = resolve(process.argv[2])
  const contents = []
  for (const entry of readdirSync(exported, { recursive: true, withFileTypes: true })) {
    if (entry.isDirectory()) continue
    const path = join(entry.parentPath, entry.name)
    const key = relative(exported, path).replaceAll("\\", "/")
    assert(entry.isFile() && files.has(key), "Unexpected vendor entry " + key)
    assert(readFileSync(path).equals(Buffer.from(files.get(key))), "Mismatched vendor file " + key)
    contents.push(key)
  }
  assert.deepEqual(contents.sort(), [...files.keys()].sort())
}
console.log("Verified", version, "with", packages.length, "frontend packages and", files.size, "vendor files")
