# 开发与验证

## 仓库结构

| 路径 | 职责 |
| --- | --- |
| `src/`、`Cargo.toml`、`build.rs` | 共享 Rust 库，按 Cargo 特性组合，默认只启用窗口模块 |
| `packages/` | `i18n`、`react-ui`、`react-window`、`react-shell` 和 `theme` 的前端源码 |
| `examples/control-center/` | 独立的 Tauri 2 应用，维护自身命令、权限、图标和退出语义 |
| `scaffold/` | Node 命令、生成逻辑、图标、模板和黑盒测试 |
| `qa/` | 旧版迁移、真实 WebView2、启动与资源测量、临时签名和文档检查 |
| `docs/` | [规划](PLAN.md)、[创建](CREATE.md)、[窗口与界面](DESKTOP.md)、[服务](SERVICES.md)以及本指南 |

2.0 起，脚手架、Rust 库、五个前端包和控制中心按同一版本交付。版本变更时同步检查 Cargo、npm、Tauri 清单、库之间的依赖约束及两份锁文件。默认项目和单独导出的 `vendor/versions.json` 记录当次包含的版本。新建应用有独立的 0.1.0 初始版本及锁文件。

## 从干净检出构建

Windows x64 使用 Git、Node.js 22.13+、npm、Rust stable MSVC、Visual Studio C++ 构建工具、Windows SDK 和 WebView2。建议使用 Node.js 24。以下命令从仓库根目录运行。根目录的脚手架只使用 Node 内置模块，示例前端需要安装依赖。

~~~powershell
npm.cmd test
node qa/check-release.mjs
npm.cmd ci --prefix examples/control-center
npm.cmd run build --prefix examples/control-center
node qa/check-chunks.mjs
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo doc --locked --all-features --no-deps -p tauri-desktop-kit
node qa/check-guides.mjs
cargo test --locked --no-default-features
cargo test --locked --workspace --all-features
cargo build --locked -p desktop-kit-demo
~~~

Tauri 在编译控制中心时读取 `examples/control-center/dist`，应先构建前端。`check-chunks.mjs` 检查各窗口的静态依赖和按需入口。`check-guides.mjs` 直接编译桌面和服务指南中的 Rust、TS、TSX 示例，解析 JSON，不执行示例。它使用临时目录和离线 Cargo，先完成全特性构建以备齐依赖。不同源码快照做对照测试时分别指定 `CARGO_TARGET_DIR`，避免同名同版本的构建缓存干扰结果。

单独开发 Rust 库时可直接运行 `cargo test --locked --all-features`。运行 `npm.cmd run tauri --prefix examples/control-center -- dev` 启动开发窗口，Vite 监听 127.0.0.1 的 1422 端口。生成优化版 EXE 用以下命令。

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
node qa/check-migration.mjs "$run/dist" "$run/migration" --desktop
~~~

最后两步在有图形桌面的 Windows 机器上运行。`playwright-core` 只连接刚启动的测试进程的本机 WebView2 调试端口。脚本使用 `dev.kit.check.*` 或 `dev.kit.qa.*` 标识和独立目录，覆盖系统关闭、键盘取消、再次启动唤起、重新读取和时钟状态。调试参数只传给测试子进程。真实安装或第三方生产更新服务不在这组检查内。

迁移检查以 `scaffold/v1.1.0.json` 中的完整提交号导出原版脚手架，需要 Git 历史中有该对象。从检出的仓库根目录运行。在仅有源码 ZIP 的环境中，可以从包含这个提交的本地仓库调用 ZIP 里的脚本。CI 省略 `--desktop`，仍会构建原版、只更新底座、刷新模板和两次回滚后的应用。逐个核对业务文件、应用标识、预览和实际差异，确认维护命令保留两份锁文件，由 npm、Cargo 更新依赖。实机模式还检查旧版便签和深色主题、新版英文时钟、草稿拦截及回滚后读取新版保存的内容。

