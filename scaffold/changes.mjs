import {
  lstatSync, mkdirSync, readFileSync, readdirSync, renameSync, rmdirSync, unlinkSync, writeFileSync,
} from "node:fs"
import { createHash, randomUUID } from "node:crypto"
import { dirname, join, resolve } from "node:path"
import { catalogPath, check, firstRelease, json, starterFiles } from "./catalog.mjs"
import { vendorFiles } from "./generate.mjs"

// Only paths built into the tool are writable. An edited manifest or history
// cannot turn maintenance into a generic filesystem writer.
const controlled = new Set([
  ...Object.keys(firstRelease.vendor), ...vendorFiles().keys(), ...starterFiles,
  "src-tauri/tauri.conf.json", "src-tauri/Cargo.toml", "package.json", catalogPath,
])
const readable = new Set([...controlled, "src-tauri/Cargo.lock", "package-lock.json", "README.md"])
const cache = ".cache/desktop-kit"
const journalPattern = /^(\d{8})\.json$/
const stamp = text => text === null ? null : createHash("sha256").update(text).digest("hex")
const stat = path => lstatSync(path, { throwIfNoEntry: false })

function directory(root, key, make = false) {
  let path = root
  for (const part of key === "." ? [] : key.split("/")) {
    check(/^[a-zA-Z0-9_.-]+$/.test(part) && ![".", ".."].includes(part), "目录不合法。")
    path = join(path, part)
    const info = stat(path)
    if (!info && make) mkdirSync(path)
    else if (info) check(info.isDirectory() && !info.isSymbolicLink(), "拒绝目录链接或同名文件 " + key)
  }
  return path
}

function readFile(path) {
  const info = stat(path)
  if (!info) return null
  check(info.isFile() && !info.isSymbolicLink() && info.nlink === 1, "拒绝链接或特殊文件 " + path)
  const bytes = readFileSync(path)
  const text = bytes.toString("utf8")
  check(bytes.equals(Buffer.from(text)), "文件不是有效的 UTF-8 文本 " + path)
  return text
}

export function projectRoot(path) {
  const root = resolve(path)
  const info = stat(root)
  check(info?.isDirectory() && !info.isSymbolicLink(), "项目目录不存在或是目录链接。")
  return root
}

export function readProject(root, key) {
  check(readable.has(key), "未知项目文件 " + key)
  directory(root, dirname(key).replaceAll("\\", "/"))
  return readFile(join(root, key))
}

function replace(root, { path, before, after }) {
  check(controlled.has(path), "拒绝修改非受控文件 " + path)
  const file = join(root, path)
  const parent = directory(root, dirname(path).replaceAll("\\", "/"), after !== null)
  check(readFile(file) === before, "写入前文件发生变化 " + path)
  if (after === null) return unlinkSync(file)
  if (before === null) return writeFileSync(file, after, { flag: "wx", flush: true })
  const temp = join(parent, ".kit-" + randomUUID() + ".tmp")
  try {
    writeFileSync(temp, after, { flag: "wx", mode: stat(file).mode, flush: true })
    check(readProject(root, path) === before, "写入前文件发生变化 " + path)
    renameSync(temp, file)
  } finally {
    if (stat(temp)?.isFile()) unlinkSync(temp)
  }
}

function history(root) {
  const folder = directory(root, cache)
  if (!stat(folder)) return []
  return readdirSync(folder).filter(name => journalPattern.test(name)).sort()
}

function snapshot(root, entries) {
  const missing = new Set()
  for (const { path } of entries) {
    const parts = path.split("/").slice(0, -1)
    while (parts.length) {
      if (!stat(join(root, ...parts))) missing.add(parts.join("/"))
      parts.pop()
    }
  }
  return { schema: 1, created: [...missing], entries: entries.map(({ path, before, after }) =>
    ({ path, original: before, expected: stamp(after) })) }
}

