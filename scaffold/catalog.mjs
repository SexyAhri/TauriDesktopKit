import { createHash } from "node:crypto"
import { readFileSync } from "node:fs"
import { relative, join } from "node:path"

// Fingerprints of the released generator output, never the consumer's current files.
export const firstRelease = JSON.parse(readFileSync(new URL("v1.1.0.json", import.meta.url), "utf8"))
export const catalogPath = "desktop-kit.json"
export const starterFiles = new Set([
  "src/main.tsx", "src/style.css", "src/messages.ts",
  "src-tauri/src/main.rs", "src-tauri/src/clock.rs", "src-tauri/src/exit.rs",
  "src-tauri/src/exit.LICENSE", "src-tauri/permissions/note-actions.toml",
  "src-tauri/permissions/clock-language.toml",
])
export const json = obj => JSON.stringify(obj, null, 2) + "\n"
export const slash = path => path.replaceAll("\\", "/")
export const digest = text => createHash("sha256").update(text.replaceAll("\r\n", "\n")).digest("hex")
export function check(condition, message) {
  if (!condition) throw new Error(message)
}

export function isLegacy(options) {
  return options.tag === "v" + firstRelease.version ||
    options.rev?.toLowerCase() === firstRelease.revision ||
    options["registry-version"] === firstRelease.rust
}

export function rustVersion(options, manifest) {
  return manifest?.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ??
    (isLegacy(options) ? firstRelease.rust : options["registry-version"] ?? null)
}

export function sourceOf(options, dest) {
  if (options.kit) return { mode: "local", path: slash(relative(join(dest, "src-tauri"), options.kit)) }
  if (options.git) return { mode: "git", git: options.git, ...(options.rev ? { rev: options.rev } : { tag: options.tag }) }
  if (options["registry-version"]) return { mode: "registry", version: options["registry-version"] }
  return { mode: "vendor" }
}

export function inventory({ generator, template, window, source, features, files }) {
  const vendor = {}
  const starter = {}
  for (const key of [...files.keys()].sort()) {
    if (key.startsWith("vendor/")) vendor[key] = digest(files.get(key))
    if (starterFiles.has(key)) starter[key] = digest(files.get(key))
  }
  return { schema: 1, generator, template, window, source, features: [...features], vendor, starter }
}