### 1.2 稳定性审查

- 配置、数据库、缓存、文件和诊断继续由宿主选目录和数据类型。媒体、音频、频谱、捕获、浮窗、更新与下载保留带类型的失败信息，服务异常提供 `code()`，可用于映射本地化消息。`TaskError::source` 保留内部异常。IPC 仅传明确选取的公开内容。
- 热键注销只等待消息线程，采集线程停机后回收，单实例先于其他插件注册。普通窗口记录与浮窗分别管理。任务丢弃、进度倒退、下载上限、取消竞争、更新会话中断和浮窗加载取消均有回归测试。
- `window::ExitRequests` 在编辑器初始化时绑定定向通道。窗口是否收起、触发确认或真正退出由应用决定。主窗重载时清掉旧通道。只有当前主窗拥有确认退出权限。强制结束进程或系统断电不受此保护。

## 安装包与更新演练

在 Windows x64 上安装控制中心和 QA 依赖后执行。第一条测试依赖已构建的前端和可交互的 WebView2。第二条从源码构建优化版及 NSIS，首次构建需要下载 Tauri 的 NSIS 工具。

~~~powershell
node qa/updates.mjs
node qa/installer.mjs
~~~

- 两个脚本均创建一次性测试密钥并在结束时删除私钥。`updates.mjs` 只在回环地址提供签名文本，验证手动与启动策略、取消、断网、旧版本、验签错误、未保存工作、离线恢复及损坏缓存。它会打开确认框并取消。
- `installer.mjs` 在构建目录的 `qa-installer-*` 下生成仅供测试的分发物。检查应用版本、安装范围、禁止降级、中英文、内嵌更新源与公钥。单独签名后，使用和应用相同的插件解析 `latest.json`，对安装包验签，再对改动了一个字节的内存副本检查拒绝结果。不会执行安装器。禁止分发本地测试包。
- 控制中心采用 Windows x64 按用户安装，更新下载完整安装包。一次本地比较以 v1.1.0 源码重建的 NSIS 为基准，对 1.8 阶段的安装包使用 bsdiff4 1.4.4。新版 4,096,421 字节，差分 4,052,993 字节，节省 1.06%，应用补丁后逐字节相同。单独 EXE 的差分节省 88.36%，需要另一套替换和失败恢复流程。尺寸随版本和工具链变化。当前保留安装包验签及 NSIS 交接。

## 发布稳定版本

1. 确认 `node qa/check-release.mjs` 通过，接入说明与待发版本一致。运行上面的测试，再用下面的命令本地试打包。目标应是尚未创建的目录。参数 `-Tag` 仅用于检查版本，不创建标签或发布。

~~~powershell
$tag = "v" + (Get-Content package.json -Raw | ConvertFrom-Json).version
./.github/scripts/package-release.ps1 -Destination .\artifacts\$tag -Tag $tag
./.github/scripts/package-windows.ps1 -Destination .\artifacts\$tag -Tag $tag
~~~

2. 在准备发布的主分支提交上创建带注释的 Git 标签，标签格式为 `v主版本.次版本.修订号`。先核实版本尚未发布，再推送该标签。

~~~powershell
git tag -a $tag -m "TauriDesktopKit $tag"
git push origin "refs/tags/$tag"
~~~

