import { join, relative, resolve } from "node:path"
import { catalogPath, check, digest, firstRelease, isLegacy, json, slash, sourceOf } from "./catalog.mjs"
import { acceptsVersion } from "./cargo.mjs"
import { commit, projectRoot, rollback } from "./changes.mjs"
import { available, packages, renderProject, version } from "./generate.mjs"
import { cargoPath, configPath, doctor, inspect, mainPath, parse, validateFeatures, versionInfo } from "./project.mjs"

const sources = ["kit", "git", "registry-version", "rev", "tag", "vendor"]
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
const normalize = value => value?.replaceAll("\r\n", "\n") ?? null
const fileAction = ({ before, after }) => before === null ? "add" : after === null ? "remove" : "update"

function requestedSource(project, opts) {
  if (!sources.some(key => opts[key] !== undefined)) return project.dep.options
  check(!opts.vendor || sources.every(key => key === "vendor" || opts[key] === undefined),
    "--vendor 不能与其它来源参数同时使用。")
  const next = { kit: opts.kit, git: opts.git, "registry-version": opts["registry-version"], tag: opts.tag, rev: opts.rev }
  if (!next.git && (next.tag || next.rev)) next.git = project.dep.options.git
  return next
}

function render(project, source, features) {
  const { template, window } = project.catalog
  // Only framework files and explicitly managed template entries are consumed.
  // Never copy this temporary identity, icons or app-level configuration.
  const { files, rust } = renderProject(project.root, {
    ...source, template, window, name: "kit-preview", title: "Kit Preview", identifier: "dev.kit.preview",
    features: features.join(","),
  })
  return { files, rust, catalog: parse(files.get(catalogPath), catalogPath) }
}

