import { readFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { catalogPath, check, digest, firstRelease, isLegacy, json, rustVersion, starterFiles } from "./catalog.mjs"
import { acceptsVersion, inspectDependency } from "./cargo.mjs"
import { readProject, projectRoot } from "./changes.mjs"
import { packages, version } from "./generate.mjs"

export const cargoPath = "src-tauri/Cargo.toml"
export const configPath = "src-tauri/tauri.conf.json"
export const mainPath = "src-tauri/src/main.rs"
export const versionsPath = "vendor/versions.json"
export const mandatory = {
  desktop: ["preferences"],
  tray: ["preferences", "tray", "single-instance"],
  widget: ["preferences", "tray", "single-instance", "overlay"],
}

export function parse(text, name) {
  check(text !== null, "找不到 " + name)
  try { return JSON.parse(text.replace(/^\uFEFF/, "")) }
  catch { throw new Error("无法解析 " + name) }
}

function oldCatalog(root, dep, config, versions) {
  const match = readProject(root, "README.md")?.match(/create-tauri-desktop-kit 1\.1\.0 生成。模板为 (desktop|tray|widget)，/)
  if (!match && versions?.generator !== firstRelease.version) return null
  const read = key => readProject(root, key)
  const acl = read("src-tauri/permissions/note-actions.toml") || ""
  const template = match?.[1] ?? (acl.includes('"set_clock"') ? "widget" : acl.includes('"quit_app"') ? "tray" : "desktop")
  const window = config.app?.windows?.find(win => win.label === "main")?.decorations === false ? "custom" : "native"
  const vendor = {}
  const starter = {}
  if (dep.source.mode !== "local") {
    for (const [path, hash] of Object.entries(firstRelease.vendor)) {
      if (dep.source.mode !== "vendor" && path.startsWith("vendor/tauri-desktop-kit/")) continue
      vendor[path] = path === versionsPath && dep.source.mode !== "vendor" ? firstRelease.frontendVersions : hash
    }
  }
  for (const [path, known] of Object.entries(firstRelease.starters)) {
    if (path.endsWith("/clock.rs") && template !== "widget") continue
    const actual = read(path)
    const hash = actual === null ? null : digest(actual)
    // An unrecognized original is always a conflict for an explicit template refresh.
    starter[path] = known.includes(hash) ? hash : "unknown"
  }
  return { schema: 1, generator: firstRelease.version, legacyStarter: true, template, window,
    source: dep.source, features: dep.features, vendor, starter }
}

export function inspect(path) {
  const root = projectRoot(path)
  const read = key => readProject(root, key)
  const cargo = read(cargoPath)
  check(cargo, "找不到 src-tauri/Cargo.toml。")
  const dep = inspectDependency(cargo, root)
  const config = parse(read(configPath), configPath)
  const packageText = read("package.json")
  const pkg = parse(packageText, "package.json")
  const raw = read(catalogPath)
  const versionText = read(versionsPath)
  const versions = versionText ? parse(versionText, versionsPath) : null
  const catalog = raw === null ? oldCatalog(root, dep, config, versions) : parse(raw, catalogPath)
  if (catalog) {
    check(catalog.schema === 1 && Object.hasOwn(mandatory, catalog.template) &&
      ["native", "custom"].includes(catalog.window) && typeof catalog.generator === "string" &&
      Array.isArray(catalog.features) && catalog.vendor && catalog.starter && catalog.source,
      "无法识别 desktop-kit.json，未执行写入。")
    for (const path of Object.keys(catalog.vendor)) check(path.startsWith("vendor/"), "清单含未知底座路径 " + path)
    for (const path of Object.keys(catalog.starter)) check(starterFiles.has(path), "清单含未知模板路径 " + path)
  }
  return { root, read, cargo, dep, config, pkg, packageText, catalog, versions, raw }
}

function components(project) {
  const { dep, read } = project
  const local = dep.source.mode === "local"
  function source(path) {
    try {
      if (local) return readFileSync(join(dep.options.kit, path), "utf8")
      return read("vendor/" + path)
    } catch { return null }
  }
  const manifest = local ? source("Cargo.toml") : dep.source.mode === "vendor" ? source("tauri-desktop-kit/Cargo.toml") : null
  const npm = {}
  for (const name of packages) {
    const path = "packages/" + name + "/package.json"
    const text = source(path)
    const data = text && parse(text, path)
    if (data && data.name === "@tauri-desktop-kit/" + name) npm[data.name] = data.version
  }
  const cargoLock = read("src-tauri/Cargo.lock")
  const locked = cargoLock?.match(/^\[\[package\]\]\r?\nname = "tauri-desktop-kit"\r?\nversion = "([^"]+)"(?:\r?\nsource = "([^"]+)")?/m)
  const rust = rustVersion(dep.options, manifest)
  const features = manifest?.split("[features]")[1]?.split("[dependencies]")[0]
  return { npm, rust, manifest, locked: locked?.[1] ?? null, lockSource: locked?.[2],
    available: features ? [...features.matchAll(/^([\w-]+)\s*=/gm)].map(m => m[1])
      : isLegacy(dep.options) ? firstRelease.features : null }
}

