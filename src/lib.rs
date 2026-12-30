//! 可按需组合的 Tauri 2 桌面服务。默认提供 [`window`]，不自动注册命令、
//! 更改权限或接管退出。应用管理自己的标识、业务数据和窗口生命周期。
//!
//! 在 Tauri 配置中将普通窗口设为初始隐藏，首次显示前按当前工作区调整尺寸。
//! 下例在四周各留 16 个逻辑像素，最后由应用决定是否显示和聚焦。
//!
//! ```no_run
//! use tauri::{Runtime, WebviewWindow};
//! use tauri_desktop_kit::window;
//!
//! fn open_main<R: Runtime>(main: &WebviewWindow<R>) -> tauri::Result<()> {
//!     window::fit_configured(main, 16)?;
//!     window::reveal(main)
//! }
//! ```
//!
//! # 可选能力
//!
//! | 任务 | Cargo 特性 |
//! | --- | --- |
//! | 布局恢复、工具窗复用、窗口背景与浮窗 | `window-state`、`window-reuse`、`window-effects`、`overlay` |
//! | 单实例、托盘、自启动与应用信息 | `single-instance`、`tray`、`autostart`、`app-info` |
//! | 应用目录、偏好、配置迁移与恢复 | `paths`、`preferences`、`settings` |
//! | 事件、可信服务、错误与日志 | `events`、`plugins`、`errors`、`diagnostics` |
//! | 数据库、缓存、任务与下载 | `sqlite`、`cache`、`tasks`、`downloads` |
//! | 快捷键、通知、剪贴板与文件 | `global-shortcut`、`notifications`、`clipboard`、`files` |
//! | 媒体会话、音频端点、回环采集与频谱 | `media`、`audio`、`capture`、`spectrum` |
//! | 验签更新与离线恢复 | `updater`、`update-cache` |
//!
//! 具体平台支持见各模块。运行 `cargo doc -p tauri-desktop-kit --all-features --no-deps`
//! 可查看全部模块。启用特性只引入相关依赖，系统授权和前端 IPC 仍由宿主配置。

#[cfg(feature = "app-info")]
pub mod app_info;
#[cfg(feature = "audio")]
pub mod audio;
#[cfg(feature = "autostart")]
pub mod autostart;
#[cfg(feature = "cache")]
pub mod cache;
#[cfg(feature = "capture")]
pub mod capture;
#[cfg(feature = "clipboard")]
pub mod clipboard;
#[cfg(feature = "diagnostics")]
pub mod diagnostics;
#[cfg(feature = "downloads")]
pub mod downloads;
#[cfg(feature = "errors")]
pub mod errors;
#[cfg(feature = "events")]
pub mod events;
#[cfg(feature = "files")]
pub mod files;
#[cfg(feature = "single-instance")]
pub mod instance;
#[cfg(feature = "media")]
pub mod media;
#[cfg(feature = "notifications")]
pub mod notification;
#[cfg(feature = "overlay")]
pub mod overlay;
#[cfg(feature = "paths")]
pub mod paths;
#[cfg(feature = "plugins")]
pub mod plugins;
#[cfg(feature = "preferences")]
pub mod preferences;
mod service_error;
#[cfg(feature = "settings")]
pub mod settings;
#[cfg(feature = "global-shortcut")]
pub mod shortcut;
#[cfg(feature = "spectrum")]
pub mod spectrum;
#[cfg(feature = "sqlite")]
pub mod sqlite;
#[cfg(feature = "tasks")]
pub mod tasks;
#[cfg(feature = "tray")]
pub mod tray;
#[cfg(feature = "updater")]
pub mod updater;
pub mod window;
#[cfg(feature = "window-effects")]
pub mod window_effects;
#[cfg(feature = "window-state")]
pub mod window_state;
