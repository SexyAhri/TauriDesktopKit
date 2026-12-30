# 开发与验证

## 仓库结构

| 路径 | 职责 |
| --- | --- |
| `src/`、`Cargo.toml`、`build.rs` | 共享 Rust 库，按 Cargo 特性组合，默认只启用窗口模块 |
| `packages/` | `react-ui`、`react-window`、`react-shell` 和 `theme` 的前端源码 |
| `examples/control-center/` | 独立的 Tauri 2 应用，维护自身命令、权限、图标和退出语义 |
| `scaffold/` | Node 命令、生成逻辑、图标、模板和黑盒测试 |
| `docs/` | [规划](PLAN.md)、[创建](CREATE.md)、[窗口与界面](DESKTOP.md)、[服务](SERVICES.md)以及本指南 |

脚手架、Rust 库、前端包和示例分别维护版本。更新某一项时只修改相应清单。默认项目和单独导出的 `vendor/versions.json` 记录当次包含的版本。应用使用的第三方依赖由应用自己的锁文件固定。

## 从干净检出构建

Windows x64 使用 Git、Node.js 22.13+、npm、Rust stable MSVC、Visual Studio C++ 构建工具、Windows SDK 和 WebView2。建议使用 Node.js 24。以下命令从仓库根目录运行。根目录的脚手架只使用 Node 内置模块，示例前端需要安装依赖。

~~~powershell
npm.cmd test
npm.cmd ci --prefix examples/control-center
npm.cmd run build --prefix examples/control-center
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --no-default-features
cargo test --locked --workspace --all-features
cargo build --locked -p desktop-kit-demo
~~~

Tauri 在编译控制中心时读取 `examples/control-center/dist`，应先构建前端。单独开发 Rust 库时可直接运行 `cargo test --locked --all-features`。运行 `npm.cmd run tauri --prefix examples/control-center -- dev` 启动开发窗口，Vite 监听 127.0.0.1 的 1422 端口。生成优化版 EXE 用以下命令。

~~~powershell
npm.cmd run tauri --prefix examples/control-center -- build --no-bundle --ci -- --locked
~~~

默认输出到 `target/release/desktop-kit-demo.exe`。设置了 `CARGO_TARGET_DIR` 时以该目录为准。测试脚手架压缩包可执行 `npm.cmd pack`，再按[分发指南](CREATE.md)在新目录创建项目并单独导出库。验证导出物使用项目内部路径，移动后可重新安装和编译。

[Windows 工作流](../.github/workflows/windows.yml)在推送到 main、提交拉取请求或手动触发时只执行检查。没有设备的构建机跳过下方两项硬件相关测试。

## 独立模块和真实消费端

`cargo check --workspace --all-features` 会合并特性。Windows CI 还从 Cargo 元数据中逐一选择共享库的每个特性，避免缺失的依赖被其他模块补齐。随后从实际压缩包创建三个独立工作区，安装前端依赖、构建页面、生成应用自己的锁并编译 EXE。

~~~powershell
./.github/scripts/check-features.ps1
$run = Join-Path $env:TEMP ("kit-check-" + [guid]::NewGuid())
./.github/scripts/package-release.ps1 -Destination "$run/dist"
./.github/scripts/check-consumers.ps1 -Distribution "$run/dist" -Destination "$run/apps"
npm.cmd ci --prefix qa --no-audit --no-fund
node qa/consumers.mjs "$run/screens"
~~~

最后两步在有图形桌面的 Windows 机器上运行。`playwright-core` 只连接刚启动的测试进程的本机 WebView2 调试端口。脚本使用 `dev.kit.check.*` 标识和独立目录，覆盖系统关闭、键盘取消、再次启动唤起、重新读取和时钟状态。调试参数只传给测试子进程。真实安装或第三方生产更新服务不在这组检查内。

### 1.2 稳定性审查

- 配置、数据库、缓存、文件和诊断继续由宿主选目录和数据类型。媒体、音频、频谱、捕获、浮窗、更新与下载保留带类型的失败信息，服务异常提供 `code()`，可用于映射本地化消息。`TaskError::source` 保留内部异常。IPC 仅传明确选取的公开内容。
- 热键注销只等待消息线程，采集线程停机后回收，单实例先于其他插件注册。普通窗口记录与浮窗分别管理。任务丢弃、进度倒退、下载上限、取消竞争、更新会话中断和浮窗加载取消均有回归测试。
- `window::ExitRequests` 在编辑器初始化时绑定定向通道。窗口是否收起、触发确认或真正退出由应用决定。主窗重载时清掉旧通道。只有当前主窗拥有确认退出权限。强制结束进程或系统断电不受此保护。

## 发布稳定版本

1. 确认根目录的 `package.json` 版本及接入说明已更新。运行上面的测试，再用下面的命令本地试打包。目标应是尚未创建的目录。

