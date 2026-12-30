// Compile the actual Markdown examples with the same packages as the app.
// The checks never run examples, open windows or make application requests.
import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { dirname, join, resolve } from "node:path"
import { available } from "../scaffold/generate.mjs"

const root = resolve(import.meta.dirname, "..")
const app = join(root, "examples/control-center")
const target = resolve(process.env.CARGO_TARGET_DIR || join(root, "target"))
const cache = join(app, ".cache")
const read = path => readFileSync(join(root, path), "utf8").replaceAll("\r\n", "\n")
mkdirSync(cache, { recursive: true })
const dir = mkdtempSync(join(cache, "guide-"))
const options = { cwd: dir, windowsHide: true, stdio: "inherit", env: { ...process.env, CARGO_TARGET_DIR: target } }

try {
  const rust = [], types = []
  for (const doc of ["DESKTOP", "SERVICES"]) {
    const text = read("docs/" + doc + ".md")
    for (const match of text.matchAll(/^~~~(rust|tsx|ts|json)\n([\s\S]*?)^~~~$/gm)) {
      const [, language, code] = match
      const name = doc.toLowerCase() + "_" + text.slice(0, match.index).split("\n").length
      if (language === "json") {
        JSON.parse(code)
      } else if (language === "rust") {
        const body = /^let /m.test(code)
          ? "fn setup(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {\n" + code + "\nOk(())\n}"
          : code
        rust.push("mod " + name + " {\n" + body + "\n}")
      } else {
        const file = name + "." + language
        writeFileSync(join(dir, file), code)
        types.push(file)
      }
    }
  }
  assert(rust.length && types.length)
  writeFileSync(join(dir, "tsconfig.json"), JSON.stringify({
    extends: "../../tsconfig.json", files: types, include: [],
  }))
  execFileSync(process.execPath, [join(app, "node_modules/typescript/bin/tsc"), "-p", "."], options)

  const path = JSON.stringify(root.replaceAll("\\", "/"))
  const features = JSON.stringify(available)
  writeFileSync(join(dir, "Cargo.toml"), `[package]
name = "kit-guide-examples"
version = "0.0.0"
edition = "2021"
publish = false

[workspace]

[lib]
path = "examples.rs"

[dependencies]
tauri = "2.13"
tauri-desktop-kit = { path = ${path}, features = ${features} }
serde = { version = "1", features = ["derive"] }

[profile.dev]
debug = 0
`)
  copyFileSync(join(root, "Cargo.lock"), join(dir, "Cargo.lock"))
  writeFileSync(join(dir, "examples.rs"), "#![allow(dead_code)]\n" + rust.join("\n"))
  execFileSync("cargo", ["check", "--offline", "--lib"], options)
  console.log("Checked", rust.length, "Rust and", types.length, "TypeScript guide examples")
} finally {
  assert.equal(dirname(dir), cache)
  rmSync(dir, { recursive: true, force: true })
}
