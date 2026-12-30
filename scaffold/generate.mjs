import { lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs"
import { basename, dirname, join, relative, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { brand } from "./brand.mjs"
import { catalogPath, check, firstRelease, inventory, isLegacy, json, rustVersion, slash, sourceOf } from "./catalog.mjs"

const root = fileURLToPath(new URL("../", import.meta.url))
const read = file => readFileSync(join(root, file), "utf8").replaceAll("\r\n", "\n")
const manifest = read("Cargo.toml")
export const packages = ["i18n", "react-shell", "react-ui", "react-window", "theme"]
const quoted = JSON.stringify
const featureTable = manifest.split("[features]")[1].split("[dependencies]")[0]
export const available = [...featureTable.matchAll(/^([\w-]+)\s*=/gm)]
  .map(m => m[1]).filter(id => id !== "default")
export const version = JSON.parse(read("package.json")).version

export function slug(path) {
  return basename(resolve(path)).replace(/([A-Z]+)([A-Z][a-z])/g, "$1-$2")
    .replace(/([a-z0-9])([A-Z])/g, "$1-$2").toLowerCase()
    .replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")
}

export function dependency(opts, dest) {
  const { kit, git, rev, tag, "registry-version": release } = opts
  check([kit, git, release].filter(v => v !== undefined).length <= 1,
    "--kit、--git 和 --registry-version 只能选一种来源。")
  check(git || (rev === undefined && tag === undefined), "--rev 或 --tag 需要配合 --git。")
  if (git !== undefined) {
    const url = URL.parse(git)
    check(url && /^(https|ssh|file):\/\//.test(git) && !url.password &&
      (!url.username || url.protocol === "ssh:") && !/[?#\s\\]/.test(git) && url.pathname.length > 1,
      "--git 需要不含密码或查询参数的 HTTPS、SSH 或本地 file:/// 仓库地址。")
    check((rev === undefined) !== (tag === undefined), "--git 必须指定 --rev 或 --tag 其中一项。")
    if (rev !== undefined) check(/^[a-f0-9]{40}$/i.test(rev), "--rev 需要完整的 40 位提交号。")
    if (tag !== undefined) check(/^[\w][\w./+-]*$/.test(tag) && !/(\.\.|\/\/|\/\.|\.lock$|[./]$)/.test(tag),
      "--tag 需要有效的 Git 标签。")
    return { spec: `git = ${quoted(git)}, ${rev ? "rev" : "tag"} = ${quoted(rev ?? tag)}`, mode: "Git" }
  }
  if (release !== undefined) {
    check(/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(release),
      "--registry-version 需要已发布的精确版本，如 1.2.3。")
    return { spec: `version = "=${release}"`, mode: "registry" }
  }
  if (kit !== undefined) {
    check(kit.trim(), "--kit 不能为空。")
    const base = resolve(kit)
    const cargo = readFileSync(join(base, "Cargo.toml"), "utf8")
    check(/^name\s*=\s*"tauri-desktop-kit"\s*$/m.test(cargo), "--kit 未指向 TauriDesktopKit。")
    for (const pkg of packages) {
      const metadata = join(base, "packages", pkg, "package.json")
      check(lstatSync(metadata, { throwIfNoEntry: false })?.isFile(),
        "--kit 缺少 packages/" + pkg + "。请指定包含完整前端组件的底座，或使用 --git 固定到已发布的标签。")
      const data = JSON.parse(readFileSync(metadata, "utf8"))
      check(data.name === "@tauri-desktop-kit/" + pkg, "--kit 中的前端包不匹配：" + pkg)
    }
    const path = slash(relative(join(dest, "src-tauri"), base))
    return { spec: `path = ${quoted(path)}`, base, mode: "本地联调", cargo }
  }
  return { spec: 'path = "../vendor/tauri-desktop-kit"', mode: "vendor" }
}

function render(file, flags) {
  const active = [true]
  const lines = []
  for (const line of read("scaffold/templates/" + file + ".tpl").split("\n")) {
    const token = line.trim().match(/^\/\/ #(if (\w+)|else|endif)$/)
    if (!token) {
      if (active.at(-1)) lines.push(line)
    } else if (token[2]) {
      check(Object.hasOwn(flags, token[2]), "未知模板条件 " + token[2])
      active.push(active.at(-1) && flags[token[2]])
    } else {
      check(active.length > 1, "模板条件不匹配 " + file)
      const last = active.pop()
      if (token[1] === "else") active.push(active.at(-1) && !last)
    }
  }
  check(active.length === 1, "模板缺少 #endif " + file)
  return lines.join("\n").trimEnd() + "\n"
}

function vendor(files, source, target, predicate) {
  for (const item of readdirSync(join(root, source), { withFileTypes: true })) {
    const path = source + "/" + item.name
    const out = target + "/" + item.name
    if (item.isDirectory()) vendor(files, path, out, predicate)
    if (item.isFile() && predicate(path)) files.set(out, read(path))
  }
}

function collectVendor(files, includeRust) {
  const versions = { generator: version, rust: {}, npm: {} }
  // 各组件可以单独拷入其他应用，授权文本随每一份源码分发。
  const license = read("LICENSE")
  files.set("vendor/LICENSE", license)
  for (const pkg of packages) {
    const source = "packages/" + pkg
    const target = "vendor/" + source
    const metadata = read(source + "/package.json")
    const info = JSON.parse(metadata)
    versions.npm[info.name] = info.version
    files.set(target + "/LICENSE", license)
    files.set(target + "/package.json", metadata)
    vendor(files, source + "/src", target + "/src", file => /\.(tsx?|css)$/.test(file))
  }
  if (includeRust) {
    const path = "vendor/tauri-desktop-kit"
    const crateVersion = manifest.match(/^version\s*=\s*"([^"]+)"/m)?.[1]
    check(crateVersion, "无法从 Cargo.toml 读取底座版本。")
    versions.rust["tauri-desktop-kit"] = crateVersion
    files.set(path + "/LICENSE", license)
    files.set(path + "/Cargo.toml", manifest
      .replace(/\[workspace\][\s\S]*?(?=\[features\])/, "")
      .replace(/\[profile\.dev\][^\[]*$/, "").trimEnd() + "\n")
    files.set(path + "/build.rs", read("build.rs"))
    vendor(files, "src", path + "/src", file => file.endsWith(".rs") || file === "src/updater/test-signature.json")
  }
  files.set("vendor/versions.json", json(versions))
}

export function vendorFiles(includeRust = true) {
  const files = new Map()
  collectVendor(files, includeRust)
  return files
}

function frontend(files, name, port, dest, dep) {
  const app = JSON.parse(read("examples/control-center/package.json"))
  delete app.license // 新应用自行决定许可，不继承控制中心的声明。
  app.name = name
  app.version = "0.1.0"
  app.scripts.desktop = "tauri dev"
  app.scripts.package = "tauri build --no-bundle --ci"
  for (const pkg of packages) {
    const source = "packages/" + pkg
    const path = dep.base ? slash(relative(dest, join(dep.base, source))) : "vendor/" + source
    app.dependencies["@tauri-desktop-kit/" + pkg] = "file:" + path
  }
  files.set("package.json", json(app))
  files.set("tsconfig.json", read("examples/control-center/tsconfig.json"))
  files.set("vite.config.ts", read("examples/control-center/vite.config.ts").replace("port: 1422", "port: " + port))
}

function backend(files, name, features, dep) {
  files.set("src-tauri/Cargo.toml", `[package]
name = ${quoted(name)}
version = "0.1.0"
edition = "2021"
publish = false

[workspace]
resolver = "2"

[build-dependencies]
tauri-build = { version = "2.8", features = [] }

[dependencies]
tauri = { version = "2.13", features = [] }
serde = { version = "1", features = ["derive"] }
tauri-desktop-kit = { ${dep.spec}, features = ${quoted([...features]).replaceAll('","', '", "')} }

[features]
default = ["custom-protocol"]
custom-protocol = ["tauri/custom-protocol"]

[profile.dev]
debug = 0
`)
  files.set("src-tauri/build.rs", "fn main() {\n    tauri_build::build()\n}\n")
}

function configure(files, title, identifier, port, { custom, tray, widget }) {
  const permissions = ["note-actions"]
  const commands = ["load_note", "save_note", "confirm_exit"]
  if (custom) {
    commands.push("close_window")
    for (const action of ["start-dragging", "internal-toggle-maximize", "minimize", "is-maximized", "toggle-maximize"]) {
      permissions.push("core:window:allow-" + action)
    }
  }
  if (tray) commands.push("reveal_editor", "set_tray_language")
  if (widget) commands.push("set_clock", "clock_enabled")
  const capabilities = [{ identifier: "main-window", windows: ["main"], permissions }]
  if (widget) {
    capabilities.push({ identifier: "clock-window", windows: ["clock"], permissions: ["clock-language"] })
    files.set("src-tauri/permissions/clock-language.toml", `[[permission]]
identifier = "clock-language"
description = "Receive only the selected clock language."
commands.allow = ["clock_language"]
`)
  }
  files.set("src-tauri/permissions/note-actions.toml", `[[permission]]
identifier = "note-actions"
description = "Actions available in the main window."
commands.allow = ${quoted(commands)}
`)
  files.set("src-tauri/tauri.conf.json", json({
    $schema: "https://schema.tauri.app/config/2",
    productName: title, identifier, version: "0.1.0",
    build: { beforeDevCommand: "npm run dev", devUrl: `http://127.0.0.1:${port}`,
      beforeBuildCommand: "npm run build", frontendDist: "../dist" },
    app: {
      windows: [{ label: "main", title, visible: false, decorations: !custom,
        width: 640, height: 480, minWidth: 340, minHeight: 340 }],
      security: {
        csp: "default-src 'self'; style-src 'self' 'sha256-441zG27rExd4/il+NvIqyL8zFx5XmyNQtE381kSkUJk=' 'sha256-nzTgYzXYDNe6BAHiiI7NNlfK8n/auuOAhh2t92YvuXo='; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'",
        capabilities,
      },
    },
    bundle: { active: false, icon: ["icons/icon.ico"] },
  }))
}

function destination(directory) {
  check(directory?.trim(), "需要目标目录。使用 --help 查看示例。")
  const dest = resolve(directory)
  const stat = lstatSync(dest, { throwIfNoEntry: false })
  check(!stat || (stat.isDirectory() && !stat.isSymbolicLink() && !readdirSync(dest).length),
    "目标必须是新目录或空目录，不会覆盖文件或使用目录链接。")
  return dest
}

function writeFiles(dest, files) {
  for (const [path, data] of files) {
    const file = join(dest, path)
    mkdirSync(dirname(file), { recursive: true })
    writeFileSync(file, data, { flag: "wx" })
  }
}

export function exportVendor(directory) {
  const dest = destination(directory)
  const files = new Map()
  collectVendor(files, true)
  writeFiles(dest, files)
  return join(dest, "vendor")
}

export function generate(directory, options = {}) {
  const dest = destination(directory)
  const { files, ...result } = renderProject(dest, options)
  writeFiles(dest, files)
  return result
}

export function renderProject(dest, options = {}) {
  const { name = slug(dest), title = basename(dest), identifier = "dev.local." + name,
    port = "1423", template = "desktop", window = "custom", features: extra = "" } = options
  check(/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/.test(name) && name.length <= 64 &&
    !/^(con|prn|aux|nul|com\d|lpt\d|tauri-desktop-kit|tauri|serde|build|deps|examples|incremental|test)$/.test(name),
    "--name 请使用小写英文字母开头的项目名，可包含数字和短横线，避免保留名。")
  check(title.trim() === title && title.length > 0 && title.length <= 80 && !/[<>:"/\\|?*\x00-\x1f]/.test(title),
    "--title 请使用 1 到 80 个字符，避免文件名特殊符号或首尾空白。")
  check(/^[a-zA-Z][a-zA-Z0-9-]*(\.[a-zA-Z][a-zA-Z0-9-]*)+$/.test(identifier) && identifier.length <= 255,
    "--identifier 请使用反向域名，例如 dev.studio.notes。")
  check(/^\d+$/.test(port) && +port >= 1024 && +port <= 65535, "--port 需要 1024 到 65535 之间的整数。")
  check(["desktop", "tray", "widget"].includes(template), "--template 请选择 desktop、tray 或 widget。")
  check(["custom", "native"].includes(window), "--window 请选择 custom 或 native。")
  const tray = template !== "desktop"
  const widget = template === "widget"
  const features = new Set(["preferences"])
  if (tray) features.add("tray").add("single-instance")
  if (widget) features.add("overlay")
  for (const input of extra ? extra.split(",") : []) {
    const id = input.trim()
    check(available.includes(id), "无法识别 --features 模块 " + id + "。使用 --help 查看可选项。")
    features.add(id)
  }
  const flags = { tray, widget, custom: window === "custom",
    legacy: isLegacy(options),
    single: features.has("single-instance"), layout: features.has("window-state") }
  const dep = dependency(options, dest)
  const supported = flags.legacy ? firstRelease.features : dep.cargo
    ? [...dep.cargo.split("[features]")[1]?.split("[dependencies]")[0]?.matchAll(/^([\w-]+)\s*=/gm) ?? []].map(m => m[1])
    : available
  for (const feature of features) check(supported.includes(feature), "目标底座不支持模块 " + feature + "。")

  const files = new Map()
  if (!dep.base) collectVendor(files, dep.mode === "vendor")
  frontend(files, name, +port, dest, dep)
  backend(files, name, features, dep)
  configure(files, title, identifier, +port, flags)
  const { ico, svg, css } = brand(template)
  files.set("public/mark.svg", svg)
  files.set("src-tauri/icons/icon.ico", ico)
  files.set("src/brand.css", css)
  files.set("src/brand.ts", `export const productName = ${quoted(title)}\n`)
  files.set("src/main.tsx", render("main.tsx", flags))
  files.set("src/messages.ts", render("messages.ts", flags))
  files.set("src/style.css", render("style.css", flags))
  files.set("src-tauri/src/main.rs", render("main.rs", flags))
  if (flags.legacy) {
    files.set("src-tauri/src/exit.rs", read("src/window/exit.rs"))
    files.set("src-tauri/src/exit.LICENSE", read("LICENSE"))
  }
  if (widget) files.set("src-tauri/src/clock.rs", render("clock.rs", flags))
  files.set("index.html", `<!doctype html>
<html lang="zh-CN">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <link rel="icon" href="/mark.svg" />
    <title>${title.replaceAll("&", "&amp;")}</title>
  </head>
  <body>
    <div id="root"></div>
    <script type="module" src="/src/main.tsx"></script>
  </body>
</html>
`)
  files.set(".gitignore", `node_modules/
dist/
target/
/src-tauri/gen/
.cache/
.vite/
*.tsbuildinfo
*.log
*.tgz

.env
.env.*
!.env.example
*.key
*.pem
*.p12
*.pfx
`)
  files.set("README.md", `# ${title}

由 create-tauri-desktop-kit ${version} 生成。模板为 ${template}，应用标识为 ${identifier}。

## 开发

Windows 需要 Node.js 22.13+、npm、Rust MSVC、Visual Studio C++ 构建工具、Windows SDK 和 WebView2。
在本目录运行 npm install，然后运行 npm run desktop。开发端口为 ${+port}。
运行 npm run package 构建可执行文件，默认输出到 src-tauri/target/release/${name}.exe。
首次构建后把 package-lock.json 和 src-tauri/Cargo.lock 一同纳入项目。

## 使用

Ctrl+S 保存便签、主题和显示语言到应用配置目录中的 preferences.json。正文上限为 1 MiB。
${tray ? "关闭主窗会收起到托盘，再次启动可唤起应用。" : "关闭主窗退出应用。"}退出或重新读取前会确认是否丢弃未保存的更改。
${widget ? "Windows 下可点时钟开关在主屏右上角显示或关闭穿透时钟。\n" : ""}
## 修改项目

前端入口为 src/main.tsx，主题在 src/brand.css，图标在 public/mark.svg 和 src-tauri/icons/icon.ico。
Rust 入口为 src-tauri/src/main.rs，权限与窗口设置在 src-tauri/permissions 和 src-tauri/tauri.conf.json。
初始 Rust 底座来源为 ${dep.mode}。随项目提供的 vendor 目录应纳入版本控制。
在 desktop-kit.json 查看生成器版本和受控文件。运行 create-tauri-desktop-kit doctor 检查底座，
用 diff 预览和 upgrade 升级，rollback 撤回上次变更。直接依赖以 src-tauri/Cargo.toml 为准。
功能所需的命令和权限由应用声明。
`)
  files.set(catalogPath, json(inventory({ generator: version, template, window,
    source: sourceOf(options, dest), features, files })))
  return { files, dest, mode: dep.mode, template, features: [...features],
    rust: rustVersion(options, dep.mode === "vendor" ? manifest : dep.cargo) }
}