export function versionInfo(project) {
  const { dep, catalog, versions } = project
  const { npm, rust, locked } = components(project)
  return { cli: version, generator: catalog?.generator ?? versions?.generator ?? null,
    template: catalog?.template ?? null, source: dep.source, requirement: dep.requirement,
    features: dep.features, rust, locked, npm }
}

export function validateFeatures(project, features, target = components(project)) {
  const { catalog } = project
  for (const required of catalog ? mandatory[catalog.template] : []) {
    check(features.includes(required), "当前模板必须保留模块 " + required + "。")
  }
  for (const name of features) {
    check(!target.available || target.available.includes(name), "当前底座不支持模块 " + name + "，请先升级。")
  }
}

export function doctor(project) {
  const { root, dep, read, pkg, catalog, versions } = project
  const info = components(project)
  const errors = []
  const warnings = []
  const modified = []
  if (!catalog) warnings.push("未识别为脚手架项目，只检查现有依赖。")
  if (!project.raw && catalog) warnings.push("识别到 v1.1.0 项目，升级时将按发布版指纹核对。")
  if (catalog && (json(catalog.features) !== json(dep.features) || json(catalog.source) !== json(dep.source))) {
    warnings.push("Cargo 依赖与清单记录不同，以当前 Cargo 为准。")
  }
  if (["vendor", "local"].includes(dep.source.mode) &&
    !info.manifest?.match(/^name\s*=\s*"tauri-desktop-kit"\s*$/m)) errors.push("无法读取底座 Cargo.toml。")
  if (dep.source.mode !== "local" && catalog && !versions) errors.push("缺少 vendor/versions.json。")
  if (dep.source.mode === "vendor" && versions && info.rust !== versions.rust?.["tauri-desktop-kit"]) {
    errors.push("随附 Rust 组件版本与清单不一致。")
  }
  const accepts = acceptsVersion(dep.requirement, info.rust)
  if (accepts === false) errors.push("Cargo 版本限制 " + dep.requirement + " 与底座 " + info.rust + " 不兼容。")
  if (accepts === null) warnings.push("请用 Cargo 核实底座版本限制 " + dep.requirement + "。")
  if (catalog) {
    for (const name of packages) {
      const key = "@tauri-desktop-kit/" + name
      if (catalog.legacyStarter && name === "i18n" && !pkg.dependencies?.[key]) continue
      if (!pkg.dependencies?.[key] || !info.npm[key]) errors.push("缺少前端组件 " + key)
      else if (dep.source.mode !== "local" && versions?.npm?.[key] !== info.npm[key]) errors.push("组件版本不符 " + key)
      else {
        const link = pkg.dependencies[key]
        const target = join(dep.options.kit ?? join(root, "vendor"), "packages", name)
        if (typeof link !== "string" || !link.startsWith("file:") || resolve(root, link.slice(5)) !== target) {
          errors.push("前端依赖路径不匹配 " + key)
        }
      }
    }
    for (const [key, hash] of Object.entries({ ...catalog.vendor, ...catalog.starter })) {
      const current = read(key)
      if (current === null) errors.push("缺少受控文件 " + key)
      else if (digest(current) !== hash) modified.push(key)
    }
  }
  if (modified.length) warnings.push("已有本地修改，升级前请查看 diff。")
  if (!info.locked) warnings.push("未锁定 Rust 底座，请在构建后提交 src-tauri/Cargo.lock。")
  else if ((info.rust && info.locked !== info.rust) ||
    (dep.source.mode === "git" && (!info.lockSource?.startsWith("git+" + dep.source.git.replace(/\/$/, "") + "?") ||
      (dep.source.rev && !info.lockSource.endsWith("#" + dep.source.rev)) ||
      (dep.source.tag && !info.lockSource.includes("tag=" + encodeURIComponent(dep.source.tag))))) ||
    (dep.source.mode === "registry" && !info.lockSource?.startsWith("registry+")) ||
    (["local", "vendor"].includes(dep.source.mode) && info.lockSource)) {
    warnings.push("Cargo.lock 与声明来源或版本不一致，请重新检查依赖。")
  }
  const npmLock = read("package-lock.json")
  if (!npmLock) warnings.push("缺少 package-lock.json，请在安装后提交。")
  else {
    const entries = parse(npmLock, "package-lock.json").packages
    const stale = packages.some(name => {
      const key = "@tauri-desktop-kit/" + name
      const spec = pkg.dependencies?.[key]
      if (entries?.[""]?.dependencies?.[key] !== spec) return true
      if (typeof spec !== "string" || !info.npm[key] || !spec.startsWith("file:")) return false
      const link = entries?.["node_modules/" + key]
      if (typeof link?.resolved !== "string" || resolve(root, link.resolved.replace(/^file:/, "")) !== resolve(root, spec.slice(5))) return true
      const locked = link.link ? entries[link.resolved] : link
      return locked?.version !== info.npm[key] || (locked.name && locked.name !== key)
    })
    if (stale) {
      warnings.push("package-lock.json 与当前底座依赖不一致，请执行 npm install。")
    }
  }
  try { validateFeatures(project, dep.features, info) } catch (e) { errors.push(e.message) }
  return { ...versionInfo(project), errors, warnings, modified }
}
