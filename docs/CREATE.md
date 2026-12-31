# 创建和分发 TauriDesktopKit 项目

## 版本与兼容范围

| 选择 | CLI、Rust 和前端 | 适用情况 |
| --- | --- | --- |
| 本页的 2.0.1 | CLI、Rust 库、五个前端包和控制中心均为 2.0.1 | 使用对应源码、脚手架 tgz 或独立 ZIP。远程依赖先确认 GitHub 已有对应标签 |
| [v1.1.0](https://github.com/SexyAhri/TauriDesktopKit/releases/tag/v1.1.0) | CLI 1.1.0、Rust 0.1.0、四个前端包 | 继续维护首版，或作为迁移起点。旧 CLI 只负责新建与导出 |

2.x 的兼容范围包括公开 Rust 模块、Cargo 特性名、已提供的诊断码、前端包导出、组件属性和 CLI 已记录的选项。补丁版本修复缺陷，次版本可增加可选功能。移除或更改已有调用所需的参数、切换默认行为、要求宿主增加权限等不兼容改动留给主版本。工具遇到来自更高版本的项目会阻止写入，先用匹配的新版工具检查。

产品自行定义应用版本、ID、权限、IPC、数据结构、图标、关闭行为和升级渠道。示例窗口的命令、文案、CSS 内部选择器及模板源码行号不作为公共 API。系统功能可用性由平台、设备和运行环境决定。命令行结果供脚本使用时选择 `--json`，不要解析界面文案、日志或本地回滚文件。

## 选择依赖来源

写了 `path = "../../TauriDesktopKit"`，Cargo 构建时就会从应用的 `src-tauri/Cargo.toml` 所在目录出发查找该路径。即使同时给了 `version`，找不到目录也不会自动去别处下载。运行编译好的 Windows 程序只需要正常运行环境和 WebView2，无需这份源码、Rust 或 Node.js。

| 场景 | 选项 | Rust 代码来自哪里 | 五个前端包来自哪里 |
| --- | --- | --- | --- |
| 新项目，独立保存和交给同事 | 默认 | 应用内的 `vendor/tauri-desktop-kit` | 应用内的 `vendor/packages` |
| 同时修改底座与应用 | `--kit <路径>` | 指定仓库 | 指定仓库 |
| 多项目共用已托管的 Rust 库 | `--git <URL> --rev <提交>` 或 `--tag <标签>` | Cargo 下载并缓存 | 应用内的 `vendor/packages` |
| 已发布 Rust 库 | `--registry-version <版本>` | Cargo 从默认注册表获取 | 应用内的 `vendor/packages` |

本仓库的 npm 包标记为 `private`，Rust 清单设置了 `publish = false`。远程选项只生成依赖声明，需自行提供真实可用的来源。Git 或 registry 能省去手动下载，首次编译时 Cargo 仍需要把源码取到构建机。

## 从压缩包创建应用

在 Windows 使用 Node.js 22.13 或更新版本、npm、Rust stable MSVC、Visual Studio C++ 构建工具、Windows SDK 和 WebView2。建议使用 Node.js 24 或更新版本。下例使用本地 `create-tauri-desktop-kit-2.0.1.tgz`，也可以在对应源码根目录执行 `npm.cmd pack` 生成。使用分发包时，先用 `Get-FileHash` 与 `SHA256SUMS.txt` 核对 SHA-256，在压缩包目录打开 PowerShell。

~~~powershell
npx.cmd --yes --offline --package .\create-tauri-desktop-kit-2.0.1.tgz create-tauri-desktop-kit MyApp --template desktop --yes
Set-Location .\MyApp
npm.cmd install
npm.cmd run desktop
~~~

向导方式可逐项选择目录、包名、应用标识、标题、模板、标题栏、开发端口、附加模块和依赖来源。

~~~powershell
npx.cmd --yes --offline --package .\create-tauri-desktop-kit-2.0.1.tgz create-tauri-desktop-kit --interactive
~~~

如果已经在 TauriDesktopKit 仓库根目录，直接使用内置命令，不用先安装 npm 包。

~~~powershell
npm.cmd run create -- --interactive
npm.cmd run create -- ..\MyTray --template tray --window native --port 1430 --yes
npm.cmd run create -- ..\MyClock --template widget --features window-state,sqlite --title "桌面时钟" --identifier dev.studio.myclock --yes
npm.cmd run create -- --help
~~~

命令只写入新目录或空目录。不会安装依赖、提交 Git 或启动应用。目录名可以是中文，此时可通过 `--name my-app` 单独指定英文包名。发布应用前请为每个产品选择唯一标识。不同应用共用标识会共用配置目录。

`npm run desktop` 启动真实 Tauri 窗口，`npm run dev` 只运行 Vite，浏览器没有本机读写能力。默认端口为 1423。用 `npm run package` 构建优化版可执行文件，不创建安装程序。默认路径为 `src-tauri/target/release/<包名>.exe`。设置了 `CARGO_TARGET_DIR` 时以该目录为准。

首次安装和编译通常仍需联网获取公开的 npm 与 Cargo 依赖。把生成的 `package-lock.json`、`src-tauri/Cargo.lock` 及 `vendor/` 一起提交到应用自己的仓库。后续构建可用 `npm ci` 和 `npm run package -- -- --locked`。将项目移到其他位置后，重新安装 npm 依赖以重建目录链接。

## 选择模板

| 模板 | 关闭和退出 | 默认启用的 Rust 模块 |
| --- | --- | --- |
| `desktop` | 关闭主窗退出 | `preferences` |
| `tray` | 关闭收起，再次启动唤起原窗口。使用底栏或托盘菜单退出 | 再加 `tray` 和 `single-instance` |
| `widget` | 同托盘版。可在 Windows 显式开关右上角的穿透时钟 | 再加 `overlay` |

三个模板都提供便签、重载、主题和语言选择。点击保存或按 Ctrl+S 将正文、主题和语言写入应用配置目录下的 `preferences.json`。正文上限为 1 MiB UTF-8。读取失败后保留原件，修好文件再点击重试。重新读取或正常退出时先确认是否放弃草稿，Esc 返回编辑。托盘版关闭主窗只收起，底栏退出和托盘退出由编辑器处理。强制终止、断电等情况仍可能丢失未保存的内容。

`--window custom` 为默认标题栏，`--window native` 使用系统标题栏。图标和主题可在 `public/mark.svg`、`src-tauri/icons/icon.ico` 和 `src/brand.css` 替换。用 `--features` 追加模块，逗号分隔。`window-state` 会自动接入窗口布局保存，`single-instance` 会接入唤醒逻辑。其他额外模块只开启 Cargo 特性，应用自行选择接口、权限和业务行为。仅选择 `--features tray` 不会改变普通模板的关闭语义，常驻应用请选 `--template tray`。

## 只导出底座

在底座仓库根目录运行下面的命令。已有应用接入和比较新版文件时，都可以先导出到新的临时目录。

~~~powershell
npm.cmd run create -- ..\KitExport --vendor-only
~~~

只有本地压缩包时，在 tgz 所在目录运行以下命令。

~~~powershell
npx.cmd --yes --offline --package .\create-tauri-desktop-kit-2.0.1.tgz create-tauri-desktop-kit KitExport --vendor-only
~~~

目标必须是新目录或空目录。`--vendor-only` 不接受应用配置、交互向导或其他依赖来源。命令不会进入已有产品目录改文件，也不会安装第三方依赖。

~~~text
KitExport/
  vendor/
    LICENSE             底座的 MIT 授权文本
    tauri-desktop-kit/  Rust 库，不依赖控制中心工作区
    packages/           i18n、react-shell、react-ui、react-window、theme
    versions.json       生成工具及所含组件版本
~~~

默认创建完整应用时使用同一份 `vendor/`。Git 和注册表模式的版本清单只列随项目保存的前端组件，Rust 来源以 `Cargo.lock` 为准。`--kit` 模式直接使用指定的仓库，没有 `vendor/`。各共享组件附有 MIT 授权文本。分发副本或实质性部分时应保留版权和许可声明，宿主应用自行选择许可。

## 已有应用移除同级仓库依赖

1. 将独立底座包里的 `vendor/` 放到应用根目录，与 `src-tauri/` 同级。有同名目录先比较 `versions.json` 和源码差异，保留已有修改。只使用 Rust 的项目可只带上 `vendor/tauri-desktop-kit/`。
2. 在 `src-tauri/Cargo.toml` 里把原依赖的 `path` 改为 `"../vendor/tauri-desktop-kit"`，保留现有的 `features`，用 `vendor/versions.json` 核对实际版本。例如接入 2.0 的普通应用可以这样写。

~~~toml
[dependencies]
tauri-desktop-kit = { path = "../vendor/tauri-desktop-kit", version = "2", features = ["preferences"] }
~~~

3. 如果应用使用了共享前端包，逐个将已有 `@tauri-desktop-kit/*` 依赖改到项目内部，例如 `"@tauri-desktop-kit/react-ui": "file:vendor/packages/react-ui"`。保持已有 React 和 Tailwind 配置。运行 `npm install` 更新锁文件和链接。
4. 在应用根目录运行 `cargo tree --manifest-path src-tauri/Cargo.toml -i tauri-desktop-kit` 核对路径，按现有应用流程构建并检查变更。应用 ID、命令、权限和退出策略都归原应用。
5. 升级时比较新旧 `vendor/`，替换需要的库和配套组件，再更新锁文件、编译与测试。随项目保存的副本不会跟着另一份底座工作区自动变化。

## 多个项目共享一个版本

从底座仓库根目录创建新应用时，可以指定已发布标签。首次编译由 Cargo 获取 Rust 库，前端组件仍随项目保存。下面两例用于沿用首版 Rust 库。2.0 脚手架针对首版补入退出请求适配代码，但无法为它开启 `settings`、`plugins` 等新版特性。

~~~powershell
npm.cmd run create -- ..\MyTrayApp --template tray --git https://github.com/SexyAhri/TauriDesktopKit.git --tag v1.1.0 --yes
~~~

已有应用可以直接修改 `src-tauri/Cargo.toml`。以下为托盘应用示例。普通窗口可省略 `features`。

~~~toml
[dependencies.tauri-desktop-kit]
git = "https://github.com/SexyAhri/TauriDesktopKit.git"
tag = "v1.1.0"
version = "0.1"
features = ["tray", "single-instance"]
~~~

在应用目录执行 `cargo tree --manifest-path src-tauri/Cargo.toml -i tauri-desktop-kit` 检查实际来源。切换到已发布的 2.x 标签时，需要同步调整旧版的 `version = "0.1"`。若需要固定到完整提交号，设置仓库地址和 40 位提交号后运行以下命令。

~~~powershell
npm.cmd run create -- ..\MyTool --git "$env:KIT_GIT_URL" --rev "$env:KIT_GIT_REV" --yes
~~~

已有应用将 `path` 换为 `git` 和 `rev` 两个字段，保留原模块。提交应用的 `Cargo.lock`，CI 需有读取权限。不要把令牌或口令写进 URL。标签可移动，使用 `--tag` 时也请保留锁文件。要升级到新提交，更新 `rev` 并重新检查依赖和测试。只有在注册表真正发布且版本与模板兼容时，才使用 `--registry-version` 指定精确的稳定版本。

如果只在本机联调，在底座仓库根目录运行下列命令。生成器尽量写相对路径，跨盘时会写本地绝对路径。其他机器需具备对应目录。

~~~powershell
npm.cmd run create -- ..\LocalApp --kit . --features window-state --yes
~~~

## 维护已有项目

以下命令使用包含维护子命令的新版工具。可从底座根目录运行 `node scaffold/cli.mjs`，也可通过 `npx --yes --package <本地 tgz 路径> create-tauri-desktop-kit` 使用随附脚手架。v1.1.0 的旧命令行只支持创建项目。

~~~powershell
node scaffold/cli.mjs version ..\MyApp
node scaffold/cli.mjs doctor ..\MyApp --json
node scaffold/cli.mjs add events plugins --project ..\MyApp --dry-run
node scaffold/cli.mjs add events plugins --project ..\MyApp
node scaffold/cli.mjs remove plugins --project ..\MyApp
node scaffold/cli.mjs diff ..\MyApp --vendor
node scaffold/cli.mjs upgrade ..\MyApp --vendor
node scaffold/cli.mjs rollback ..\MyApp --dry-run
node scaffold/cli.mjs rollback ..\MyApp
~~~

`version` 显示当前工具、生成器、底座来源、直接模块、随附组件和 Cargo 锁定版本。`doctor` 核对文件、路径和版本，提示本地修改及过期的锁文件。它不会联网核实未下载的 Git 引用或注册表版本。使用 `--json` 取得结构化结果。正常返回 0，参数、读取或回滚错误返回 1，检查失败或计划冲突返回 2。

`add` 和 `remove` 接受以空格或逗号分隔的模块名。编辑 `[dependencies]` 中的 `tauri-desktop-kit = { ... }` 或 `[dependencies.tauri-desktop-kit]`，保留其它依赖。工作区继承、别名和不支持的 TOML 写法需要手动处理。模板所需的偏好、托盘、单实例和挂件特性不能移除。新版便签模板会在入口仍与清单一致时同步单实例和窗口恢复代码。其他模块仅改变可用的 Rust API，命令、授权和业务接线由应用负责。

`diff` 与 `upgrade` 使用同一份变更计划。默认保留来源。`--vendor` 切到项目内源码，`--kit <目录>` 连接完整的本地底座，`--git <地址> --tag <标签>` 或 `--rev <完整提交号>` 切到 Git，`--registry-version x.y.z` 指定精确注册表版本。Git 和注册表只替换 Rust 来源，前端仍随应用提供。生产应用应先核实目标确实已经发布，检查并提交实际锁定的版本。切换来源之前移除目标版本不支持的可选模块。

**从 v1.1.0 迁移** 时先执行 `diff`。工具对照 v1.1.0 发布的文件指纹。默认更新受控底座、依赖引用和 `desktop-kit.json`，保留自定义便签入口。需要新版退出确认、语言和时钟权限时，对未自行修改的模板先运行 `diff ..\MyApp --refresh-template`，确认范围后运行 `upgrade ..\MyApp --refresh-template`。若已改变启动流程或权限，保留原应用并对照新建的同类模板手工合入所需变化。工具不会把控制中心的名称、品牌、图标或应用 ID 写入宿主。

使用 `--vendor` 升级旧版 Rust 0.1.0 时，工具会在计划中列出旧指南的 `0.1`、`0.1.0` 或对应 `^` 约束及其新值。无法确认的范围、与目标冲突的精确固定版本需要手动核对。切换到尚未解析的 Git 来源时会保留路径或 Git 依赖上已有的约束，构建前检查所选版本。`--registry-version` 本身指定新的精确版本。`doctor` 会检查本地组件版本和 npm 链接的真实目标，检测出路径相同但仍锁定旧版时请重新运行 `npm install`。

**回滚范围** 覆盖最近一次维护命令改动的文件。新建项目和迁移后的项目应提交 `desktop-kit.json`。旧内容保存在应用的 `.cache/desktop-kit/`，默认忽略。受影响的原文件被改过、存在目录链接、发生后续编辑或文件与计划不符时会阻止覆盖。发生冲突后先保存并合并本地修改。可以连续回退多次，清理该缓存后需用版本控制恢复。维护命令不安装依赖、不运行宿主脚本、不改锁文件和应用运行数据。变更后在应用目录执行 `npm install`、`npm run build` 和 `cargo build --manifest-path src-tauri/Cargo.toml`，核对锁文件后再提交。

## 维护脚手架

本机安装 Git 后，在底座根目录运行 `npm test` 检查命令行、模板和目录保护。执行 `npm pack` 生成本地 tgz。生成器使用 Node.js 内置模块，不需要把控制中心的 node_modules 或构建产物带到其他机器。用新包在空目录生成应用并构建，检查三种模板、窗口权限和版本来源后再交付。
