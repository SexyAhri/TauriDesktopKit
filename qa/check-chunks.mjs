// Structural checks run on CI without an interactive desktop. Use the same
// Vite config as the app, without writing profiling artifacts into dist/.
import assert from "node:assert/strict"
import { createRequire } from "node:module"
import { basename, join, resolve } from "node:path"
import { pathToFileURL } from "node:url"

const app = resolve(import.meta.dirname, "../examples/control-center")
process.chdir(app)
const vite = createRequire(join(app, "package.json")).resolve("vite")
const { build } = await import(pathToFileURL(vite))
const { output } = await build({ logLevel: "warn", build: { write: false } })
const chunks = output.filter(item => item.type === "chunk")
const byFile = new Map(chunks.map(chunk => [chunk.fileName, chunk]))
const entry = chunks.find(chunk => chunk.isEntry)
assert(entry, "Missing application entry point")
const pages = ["About", "Downloads", "Logs", "Overlay", "Sound", "TextTools"]

function dynamic(name) {
  const file = name + ".tsx"
  const chunk = chunks.find(chunk => chunk.isDynamicEntry && basename(chunk.facadeModuleId || "") === file)
  assert(chunk, "Expected a dynamic entry for " + file)
  return chunk
}

function check(name, required, excluded) {
  const graph = new Set([entry, dynamic(name)])
  for (const chunk of graph) {
    for (const key of chunk.imports) {
      const dependency = byFile.get(key)
      assert(dependency, "Missing static dependency " + key)
      graph.add(dependency)
    }
  }
  const sources = [...graph].flatMap(chunk => Object.keys(chunk.modules)).map(key => key.replaceAll("\\", "/"))
  const includes = module => sources.some(file => file.endsWith("/src/" + module))
  for (const file of required) assert(includes(file), name + " must include " + file)
  for (const file of excluded) assert(!includes(file), name + " must not load " + file)
  const bytes = [...graph].reduce((sum, chunk) => sum + Buffer.byteLength(chunk.code), 0)
  console.log(name, graph.size, "JS files,", bytes, "bytes before compression")
  return bytes
}

pages.forEach(dynamic)
const common = ["useSound.ts", "Updates.tsx", ...pages.map(name => name + ".tsx")]
const main = check("App", ["Preferences.tsx"], [...common, "ClockFace.tsx", "LogWindow.tsx"])
const logs = check("LogWindow", ["Logs.tsx"], [...common.filter(name => name !== "Logs.tsx"),
  "App.tsx", "Preferences.tsx", "ClockFace.tsx"])
const clock = check("ClockFace", ["ClockFace.tsx", "Vista.tsx"], [...common, "App.tsx", "Preferences.tsx",
  "Titlebar.tsx", "LogWindow.tsx"])
assert(clock < Math.min(main, logs) * 0.7, "The clock should not load the desktop controls")
