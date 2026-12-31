# TauriDesktopKit

用于 **Tauri 2** 的 Rust 桌面库、React 组件和项目脚手架。可以从普通窗口、托盘应用或 Windows 挂件开始，也可以只给现有应用接入一项能力。应用自己管理标识、命令、窗口权限和退出行为。

[下载最新版本](https://github.com/SexyAhri/TauriDesktopKit/releases/latest) · [创建与分发](docs/CREATE.md) · [窗口与界面](docs/DESKTOP.md) · [系统与数据服务](docs/SERVICES.md) · [开发与验证](docs/DEVELOPMENT.md) · [MIT 许可证](LICENSE)

本页对应 **2.0.2** 源码。使用时先核对 `package.json` 或 `vendor/versions.json`。旧版接入和迁移见[版本选择](docs/CREATE.md#版本与兼容范围)。

## 新建桌面应用

Windows 开发环境需要 Node.js 22.13+、npm、Rust stable MSVC、Visual Studio C++ 构建工具、Windows SDK 和 WebView2。在仓库根目录运行以下命令。

~~~powershell
npm.cmd run create -- ..\MyApp --template desktop --features window-state --yes
Set-Location ..\MyApp
npm.cmd install
npm.cmd run desktop
~~~

也可以运行 `npm.cmd run create -- --interactive`，逐项选择应用名称、标识、模板、标题栏和模块。使用本地 tgz 创建项目的步骤见[压缩包用法](docs/CREATE.md#从压缩包创建应用)。

| 模板 | 关窗行为 | 适用场景 |
| --- | --- | --- |
| `desktop` | 关闭主窗后退出 | 编辑器、设置工具、工作台 |
| `tray` | 收起到托盘，再次启动唤起原窗口 | 需要后台常驻的工具 |
| `widget` | 主窗收起后挂件可继续显示 | Windows 非激活时钟、桌面信息窗 |

模板内有可保存的便签，可切换主题、显示语言并在退出前确认未保存的内容。默认把公共库放进项目的 `vendor/`，复制项目时无需再克隆同级仓库。首次构建通常需要联网安装第三方依赖。

## 维护脚手架项目

从底座仓库运行命令。先检查应用，再预览修改。指定的目录应包含应用的 `src-tauri/`。也可用本地 tgz 执行相同的子命令。

~~~powershell
node scaffold/cli.mjs version ..\MyApp
node scaffold/cli.mjs doctor ..\MyApp
node scaffold/cli.mjs add events settings --project ..\MyApp --dry-run
node scaffold/cli.mjs diff ..\MyApp --vendor
~~~

用 `add` / `remove` 选择模块，`upgrade` 应用升级，`rollback` 撤销上次写入。默认保留已生成的业务入口。升级前检查 [模板刷新、冲突和回滚范围](docs/CREATE.md#维护已有项目)。重新构建后将应用的锁文件与 `desktop-kit.json` 一起提交。

## 接入已有应用

在应用的 `src-tauri/Cargo.toml` 中固定已发布的 Git 标签，Cargo 会自动获取 Rust 库。以下示例适用于沿用首版的项目。

~~~toml
[dependencies.tauri-desktop-kit]
git = "https://github.com/SexyAhri/TauriDesktopKit.git"
tag = "v1.1.0"
version = "0.1"
features = ["window-state"]
~~~

使用 2.x 时，将 Git 依赖改为 `tag = "v2.0.2"` 和 `version = "2"`，保留应用自己的特性。将应用的 `Cargo.lock` 一起提交，用于锁定实际的 Git 提交。

如果需要将源码放进应用，可从 [GitHub Release](https://github.com/SexyAhri/TauriDesktopKit/releases/latest) 下载独立底座 ZIP，也可以在底座仓库根目录导出公共库，目标选择新目录或空目录。

~~~powershell
npm.cmd run create -- ..\KitExport --vendor-only
~~~

把导出的 `vendor/` 目录放到应用根目录，与 `src-tauri/` 同级。选择此方式时用以下配置替代 Git 依赖。

~~~toml
[dependencies]
tauri-desktop-kit = { path = "../vendor/tauri-desktop-kit", version = "2", features = ["window-state"] }
~~~

上面的路径示例适用于 2.x 的独立包。默认提供 `window` 模块，其余能力由 Cargo 特性控制。无需 React 时可以只引入 Rust 库。前端可按需引用 `react-window`、`react-shell`、`react-ui`、`theme` 和 `i18n`。多项目维护可选择[本地联调或固定 Git 提交](docs/CREATE.md#多个项目共享一个版本)。本仓库未发布到 npm 或 crates.io。

## 按功能查找

| 要做的事 | 接入指南 |
| --- | --- |
| 恢复窗口位置、复用工具窗、单实例和托盘 | [窗口生命周期](docs/DESKTOP.md#布局与恢复) |
| 在指定窗口之间同步状态，按需释放监听 | [定向事件](docs/DESKTOP.md#定向事件) |
| 组合自定义标题栏、导航、主题和 shadcn 控件 | [React 组件](docs/DESKTOP.md#接入界面组件) |
| 设置浮窗层级、鼠标穿透与全屏避让 | [透明浮窗](docs/DESKTOP.md#透明浮窗) |
| 按顺序启动、按需激活和释放可信插件 | [插件生命周期](docs/SERVICES.md#组合可信服务) |
| 选择应用目录、迁移配置、查看和恢复备份 | [配置与恢复](docs/SERVICES.md#迁移与恢复配置) |
| 保存偏好、记录错误、开机启动和快捷键 | [应用服务](docs/SERVICES.md#保存偏好和记录错误) |
| 使用文件对话框、剪贴板和通知 | [系统集成](docs/SERVICES.md#打开文件和交换文本) |
| 管理 SQLite、缓存、可取消的任务和下载 | [数据与任务](docs/SERVICES.md#迁移数据库和管理缓存) |
| 读取媒体会话、管理输出设备、分析频谱 | [媒体与音频](docs/SERVICES.md#控制媒体和输出设备) |
| 检查更新、验签和移交安装 | [签名更新](docs/SERVICES.md#检查并安装签名更新) |

## 运行控制中心

[控制中心](examples/control-center)展示多窗口、系统服务与公共组件的组合用法。在仓库根目录执行以下命令。

~~~powershell
npm.cmd ci --prefix examples/control-center
npm.cmd run build --prefix examples/control-center
cargo run --locked -p desktop-kit-demo
~~~

从 GitHub 安装的 v2.0.1 及后续正式版本可在「关于」中检查更新，并可选在启动时检查或下载。使用 v2.0.0 或更早版本时，先从 [GitHub Release](https://github.com/SexyAhri/TauriDesktopKit/releases/latest) 手动安装一次新版。应用内安装前会验证签名并请求确认。

当前主要在 Windows x64 验证。设备、快捷键和浮窗等能力有平台限制，详见各模块指南。测试命令、源码提交范围和构建说明见[开发与验证](docs/DEVELOPMENT.md)。