function hostJSON(original, value) {
  const indent = original.match(/\n([ \t]+)"/)?.[1] ?? "  "
  const eol = original.includes("\r\n") ? "\r\n" : "\n"
  return (original.startsWith("\uFEFF") ? "\uFEFF" : "") +
    JSON.stringify(value, null, indent).replaceAll("\n", eol) + (original.endsWith("\n") ? eol : "")
}

function frontendSource(root, source, name) {
  if (source.mode !== "local") return "file:vendor/packages/" + name
  const base = resolve(root, "src-tauri", source.path)
  return "file:" + slash(relative(root, join(base, "packages", name)))
}

function plan(project) {
  const changes = []
  const conflicts = []
  function change(path, after) {
    const before = project.read(path)
    if (normalize(before) !== normalize(after)) changes.push({ path, before, after })
  }
  function managed(previous, next, files) {
    for (const path of new Set([...Object.keys(previous), ...Object.keys(next)])) {
      const before = project.read(path)
      const after = Object.hasOwn(next, path) ? files.get(path) : null
      const actual = before === null ? undefined : digest(before)
      if (actual === next[path]) continue
      // Local changes survive upgrades where the upstream file did not change.
      if (actual !== previous[path]) {
        if (previous[path] !== next[path]) conflicts.push(path)
        continue
      }
      change(path, after)
    }
  }
  return { changes, conflicts, change, managed }
}

function editedFeatures(features, operation, names) {
  const modules = names.flatMap(arg => arg.split(",")).map(arg => arg.trim())
  check(modules.length && modules.every(Boolean), "请提供模块名。")
  const result = new Set(features)
  for (const name of modules) {
    check(available.includes(name) || (operation === "remove" && features.includes(name)), "未知模块 " + name)
    if (operation === "add") result.add(name)
    else result.delete(name)
  }
  return [...result]
}

function modulePlan(project, command, names) {
  const { dep, catalog } = project
  const result = plan(project)
  if (catalog) check(catalog.generator.localeCompare(version, "en", { numeric: true }) <= 0,
    "项目来自更新版本，请先升级维护工具。")
  const features = editedFeatures(dep.features, command, names)
  validateFeatures(project, features)
  if (same(dep.features, features)) return result
  result.change(cargoPath, dep.edit(features, dep.options))
  if (catalog) {
    const changed = { ...catalog, features }
    if (["window-state", "single-instance"].some(key => features.includes(key) !== dep.features.includes(key))) {
      check(!catalog.legacyStarter && catalog.generator === version,
        "单实例和窗口恢复涉及示例入口，请先用 upgrade --refresh-template 更新模板。")
      const target = render(project, dep.options, features)
      result.managed({ [mainPath]: catalog.starter[mainPath] }, { [mainPath]: target.catalog.starter[mainPath] }, target.files)
      changed.starter = { ...catalog.starter, [mainPath]: target.catalog.starter[mainPath] }
    }
    result.change(catalogPath, json(changed))
  }
  return result
}

function upgradeRequirement(project, target, result) {
  const from = project.dep.requirement
  if (!from || target.catalog.source.mode === "registry" || !target.rust) return from
  const accepts = acceptsVersion(from, target.rust)
  if (accepts) return from
  const current = versionInfo(project).rust
  if (accepts === null && current === target.rust) return from
  // Migrate only the range previously documented for 0.1.0. Never relax a
  // host's explicit pin or make assumptions about a compound requirement.
  if (current === firstRelease.rust && /^\^?0\.1(?:\.0)?$/.test(from) && target.rust === version) {
    const parts = from.split(".").length
    const to = (from.startsWith("^") ? "^" : "") + target.rust.split(".").slice(0, parts).join(".")
    result.requirement = { from, to }
    return to
  }
  result.conflicts.push(cargoPath + " · 请核对版本限制 " + from + " 与目标 " + target.rust)
  return from
}

function upgradePlan(project, options) {
  const { dep, catalog, root, pkg, packageText, config, read } = project
  check(catalog, "缺少可验证的底座清单，无法自动升级自定义项目。可用 doctor 核对当前依赖。")
  check(/^\d+\.\d+\.\d+$/.test(catalog.generator) &&
    catalog.generator.localeCompare(version, "en", { numeric: true }) <= 0, "项目来自更新版本，请先升级维护工具。")
  const requested = requestedSource(project, options)
  const target = render(project, requested, dep.features)
  const result = plan(project)
  validateFeatures(project, dep.features, {})
  const constraint = upgradeRequirement(project, target, result)
  result.change(cargoPath, dep.edit(dep.features, requested, constraint))
  result.managed(catalog.vendor, target.catalog.vendor, target.files)

  const changed = structuredClone(pkg)
  check(changed.dependencies && typeof changed.dependencies === "object", "找不到 package.json 的 dependencies。")
  for (const name of packages) {
    const key = "@tauri-desktop-kit/" + name
    const current = changed.dependencies[key]
    const expected = frontendSource(root, catalog.source, name)
    const next = frontendSource(root, target.catalog.source, name)
    if (current === next) continue
    if (current !== expected && !(current === undefined && catalog.legacyStarter && name === "i18n")) {
      result.conflicts.push("package.json · " + key)
    } else changed.dependencies[key] = next
  }
  if (!same(changed, pkg)) result.change("package.json", hostJSON(packageText, changed))

  const next = { ...target.catalog, features: dep.features }
  if (options["refresh-template"]) {
    result.managed(catalog.starter, next.starter, target.files)
    if (catalog.template === "widget") {
      const caps = config.app?.security?.capabilities
      check(Array.isArray(caps), "时钟模板需要内联 capabilities，未改变宿主权限。")
      const required = parse(target.files.get(configPath), configPath).app.security.capabilities[1]
      const existing = caps.find(item => item.identifier === required.identifier)
      if (existing && !same(required, existing)) result.conflicts.push(configPath + " · clock-window")
      if (!existing) {
        caps.push(required)
        result.change(configPath, hostJSON(read(configPath), config))
      }
    }
  } else {
    next.starter = catalog.starter
    if (catalog.legacyStarter) next.legacyStarter = true
    if (!catalog.legacyStarter && isLegacy(dep.options) !== isLegacy(requested)) {
      const files = [mainPath, "src-tauri/src/exit.rs", "src-tauri/src/exit.LICENSE"]
      const subset = obj => Object.fromEntries(files.filter(key => Object.hasOwn(obj, key)).map(key => [key, obj[key]]))
      result.managed(subset(catalog.starter), subset(target.catalog.starter), target.files)
      next.starter = { ...catalog.starter }
      for (const key of files) {
        if (target.catalog.starter[key]) next.starter[key] = target.catalog.starter[key]
        else delete next.starter[key]
      }
    }
  }
  result.change(catalogPath, json(next))
  return { ...result, source: sourceOf(requested, root), versions: { current: catalog.generator, target: version } }
}

export function maintain(command, root, options, names) {
  root = projectRoot(root)
  const preview = command === "diff" || !!options["dry-run"]
  const upgrade = ["diff", "upgrade"].includes(command)
  const modules = ["add", "remove"].includes(command)
  const allowed = ["yes", "json", "project", ...(upgrade ? [...sources, "refresh-template"] : []),
    ...(modules ? ["features"] : []), ...(["version", "doctor"].includes(command) ? [] : ["dry-run"])]
  for (const key of Object.keys(options)) check(allowed.includes(key), command + " 不支持 --" + key)
  check(modules || !names.length, "只能指定一个项目目录。")
  let result
  if (command === "rollback") {
    // A template/configuration write may have been interrupted. Do not rely on
    // an intact application manifest to validate the recovery journal.
    result = { changes: rollback(root, preview), conflicts: [] }
  } else {
    const project = inspect(root)
    if (command === "doctor") return { command, ...doctor(project) }
    if (command === "version") return { command, ...versionInfo(project) }
    const requested = options.features !== undefined ? [...names, options.features] : names
    result = modules ? modulePlan(project, command, requested) : upgradePlan(project, options)
    if (!preview && !result.conflicts.length) commit(root, result.changes)
    result.previousSource = project.dep.source
  }
  return { command, preview, from: result.previousSource, to: result.source, versions: result.versions,
    requirement: result.requirement, changes: result.changes.map(entry => ({ path: entry.path, action: fileAction(entry) })),
    conflicts: result.conflicts }
}

export function formatReport(report) {
  const { cli, generator, template, source, rust, locked, npm, features, errors, warnings, modified } = report
  if (cli) return [
    `工具 ${cli} · 生成器 ${generator ?? "未知"} · 模板 ${template ?? "自定义"}`,
    "来源 " + JSON.stringify(source),
    `Rust ${rust ?? "未核实"} · 锁定 ${locked ?? "未找到"}`,
    ...(report.requirement ? ["Cargo 版本限制 " + report.requirement] : []),
    "直接模块 " + features.join(", "),
    ...Object.entries(npm).map(([key, value]) => key + " " + value),
    ...(modified ?? []).map(path => "本地修改 " + path),
    ...(warnings ?? []).map(message => "提示 " + message),
    ...(errors ?? []).map(message => "错误 " + message),
    ...(errors?.length === 0 ? ["底座检查通过。"] : []),
  ].join("\n")
  const { preview, changes, conflicts, from, to } = report
  return [
    ...(report.versions ? [`生成器 ${report.versions.current} → ${report.versions.target}`] : []),
    ...(report.requirement ? [`Cargo 版本限制 ${report.requirement.from} → ${report.requirement.to}`] : []),
    ...(to && !same(from, to) ? [JSON.stringify(from) + " → " + JSON.stringify(to)] : []),
    ...changes.map(({ path, action }) => ({ add: "+ ", remove: "- ", update: "~ " })[action] + path),
    ...conflicts.map(path => "冲突 " + path),
    conflicts.length ? "存在本地冲突，未写入文件。" : preview ? "仅预览，未写入文件。"
      : changes.length ? "已更新 " + changes.length + " 个文件。请核对依赖锁文件并重新构建。" : "没有需要更新的文件。",
  ].join("\n")
}