function restoreChanges(root, record, partial) {
  check(record?.schema === 1 && Array.isArray(record.entries) && Array.isArray(record.created), "无法识别回滚记录。")
  const changes = []
  const seen = new Set()
  for (const { path, original, expected } of record.entries) {
    check(controlled.has(path) && !seen.has(path) && (typeof original === "string" || original === null),
      "回滚记录含有非法或重复路径 " + path)
    seen.add(path)
    const current = readProject(root, path)
    if (partial && current === original) continue
    check(stamp(current) === expected, "回滚冲突，文件已另行修改 " + path)
    if (current !== original) changes.push({ path, before: current, after: original })
  }
  return changes.reverse()
}

function cleanup(root, record) {
  for (const folder of [...record.created].sort((a, b) => b.length - a.length)) {
    if (!record.entries.some(item => item.path.startsWith(folder + "/"))) continue
    const location = directory(root, folder)
    if (stat(location) && !readdirSync(location).length) rmdirSync(location)
  }
}

function writeAll(root, changes) {
  const written = []
  try {
    for (const change of changes) {
      replace(root, change)
      written.push(change)
    }
  } catch (error) {
    const failures = []
    for (const item of written.reverse()) {
      try { replace(root, { path: item.path, before: item.after, after: item.before }) }
      catch { failures.push(item.path) }
    }
    if (failures.length) throw new Error("写入未完成，请核对回滚记录及文件 " + failures.join(", "), { cause: error })
    throw error
  }
}

function exclusive(root, action) {
  const folder = directory(root, cache, true)
  const ignore = join(folder, ".gitignore")
  if (!stat(ignore)) writeFileSync(ignore, "*\n", { flag: "wx" })
  const lock = join(folder, "write.lock")
  const current = readFile(lock)
  if (current !== null) {
    const pid = Number(current)
    check(Number.isSafeInteger(pid) && pid > 0, "无法识别维护锁。")
    try { process.kill(pid, 0); throw new Error("已有维护命令在运行。") }
    catch (error) {
      if (error.code !== "ESRCH") throw error
      unlinkSync(lock)
    }
  }
  writeFileSync(lock, String(process.pid), { flag: "wx" })
  try { return action(folder) }
  finally { unlinkSync(lock) }
}

export function commit(root, changes) {
  if (!changes.length) return
  for (const { path, before, after } of changes) {
    check(controlled.has(path) && readProject(root, path) === before && (after === null || typeof after === "string"),
      "文件已变化或不受支持 " + path)
  }
  exclusive(root, folder => {
    const pending = join(folder, "pending.json")
    check(!stat(pending), "上次维护未完成，请先执行 rollback。")
    const last = history(root).at(-1)
    const sequence = (last ? Number(last.slice(0, 8)) : 0) + 1
    const journal = join(folder, String(sequence).padStart(8, "0") + ".json")
    const record = snapshot(root, changes)
    writeFileSync(pending, json(record), { flag: "wx", flush: true, mode: 0o600 })
    try {
      writeAll(root, changes)
      renameSync(pending, journal)
    } catch (error) {
      if (changes.every(c => readProject(root, c.path) === c.before)) {
        cleanup(root, record)
        unlinkSync(pending)
      }
      throw error
    }
  })
}

export function rollback(root, preview) {
  function restore(folder) {
    const pending = join(folder, "pending.json")
    const partial = !!stat(pending)
    const name = partial ? "pending.json" : history(root).at(-1)
    check(name, "没有可回滚的维护记录。")
    const journal = join(folder, name)
    const record = JSON.parse(readFile(journal))
    const changes = restoreChanges(root, record, partial)
    if (!preview) {
      writeAll(root, changes)
      cleanup(root, record)
      unlinkSync(journal)
    }
    return changes
  }
  const folder = directory(root, cache)
  check(stat(folder), "没有可回滚的维护记录。")
  return preview ? restore(folder) : exclusive(root, restore)
}
