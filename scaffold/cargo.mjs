import { join, resolve } from "node:path"
import { check, sourceOf } from "./catalog.mjs"
import { dependency } from "./generate.mjs"

// A narrow TOML editor. Only edit the dependency itself. Reject ambiguous
// definitions and unsupported TOML instead of serializing the whole host file.
const header = /^[ \t]*\[\[?([^\]\r\n]+)\]\]?[ \t]*(?:#[^\r\n]*)?\r?$/gm
const inline = /^[ \t]*tauri-desktop-kit[ \t]*=[ \t]*\{([^{}]*)\}[ \t]*(?:#[^\r\n]*)?\r?$/gm
const supported = new Set(["path", "git", "tag", "rev", "version", "features", "default-features", "optional"])
const formatFeatures = list => JSON.stringify(list).replaceAll('","', '", "')
const sourceKeys = new Set(["path", "git", "tag", "rev", "version"])

// Limit automatic decisions to simple, stable Cargo requirements. Comparators,
// compound ranges and prereleases need a real Cargo resolution by the host.
export function acceptsVersion(requirement, version) {
  if (!requirement) return true
  if (!version || !/^\d+\.\d+\.\d+$/.test(version)) return null
  const range = requirement.trim()
  if (range === "*") return true
  const match = /^([=~^]?)\s*(\d+(?:\.\d+){0,2})(\.\*)?$/.exec(range)
  if (!match) return null
  const [, operator, numbers, wildcard] = match
  const min = numbers.split(".").map(Number)
  const actual = version.split(".").map(Number)
  if (wildcard && (operator || min.length === 3)) return null
  if (operator === "=" || wildcard) return min.every((n, i) => n === actual[i])
  // Cargo's default caret range fixes the leftmost non-zero component
  // and all components to its left. A tilde fixes at most major and minor.
  const first = min.findIndex(n => n > 0)
  const fixed = operator === "~" ? Math.min(min.length, 2) : first < 0 ? min.length : first + 1
  if (!min.slice(0, fixed).every((n, i) => n === actual[i])) return false
  for (let i = fixed; i < min.length; i++) {
    if (actual[i] !== min[i]) return actual[i] > min[i]
  }
  return true
}

function locate(text) {
  const sections = [...text.matchAll(header)]
  const matches = []
  for (const [i, section] of sections.entries()) {
    const start = section.index + section[0].length
    const end = sections[i + 1]?.index ?? text.length
    if (section[1] === "dependencies.tauri-desktop-kit") {
      matches.push({ start, end, table: true })
    } else if (section[1] === "dependencies") {
      for (const line of text.slice(start, end).matchAll(inline)) {
        const offset = start + line.index + line[0].indexOf("{") + 1
        matches.push({ start: offset, end: offset + line[1].length, table: false })
      }
    }
  }
  check(matches.length === 1, "需要唯一的 [dependencies] 内联 tauri-desktop-kit 依赖或 [dependencies.tauri-desktop-kit] 表。")
  return matches[0]
}

function tokenize(body, table) {
  const token = /([a-zA-Z0-9_-]+)[ \t]*=[ \t]*("(?:\\.|[^"\\\r\n])*"|'[^'\r\n]*'|true|false|\[[^\]]*\])/y
  const separator = table ? /(?:[ \t]*(?:#[^\r\n]*)?(?:\r?\n|$))+/y : /\s*(?:,|$)\s*/y
  let pos = table ? 0 : body.match(/^\s*/)[0].length
  const fields = new Map()
  if (table) {
    const blank = /(?:[ \t]*(?:#[^\r\n]*)?\r?\n)*[ \t]*/
    pos = body.match(blank)[0].length
  }
  while (pos < body.length) {
    token.lastIndex = pos
    const match = token.exec(body)
    check(match, "无法安全解析底座依赖，请检查 TOML 写法。")
    const [, key, raw] = match
    check(supported.has(key) && !fields.has(key), "底座依赖含有未知或重复字段 " + key)
    let value
    try {
      value = raw.startsWith("'") ? raw.slice(1, -1) :
        JSON.parse(key === "features" ? raw.replace(/,\s*\]$/, "]") : raw)
    } catch { throw new Error("无法安全解析 Cargo 字段 " + key) }
    fields.set(key, { key, value, start: pos, valueStart: token.lastIndex - raw.length, end: token.lastIndex })
    separator.lastIndex = token.lastIndex
    check(separator.exec(body), "底座依赖字段分隔符无效。")
    pos = separator.lastIndex
    if (table) pos += body.slice(pos).match(/^[ \t]*/)[0].length
  }
  return fields
}

export function inspectDependency(text, root) {
  const { start, end, table } = locate(text)
  const body = text.slice(start, end)
  const fields = tokenize(body, table)
  const get = name => fields.get(name)?.value
  const features = get("features") ?? []
  check(Array.isArray(features) && features.every(name => typeof name === "string" && /^[\w-]+$/.test(name)),
    "需要字符串数组形式的 Cargo features。")
  for (const key of sourceKeys) {
    if (fields.has(key)) check(typeof get(key) === "string" && get(key).length, "依赖来源字段格式错误 " + key)
  }
  check(!(get("git") && get("path")) && (get("git") || (!get("rev") && !get("tag"))), "底座来源有冲突。")
  const options = {}
  if (get("path")) {
    const kit = resolve(root, "src-tauri", get("path"))
    if (kit !== join(root, "vendor", "tauri-desktop-kit")) options.kit = kit
  } else if (get("git")) {
    Object.assign(options, { git: get("git"), tag: get("tag"), rev: get("rev") })
    dependency(options, root)
  } else {
    check(/^=\d+\.\d+\.\d+$/.test(get("version")), "注册表来源需要 =x.y.z 精确版本。")
    options["registry-version"] = get("version").slice(1)
  }
  const source = sourceOf(options, root)
  const requirement = source.mode === "registry" ? undefined : get("version")
  function edit(next, requested, constraint = requirement) {
    const changed = JSON.stringify(features) !== JSON.stringify(next)
    const newSource = JSON.stringify(sourceOf(requested, root)) !== JSON.stringify(source)
    if (!changed && !newSource && constraint === requirement) return text
    const eol = text.includes("\r\n") ? "\r\n" : "\n"
    const keep = constraint && !requested["registry-version"]
    const spec = newSource ? dependency(requested, root).spec +
      (keep ? ", version = " + JSON.stringify(constraint) : "") : null
    let updated = body
    if (newSource && !table) {
      const rest = [...fields.values()].filter(field => !sourceKeys.has(field.key) && field.key !== "features")
        .map(field => body.slice(field.start, field.end))
      updated = " " + [spec, ...rest, "features = " + formatFeatures(next)].join(", ") + " "
    } else {
      const changes = []
      if (newSource) {
        const entries = [...fields.values()].filter(field => sourceKeys.has(field.key))
        const keys = tokenize(spec, false)
        const specLines = [...keys.values()].map(field => spec.slice(field.start, field.end)).join(eol)
        entries.forEach((field, i) => changes.push({ from: field.start, to: field.end, replacement: i === 0 ? specLines : "" }))
      } else if (constraint !== requirement) {
        const field = fields.get("version")
        check(field && constraint, "找不到要修改的 Cargo 版本限制。")
        changes.push({ from: field.valueStart, to: field.end, replacement: JSON.stringify(constraint) })
      }
      if (changed) {
        const field = fields.get("features")
        if (field) changes.push({ from: field.valueStart, to: field.end, replacement: formatFeatures(next) })
        else updated = updated.trimEnd() + (table ? eol : ", ") + "features = " + formatFeatures(next) + (table ? eol : " ")
      }
      for (const { from, to, replacement } of changes.sort((a, b) => b.from - a.from)) {
        updated = updated.slice(0, from) + replacement + updated.slice(to)
      }
    }
    const result = text.slice(0, start) + updated + text.slice(end)
    const actual = inspectDependency(result, root)
    check(JSON.stringify(actual.features) === JSON.stringify(next) &&
      actual.requirement === (keep ? constraint : undefined) &&
      JSON.stringify(actual.source) === JSON.stringify(sourceOf(requested, root)), "无法确认新的底座依赖。")
    return result
  }
  return { features, options, source, requirement, edit }
}
