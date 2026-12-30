#!/usr/bin/env node
import { parseArgs } from "node:util"
import { createInterface } from "node:readline"
import { basename } from "node:path"
import { available, exportVendor, generate, slug, version } from "./generate.mjs"

const help = `create-tauri-desktop-kit ${version}

  create-tauri-desktop-kit MyApp --template desktop --yes
  create-tauri-desktop-kit MyWidget --template widget --features window-state --yes
  create-tauri-desktop-kit KitExport --vendor-only
  create-tauri-desktop-kit --interactive

  --vendor-only                仅在新目录或空目录下导出 vendor/ 和版本清单
  --name <my-app>              npm 和 Cargo 包名，默认从目录名推导
  --title <窗口标题>           默认使用目录名
  --identifier <dev.org.app>  应用标识
  --template <desktop|tray|widget>   普通窗口、托盘常驻、Windows 时钟
  --window <custom|native>     自定义或系统标题栏
  --port <1423>                Vite 开发端口
  --features <模块,模块>       追加 Rust 模块
  --kit <底座仓库目录>         联调本地 Rust 库与前端包
  --git <URL>                  通过 Cargo 获取 Rust 库，须指定 --rev 或 --tag
  --rev <40位提交号>           固定到提交
  --tag <标签>                 按标签获取，请保留 Cargo.lock
  --registry-version <x.y.z>   仅适用于已发布到注册表的 Rust 库
  -i, --interactive            启动向导
  -y, --yes                    其余选择使用默认值，不询问
  -h, --help                   显示帮助
  -v, --version                显示版本

默认在项目内保存底座源码，无需同级目录。仅创建文件，不安装依赖。
可用模块：${available.join(", ")}`

const strings = ["name", "title", "identifier", "template", "window", "port", "features",
  "kit", "git", "rev", "tag", "registry-version"]

async function wizard(directory, opts) {
  const input = createInterface({ input: process.stdin, output: process.stdout })
  const lines = input[Symbol.asyncIterator]()
  async function ask(label, fallback = "") {
    process.stdout.write(label + (fallback ? " [" + fallback + "]" : "") + " › ")
    const { done, value } = await lines.next()
    if (done) throw new Error("向导已取消，未创建项目。")
    return value.trim() || fallback
  }
  try {
    directory ??= await ask("项目目录", "MyDesktopApp")
    opts.name ??= await ask("英文包名", slug(directory) || "my-app")
    opts.title ??= await ask("应用标题", basename(directory))
    opts.identifier ??= await ask("应用标识", "dev.local." + opts.name)
    opts.template ??= await ask("模板 desktop / tray / widget", "desktop")
    opts.window ??= await ask("标题栏 custom / native", "custom")
    opts.port ??= await ask("开发端口", "1423")
    if (opts.features === undefined) {
      console.log("可选模块：" + available.join(", "))
      opts.features = await ask("追加模块，逗号分隔，回车跳过")
    }
    if (opts.kit === undefined && opts.git === undefined && opts["registry-version"] === undefined) {
      const mode = await ask("底座来源 vendor / local / git / registry", "vendor")
      switch (mode) {
        case "vendor": break
        case "local": opts.kit = await ask("底座仓库路径"); break
        case "git": opts.git = await ask("Git 地址"); break
        case "registry": opts["registry-version"] = await ask("已发布的版本号"); break
        default: throw new Error("无法识别的底座来源：" + mode)
      }
    }
    if (opts.git && opts.rev === undefined && opts.tag === undefined) {
      const revision = await ask("40 位提交号或标签")
      if (/^[0-9a-f]{40}$/i.test(revision)) opts.rev = revision
      else opts.tag = revision
    }
    return directory
  } finally {
    input.close()
  }
}

async function main() {
  const { values: opts, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      ...Object.fromEntries(strings.map(key => [key, { type: "string" }])),
      "vendor-only": { type: "boolean" },
      yes: { type: "boolean", short: "y" }, interactive: { type: "boolean", short: "i" },
      help: { type: "boolean", short: "h" }, version: { type: "boolean", short: "v" },
    },
  })
  if (opts.help) return console.log(help)
  if (opts.version) return console.log(version)
  if (opts.yes && opts.interactive) throw new Error("--yes 和 --interactive 不能同时使用。")
  if (positionals.length > 1) throw new Error("只能指定一个项目目录。")
  let [directory] = positionals
  if (opts["vendor-only"]) {
    const conflict = Object.keys(opts).find(key => key !== "vendor-only" && key !== "yes")
    if (conflict) throw new Error(`--vendor-only 不能与 --${conflict} 同时使用。`)
    const path = exportVendor(directory)
    return console.log(`已导出 ${path}，组件版本见其中的 versions.json。`)
  }
  if (opts.interactive || (!directory && !opts.yes && process.stdin.isTTY)) {
    directory = await wizard(directory, opts)
  }
  const result = generate(directory, opts)
  console.log(`已创建 ${result.dest}
模板 ${result.template} · 底座 ${result.mode} · ${result.features.join(", ")}
请在新目录运行 npm install，然后运行 npm run desktop。`)
}

main().catch(error => {
  console.error("创建失败：" + error.message)
  process.exitCode = 1
})