3. 标签推送触发只读检查。工作流核对清单、锁文件、内部依赖和 tgz 文件列表，从实际压缩包导出底座，逐文件与源码核对后生成 ZIP。Windows 打包先验证同版本附件，再映射编译路径、检查应用标识、版本和 NSIS 配置。Windows 测试通过后，独立发布任务才取得仓库内容写权限，复核 `SHA256SUMS.txt` 并创建 [GitHub Release](https://github.com/SexyAhri/TauriDesktopKit/releases)。不会向 npm 或 crates.io 发布。
4. 默认提供上述四个附件和校验文件。可选更新签名另附 `latest.json` 与 `-setup.exe.sig`。请在隔离设备核对全新安装、覆盖升级、启动、用户数据和卸载。已分发的标签应保持不动。

### 启用签名更新与回滚

仅在受保护的发布标签上启用。仓库变量 `DESKTOP_KIT_UPDATE_PUBLIC_KEY` 填 Tauri 公钥文件的完整文本，机密 `TAURI_SIGNING_PRIVATE_KEY` 填私钥文件内容，`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 填对应口令。普通分支、拉取请求及手动运行不签名。发布标签配置公钥后，缺少签名材料或验签失败将终止发布。未配置公钥时控制中心不包含此更新源。构建和验证步骤都不接收签名机密。该签名用于 Tauri 更新器，Windows Authenticode 需由发布者另行安排。

更新源是当前仓库 `releases/latest/download/latest.json`，安装包指向特定版本。自有产品应使用自己的发布源和密钥。若已发布版本出现回归，先停止提供问题包，基于最近验证通过的代码保留必要的数据兼容迁移，使用**高于已分发版本**的修订号重新构建和签名。验证从问题版本与上一稳定版本升级时均保留数据，再发布修复版。离线已缓存的问题包仍需用户主动放弃，撤下线上清单不会撤销本地有效签名。不要重写标签、覆盖同版本包、允许降级或跳过验签。

## 实机验收

先在 `examples/control-center` 和 `qa` 安装已锁定的 npm 依赖。以下命令在 PowerShell 7 中执行，使用不同的空结果目录。安装包签名测试见上文。

~~~powershell
$qa = Join-Path $env:TEMP ("desktop-qa-" + [guid]::NewGuid())
./qa/check-center.ps1 -Results "$qa/center"
./qa/check-performance.ps1 -Results "$qa/performance" -Starts 5 -Cycles 24 -Minutes 35 -Rebuilds 14
~~~

- `check-center.ps1` 验证布局恢复、浅深色、窄窗、键盘操作、窗口授权、外观同步、暂停和恢复、过期销毁、首次下载及中断恢复。焦点模拟会改变 WebView2 的页面可见性，`visibility.mjs` 使用独立调试连接检查真实的 `document.hidden`、时钟不抢焦点和快速唤醒。
- `check-performance.ps1` 复制优化版程序，在新目录中启动。`Starts` 指独立进程次数，首个使用新的应用与 WebView2 配置，未清空系统缓存。`Cycles` 快速开关记录窗和时钟，`Minutes` 每分钟采样、每五分钟重建，`Rebuilds` 每次等两窗过期销毁后再开。后两项默认为 0。短测约一分钟，以上长测需预留约 45 分钟及编译时间。只使用测试配置，不在此过程中采样声音、改音量、触碰剪贴板或切换登录启动。
- `samples.jsonl` 保留已完成轮次，`performance.json` 在所有启动、草稿和退出检查通过后生成。首屏时间含进程启动、调试连接及等待可用控件后两帧。切页时间从点击到目标可用后的下一帧。JS 和 CSS 记录解压后的资源字节。不同窗口可能共用缓存，不应将各窗资源量直接相加。
- 进程树使用 PID、创建时间和父子关系核对。工作集相加可能重复计算共享页，比较时优先使用私有内存。GPU 进程的私有内存不能等同于显存。空闲 CPU 表示两次快照中均存活的进程使用的单核百分比，期间退出的短时任务不计入。调试连接及其他程序负载会影响数据。脚本另行核对观测到的进程是否退出。

交互式 Windows 环境可单独执行以下命令。它会读取实际音频端点并短时注册一个空闲组合键，测试结束时释放。

~~~powershell
cargo test --locked -p tauri-desktop-kit --all-features -- --ignored --skip updater::tests::release_bundle --test-threads=1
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
| 漫游配置和缓存 | `update-policy.json`、`pending-update.bin` | 仅配置更新源后使用。分别保存启动策略与完整更新包 |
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
