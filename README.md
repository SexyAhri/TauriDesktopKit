# TauriDesktopKit

用于 **Tauri 2** 的 Rust 桌面库、React 组件和项目脚手架。可以从普通窗口、托盘应用或 Windows 挂件开始，也可以只给现有应用接入一项能力。应用自己管理标识、命令、窗口权限和退出行为。

[下载最新版本](https://github.com/SexyAhri/TauriDesktopKit/releases/latest) · [创建与分发](docs/CREATE.md) · [窗口与界面](docs/DESKTOP.md) · [系统与数据服务](docs/SERVICES.md) · [开发与验证](docs/DEVELOPMENT.md) · [MIT 许可证](LICENSE)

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

模板内有可保存的便签，用来验证本地读写、主题和窗口行为。默认把公共库放进项目的 `vendor/`，复制项目时无需再克隆同级仓库。首次构建通常需要联网安装第三方依赖。

## 接入已有应用

在应用的 `src-tauri/Cargo.toml` 中固定 Git 标签，Cargo 会自动获取 Rust 库。若已有同名依赖，替换原来的 `path`，保留应用自己的特性。

~~~toml
[dependencies.tauri-desktop-kit]
git = "https://github.com/SexyAhri/TauriDesktopKit.git"
tag = "v1.1.0"
version = "0.1"
features = ["window-state"]
~~~

Git 标签标识底座整套发行版，`version` 约束 Rust 库的版本。将应用的 `Cargo.lock` 一起提交，用于锁定实际的 Git 提交。

如果需要将源码放进应用，可从 [GitHub Release](https://github.com/SexyAhri/TauriDesktopKit/releases/latest) 下载独立底座 ZIP，也可以在底座仓库根目录导出公共库，目标选择新目录或空目录。

~~~powershell
npm.cmd run create -- ..\KitExport --vendor-only
~~~

把导出的 `vendor/` 目录放到应用根目录，与 `src-tauri/` 同级。选择此方式时用以下配置替代 Git 依赖。

~~~toml
[dependencies]
tauri-desktop-kit = { path = "../vendor/tauri-desktop-kit", features = ["window-state"] }
~~~

默认只有窗口适配和复用功能。无需 React 时可以只引入 Rust 库。多项目维护可选择[本地联调或固定 Git 提交](docs/CREATE.md#多个项目共享一个版本)。本仓库未发布到 npm 或 crates.io。

## 按功能查找

| 要做的事 | 接入指南 |
| --- | --- |
| 恢复窗口位置、复用工具窗、单实例和托盘 | [窗口生命周期](docs/DESKTOP.md#布局与恢复) |
| 组合自定义标题栏、导航、主题和 shadcn 控件 | [React 组件](docs/DESKTOP.md#接入界面组件) |
| 设置浮窗层级、鼠标穿透与全屏避让 | [透明浮窗](docs/DESKTOP.md#透明浮窗) |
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

当前主要在 Windows x64 验证。设备、快捷键和浮窗等能力有平台限制，详见各模块指南。测试命令、源码提交范围和构建说明见[开发与验证](docs/DEVELOPMENT.md)。
