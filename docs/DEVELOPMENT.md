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
- 控制中心采用 Windows x64 按用户安装，更新下载完整安装包。用同一工具链重建 v1.1.0，再用 bsdiff4 1.4.4 与 2.0.0 本地构建对比。新版 NSIS 为 4,117,972 字节，差分为 4,074,623 字节，仅节省 1.05%。单独 EXE 的差分节省 88.27%，需要另一套替换和失败恢复流程。两份补丁都能逐字节还原对应的新文件。尺寸随版本和工具链变化，当前保留完整包验签及 NSIS 交接。
- 复核安装包时，可在不执行安装的情况下解出 `desktop-kit-demo.exe`。本次解包与同次构建的独立 EXE 仅有 3 个字节不同。Tauri 打包时把 `__TAURI_BUNDLE_TYPE_VAR_UNK` 改成 `__TAURI_BUNDLE_TYPE_VAR_NSS`，表示按 NSIS 安装。校验分发文件时仍需分别核对各自的 SHA-256。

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
4. 正式仓库提供上述四个附件、校验文件、`latest.json` 与 `-setup.exe.sig`。派生仓库可只分发普通安装包。实际安装、升级、数据留存和卸载可运行下面的隔离验收。已分发的标签应保持不动。

### 启用签名更新与回滚