~~~powershell
$tag = "v" + (Get-Content package.json -Raw | ConvertFrom-Json).version
./.github/scripts/package-release.ps1 -Destination .\artifacts\$tag -Tag $tag
~~~

2. 在准备发布的主分支提交上创建带注释的 Git 标签，标签格式为 `v主版本.次版本.修订号`。先核实版本尚未发布，再推送该标签。

~~~powershell
git tag -a $tag -m "TauriDesktopKit $tag"
git push origin "refs/tags/$tag"
~~~

3. 标签推送触发只读检查。工作流会核对标签与脚手架版本，打包 tgz，再从该 tgz 实际导出底座、验证许可和 Cargo 清单、生成 ZIP 与 `SHA256SUMS.txt`。Windows 构建、测试全部通过后，独立发布任务才会取得仓库内容写权限，复核校验值并创建 [GitHub Release](https://github.com/SexyAhri/TauriDesktopKit/releases)。不会向 npm 或 crates.io 发布。
4. 核对发布页的两个附件和校验文件。已分发的标签应保持不动，修正代码时发布新的修订号。

## 实机验收

交互式 Windows 环境可单独执行以下命令。它会读取实际音频端点并短时注册一个空闲组合键，测试结束时释放。

~~~powershell
cargo test --locked -p tauri-desktop-kit --all-features -- --ignored --test-threads=1
~~~

需要修改图形界面时，在真实 WebView2 中分别测试常规桌面宽度和最小窗口。按改动涉及的模块核查以下行为。

| 场景 | 核查内容 |
| --- | --- |
| 窗口与布局 | 按 Ctrl+Shift+S 切换侧栏。宽度不超过 560 像素时切换为横向标签。切页、缩放、重新启动后核对草稿、位置和最大化状态 |
| 偏好与日志 | 即时预览外观，保存后同步独立记录窗。偏好损坏时保留原件，修复后重新读取。日志读取失败不应阻塞偏好保存 |
| 托盘与退出 | 主窗默认收起到托盘。再次启动唤醒同一实例。验证托盘退出和关闭收起选项关闭后的实际退出 |
| 系统集成 | 由用户显式尝试快捷键、通知、粘贴、拖放及另存。开机启动会改变系统登录项，测试后恢复原设置 |
| 下载 | 选择公开仓库，验证下载、取消、离线缓存与另存。示例仅请求默认分支根目录的 README.md |
| 浮窗与音频 | 测试层级、鼠标穿透、全屏避让、拔出设备和停止采样。系统音量调整会影响其他应用，应记录并恢复设备状态 |
| 更新 | 默认不配置正式源。使用隔离环境及自己的已签名包验证下载、取消、未保存内容拦截和升级。签名单测不代表完成真实安装 |

## 示例配置与本地数据

示例标识为 `dev.tauridesktopkit.controlcenter`。Windows 的 `%APPDATA%` 和 `%LOCALAPPDATA%` 下都以该标识作为子目录。

| 位置 | 文件 | 用途 |
| --- | --- | --- |
| 漫游配置 | `preferences.json`、`window-state.json` | 偏好与窗口布局 |
| 本地数据 | `downloads.sqlite3` | 最近 20 条下载记录。正文缓存最多 8 MiB、保留 7 天，每份最多 1 MiB |
| 本地数据 | `logs/events.jsonl`、`logs/events.previous.jsonl` | 当前和上一份运行日志，每份最多 256 KiB |

损坏的布局会回退到默认位置。要重置布局，完全退出应用后将布局文件改名再启动。清理构建缓存时请保留用户配置。便签模板使用各自的应用标识，与控制中心隔离。

示例图标母版为 [mark.svg](../examples/control-center/public/mark.svg)。更新后在已安装示例依赖的仓库根目录生成 Windows 图标，并同步提交两个文件。

~~~powershell
npm.cmd run tauri --prefix examples/control-center -- icon public/mark.svg -o ../../target/kit-icons
Copy-Item -LiteralPath target/kit-icons/icon.ico -Destination examples/control-center/src-tauri/icons/icon.ico
~~~

## 提交范围

- **保留** 源码、清单、构建脚本、模板、权限配置、文档、工作流、共享工作区 `Cargo.lock` 和控制中心 `package-lock.json`。ICO 是编译输入。更新测试的 `test-signature.json` 只含公钥、签名和版本，测试通过 `include_str!` 读取它。
- **本地保留** 开发助手指令、IDE 设置、环境文件、注册表凭据、签名私钥和证书。即使配置了忽略规则，也应在提交前检查暂存内容。
- **可重新生成** `target/`、`node_modules/`、`dist/`、`src-tauri/gen/`、临时日志、压缩包与安装程序。分发包可以作为正式版本的附件另行提供。

变更前用 `git status --ignored --short` 核对目录。提交前运行 `git diff --cached --check` 和 `git diff --cached --stat`，确保只包含当前模块。清理后重新执行本页的安装与构建步骤。