为 `v*` 发布标签设置启用状态的 GitHub 标签规则集，禁止更新和删除标签，允许维护者创建标签。仓库变量 `DESKTOP_KIT_UPDATE_PUBLIC_KEY` 填 Tauri 公钥文件的完整文本，机密 `TAURI_SIGNING_PRIVATE_KEY` 填私钥文件内容，`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 填对应口令。正式仓库缺少公钥、公钥与 `.github/control-center-update.pub` 不一致或标签未受保护时，发布检查会在打包前失败。发布任务也会检查签名附件齐全，避免让最新发行版缺少已安装客户端读取的更新清单。普通分支、拉取请求及手动运行不签名。构建和验签步骤都不接收 Tauri 签名机密。

v2.0.1 是控制中心首次启用线上更新的版本。使用 v2.0.0 或更早版本时，请从 Release 手动安装一次新版本。之后在「关于」中选择手动检查、启动时检查或启动时检查并下载，安装始终需要确认。发布者应单独保管签名私钥及口令的备份。已安装的应用继续用内置公钥验签，直接更换仓库密钥会使现有客户端拒绝新签名。

更新源是当前仓库 `releases/latest/download/latest.json`，安装包指向特定版本。自有产品应使用自己的发布源和密钥。若已发布版本出现回归，先停止提供问题包，基于最近验证通过的代码保留必要的数据兼容迁移，使用**高于已分发版本**的修订号重新构建和签名。验证从问题版本与上一稳定版本升级时均保留数据，再发布修复版。离线已缓存的问题包仍需用户主动放弃，撤下线上清单不会撤销本地有效签名。不要重写标签、覆盖同版本包、允许降级或跳过验签。

### Windows 代码签名

Windows Authenticode 使用受信任的代码签名证书，与 Tauri 更新验签使用的密钥分别管理。启用时将证书指纹填入 `DESKTOP_KIT_AUTHENTICODE_THUMBPRINT`，将支持 RFC 3161 的 HTTPS 时间戳地址填入 `DESKTOP_KIT_AUTHENTICODE_TIMESTAMP_URL`。在临时 GitHub Windows runner 上使用可导入 PFX 时，将其 Base64 内容和口令分别存为 `DESKTOP_KIT_AUTHENTICODE_PFX_BASE64` 和 `DESKTOP_KIT_AUTHENTICODE_PFX_PASSWORD` 两个仓库机密。不可导出的证书需由它所在的签名环境提供，不要导出或提交私钥。

流水线先验证两份 Windows 文件的构建摘要，再用 SignTool 签名和请求时间戳。Windows 确认证书指纹、信任链和时间戳后才替换校验和，最后从签名后的安装包生成 Tauri 更新签名。`DESKTOP_KIT_AUTHENTICODE_THUMBPRINT` 尚未配置时跳过 Windows 代码签名，正式 Tauri 更新签名仍为必需项。

## 实机验收

先在 `examples/control-center` 和 `qa` 安装已锁定的 npm 依赖。以下命令在 PowerShell 7 中执行，使用不同的空结果目录。安装包签名测试见上文。

~~~powershell
$qa = Join-Path $env:TEMP ("desktop-qa-" + [guid]::NewGuid())
./qa/check-center.ps1 -Results "$qa/center"
./qa/check-performance.ps1 -Results "$qa/performance" -Starts 5 -Cycles 24 -Minutes 35 -Rebuilds 14
~~~

在已安装 WebView2 的交互式 Windows 桌面执行 `node qa/install-flow.mjs`，可以用两个一次性版本测试真实的 NSIS 安装与升级。这个用例使用独立应用标识、安装目录、配置和测试密钥。它保存偏好，通过应用内更新下载、验签、移交安装并验证自动重启，然后执行卸载并核对数据仍在。回环更新源仅用于调试测试。正式应用继续使用 HTTPS 更新源。

- `check-center.ps1` 验证布局恢复、浅深色、窗口授权、外观同步、过期销毁、首次下载及中断恢复。`center.mjs` 从侧栏快捷键切换到窄窗横向导航，再返回桌面宽度，核对焦点、编辑区宽度、草稿和取消退出。焦点模拟会改变 WebView2 的页面可见性，`visibility.mjs` 使用独立调试连接检查真实的 `document.hidden`、时钟不抢焦点和快速唤醒。
- `motion.mjs` 由控制中心检查调用。它采集侧栏过渡期间的实际宽度与边缘位置，验证快速折返、折叠后的焦点、宽窄窗切页、确认框开合和退出取消后的草稿。分别用应用的减弱动效开关和 WebView2 的系统偏好模拟验证瞬时收起，保留 Radix 卸载所需的动画结束事件。
- 多显示器环境下，控制中心检查会把测试窗口移到每个显示器并移回原屏，等待 WebView2 更新缩放并核对窗口大小仍在工作区内。结果会记录各屏缩放。同缩放设备无法验证混合 DPI，实际拔屏和休眠恢复应在隔离设备单独进行。
- 双显示器的人工验收可运行 `node qa/hardware.mjs <独立 QA 程序> <新结果目录> <编译时的 kit-qa 标识>`。用 `check-center.ps1` 构建的程序复制到新目录后执行。脚本通过 `status.json` 提示变更副屏缩放、拔插屏幕、短暂休眠和恢复原缩放。脚本只移动自己的窗口，不调整操作系统设置。休眠回归以 Windows 的唤醒事件和同一进程中仍可读的临时草稿为依据。
- Windows 11 实机使用两台 2560 × 1440 显示器，缩放分别为 100% 与 125%。窗口跨屏时 DPI 正确更新，拔线后窗口回到可用屏幕且重新打开可见，插回后可再次移至副屏。S3 睡眠唤醒后重新连接 WebView2 调试端口，确认原应用进程和未保存草稿仍在。
- `desktop-rehearsal.yml` 只在验证分支推送或手动运行时执行，用隔离程序重演 Windows 界面与安装更新。它与发布任务分开，运行时不接收签名机密。Linux 与 macOS 工作流验证公共库、脚手架和前端构建，不生成该平台的控制中心安装器。
- Windows 的新版 WebView2 在高权限进程中可能忽略调试参数环境变量。调试版控制中心仅在经过识别的 QA 标识与独立配置目录下，通过 WebView2 接口传入固定的回环地址和测试端口。正式打包会检查程序中没有这个测试入口。
- `settings.mjs` 由控制中心检查调用，仅在新建的测试配置中写入旧版、外部修改、损坏和高版本数据。检查读取不会改写旧文件，保存后按顺序迁移，备份在确认前变化时拒绝恢复，损坏原件逐字节保留，高版本不能恢复覆盖。不要将测试脚本指向用户数据目录。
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

### 2.0.0 本地验收

Windows 11 x64，WebView2 158.0.4370.33，Tauri 2.13.1，Rust 1.99.1 MSVC，Node.js 26.13.1。用 Git 导出的源码及新的 Cargo 输出目录构建，复用本机依赖下载缓存及 NSIS 工具。控制中心与生成应用使用独立标识和配置，未改动其他产品。

- 最小库和 29 个特性分别编译，格式、Clippy、Rustdoc、TypeScript 和 Vite 通过。脚手架与语言包 32 项测试通过。默认库 7 项与全特性库 107 项有重叠，控制中心另有 15 项。三项有运行条件的测试分别在真实音频端点、空闲快捷键和临时签名包上通过。
- 从 tgz 生成普通窗口、托盘和挂件，分别安装、编译并在 WebView2 中打开。把独立 ZIP 解压至带空格与中文的另一目录，核对 82 个文件，重建后可保存和读回中文便签。另以本地 Git 的首版标签及本次底座提交构建两个挂件，验证不依赖同级源码目录。
- 以首版挂件验证两次升级、两次回滚和四次启动。自定义业务文件、应用标识与偏好保留，81 个源文件逐字节还原。依赖锁与构建输出不计入源文件数。
- 控制中心验证明暗主题、窄窗、侧栏、草稿、设置备份、日志和时钟同步、云母与亚克力、下载中断以及本地更新源。设备只有一个显示器，跨屏、断屏和混合 DPI 用几何测试覆盖。未做真实覆盖安装、生产密钥签名、Authenticode 签名或远程发布。

#### 启动与工具窗

基准为本轮拆分资源和引入短时复用前的控制中心。以下均为优化构建。资源量是窗口首次进入时的解压后字节数。重开用时取两组测试第 2 至 12 轮的中位数。前一组重新创建窗口，后一组在 8 秒内复用。启动数据含独立调试连接，当时另有构建任务，不能据此认定启动提速。

| 指标 | 调整前 | 2.0.0 |
| --- | ---: | ---: |
| 主窗口 JS / CSS | 536,272 / 74,670 | 487,236 / 61,793 |
| 记录窗 JS / CSS | 536,272 / 74,670 | 488,351 / 64,150 |
| 时钟 JS / CSS | 536,272 / 74,670 | 268,663 / 2,002 |
| 首次启动 | 1,451 ms | 1,708 ms |
| 后四次启动中位数 | 1,404 ms | 1,444 ms |
| 内页首访 / 再访中位数 | 37.4 / 14.1 ms | 53.0 / 17.5 ms |
| 记录窗重开 | 311.7 ms | 56.7 ms |
| 时钟重开 | 239.7 ms | 50.1 ms |

停止编译后，按两版轮流先启动的顺序复测 6 组。每组分别新建应用与 WebView2 配置，保存一次设置，退出并在同一配置下重启。24 次启动均正常退出，未清空操作系统文件缓存。调整前和 2.0.0 的新配置首启中位数分别为 1,498.2 和 1,522.3 ms，复用配置重启分别为 1,302.4 和 1,377.8 ms。新版两项的中位数都略高，逐组比较两版各有 3 组更快，未观察到稳定的启动提速。按需加载减少了首屏资源，代价是首次访问内页需要加载对应代码。重开耗时的改善仅适用于短时复用的工具窗。

对比 14 轮过期重建，单独隐藏原生窗口时，前后两次空闲采样的宿主句柄从 362 增至 390。原型同时隐藏 WebView 后，两次都为 356，整个进程树句柄从 4,013 增至 4,237。宿主和 WebView2 子进程要分别观察。短时复用保留两张页面和唤醒监听，会增加暂时的内存占用。只对可丢弃内容的工具窗启用，业务仍应显式停止计时和订阅。

2.0.0 运行时先做 24 轮快速开关，在第 1 轮及后续每 4 轮采样，7 个采样点的宿主句柄都是 389。第 24 轮后仍保留三个 WebView，进程树私有内存为 478.5 MiB，两个工具窗销毁并空闲 10 秒后为 265.6 MiB。接着连续采样 35 分钟，每五分钟重开一次。分钟末私有内存为 253.2～263.5 MiB，宿主句柄为 353～360 个，单核 CPU 占用中位数 0.077%，按时长加权平均 0.138%。最后一次开关后的空闲采样为 268.3 MiB。

随后额外执行 14 轮开关，每轮都等待两个工具窗过期销毁。各轮只剩一个 WebView，宿主句柄均为 356。再空闲 30 秒后，进程树私有内存为 269.4 MiB，进程树句柄为 4,193，与这 14 轮前的 268.3 MiB 和 4,193 个相近。五次启动在退出后都回收了采样期间观察到的进程。这组结果只覆盖上述运行环境和时长。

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
