# 系统与数据服务

在宿主的 `src-tauri/Cargo.toml` 里按任务选择特性。只启用应用会调用的模块。路径和版本管理见[创建与分发](CREATE.md)，窗口、托盘和 React 组件见[桌面与界面](DESKTOP.md)。

| 要完成的任务 | Cargo 特性 | 同时启用 |
| --- | --- | --- |
| [组合可信服务](#组合可信服务) | `plugins` | 无额外运行时 |
| [保存偏好和记录错误](#保存偏好和记录错误) | `preferences`、`diagnostics`、`app-info` | `diagnostics` 启用 `errors`，也可单用 `errors` |
| [迁移与恢复配置](#迁移与恢复配置) | `paths`、`settings` | `settings` 启用 `preferences` 和 `paths` |
| [登录启动与快捷唤起](#登录启动与快捷唤起) | `autostart`、`global-shortcut` | |
| [打开文件和交换文本](#打开文件和交换文本) | `files`、`clipboard`、`notifications` | |
| [迁移数据库和管理缓存](#迁移数据库和管理缓存) | `sqlite`、`cache` | `cache` 启用 `sqlite` |
| [下载与取消任务](#下载与取消任务) | `tasks`、`downloads` | `downloads` 启用 `tasks` |
| [控制媒体和输出设备](#控制媒体和输出设备) | `media`、`audio` | |
| [分析输出频谱](#分析输出频谱) | `capture`、`spectrum` | `capture` 启用 `spectrum` |
| [检查并安装签名更新](#检查并安装签名更新) | `updater`，跨进程恢复加 `update-cache` | 由宿主配置 Tauri 更新源、签名和安装决定 |

例如，已有应用需要偏好、运行记录、下载与缓存，使用项目内底座时可采用以下配置。

~~~toml
[dependencies]
tauri-desktop-kit = { path = "../vendor/tauri-desktop-kit", version = "2", features = [
    "preferences", "diagnostics", "downloads", "cache"
] }
serde = { version = "1", features = ["derive"] }
~~~

**宿主按窗口分配权限**，先在 Rust 端定义业务命令，再用[权限清单](../examples/control-center/src-tauri/permissions/control-center.toml)分组，最后在[窗口配置](../examples/control-center/src-tauri/tauri.conf.json)中绑定窗口标签。控制中心只给 `main` 分配设置、文本、下载、声音和更新权限。记录窗可以查日志，时钟窗没有这些权限。路径、SQL、下载源、通知身份和更新参数留在 Rust 端。

登录启动、全局快捷键、通知、剪贴板、原生文件选择器、媒体会话、音频端点与输出回环**依赖 Windows**。其他目标返回 `Unsupported`。普通文件读写和纯 Rust 频谱分析可独立使用。同步文件、数据库、媒体与设备调用可能阻塞，在异步命令中使用 `tauri::async_runtime::spawn_blocking`，避免持有互斥锁等待网络或用户操作。

## 组合可信服务

`plugins` 仅管理宿主编译进来的 Rust 服务，不扫描目录、不执行脚本，也不生成 Tauri 命令或权限。每个应用或子系统拥有自己的 `Registry<C>`。`C` 可以是启动参数、`AppHandle` 或 `Path`，只在激活期间借用。

~~~rust
use std::{fs::File, path::Path};
use tauri_desktop_kit::plugins::{Lease, Plugin, Registry};

fn open(path: &Path) -> Result<Registry<Path>, tauri_desktop_kit::plugins::Error> {
    let mut services = Registry::new();
    services.register(Plugin::new("source", |file: &Path| {
        Ok(Lease::hold(File::open(file)?))
    }).lazy())?;
    services.validate()?;
    services.activate("source", path)?;
    Ok(services)
}
~~~

通过 `.requires(&["source"])` 指定前置服务。`start` 按注册顺序依次激活非延迟服务及其依赖，`activate` 仅启动指定分支。两者均在调用前校验完整依赖图并跳过已运行项。`Error::Missing` 标明依赖双方，`Cycle` 包含闭合路径，`Start` 保留原错误来源。`running()` 返回实际激活顺序。`stop` 拒绝移除仍有使用者的服务。`shutdown` 和注册表析构逆序释放资源，显式关闭后可再次激活。

启动回调先在本地取得资源，成功后返回 `Lease::hold(resource)` 或 `Lease::new(move || cleanup())`。失败时仅撤回当前调用新增的资源。清理回调不能 panic，也不应再次进入同一注册表。需要用户确认的保存和退出策略留给宿主。放入 Tauri 状态时避免把强引用的 `AppHandle` 捕获到自身清理回调。示例见控制中心 `downloads.rs`，下载任务依赖本地存储，首次使用时才建库，退出时先取消任务再释放数据库，网络等待不持有生命周期锁。

## 迁移与恢复配置

`paths::Directory` 可选 `Config`、`Data`、`LocalData`、`Cache` 或 `Log`。`resolve(app)` 跟随宿主标识和 Tauri 的 `appDirectoriesOverride`，不会创建目录。`file(app, "prefs.json")` 只接受单个文件名，不接受路径、设备名或备用数据流。文件选择器返回的用户文档应使用 `files`，不要把任意输入当作配置目录。

简单偏好可继续用 `PreferencesFile`。需要版本管理时，为每个文件共享一个 `SettingsFile<T>`。迁移函数按版本追加。旧的普通 JSON 是版本 0，迁移后的值先经过反序列化和业务校验。首次读取不会改文件，首次保存才写入带 `$kitVersion` 和 `data` 的封装格式。

~~~rust
use serde::{Deserialize, Serialize};
use tauri_desktop_kit::settings::{SettingsFile, Value};

#[derive(Default, Deserialize, Serialize)]
struct Prefs { compact: bool }

fn upgrade(mut data: Value) -> Result<Value, &'static str> {
    let object = data.as_object_mut().ok_or("expected object")?;
    object.entry("compact").or_insert(Value::Bool(false));
    Ok(data)
}

let file = SettingsFile::<Prefs>::for_app(app.handle(), "preferences.json", &[upgrade])?;
let original = file.load()?;
let next = file.save(&original, &Prefs { compact: true })?;
assert!(next.value().compact);
~~~

保存时传入用户实际编辑的快照。磁盘内容已变化会返回 `settings.changed`，应让用户决定是否重新读取。写入前将原件原样保存为同目录 `.bak`，同内容保存不轮换。`preview_restore` 返回的 `RestorePoint` 留在 Rust 端，只向指定窗口展示必要字段。确认后把同一份预览交给 `restore`，两份文件均会再次核对。现有文件有效时可反向恢复，损坏时原件单独保留在 `damaged-*.json`。`Restored::preserved` 还会在普通备份轮换失败时给出原件位置。未来版本和迁移失败会拒绝替换。配置、备份和受损原件都可能包含私密数据，应用负责访问权限和保留周期。

写入使用进程内互斥和同目录临时文件原子替换。快照比较能发现已发生的外部修改，跨进程同时写入仍应由宿主协调。控制中心的完整接法见 [settings.rs](../examples/control-center/src-tauri/src/settings.rs)。

## 保存偏好和记录错误

[PreferencesFile](../src/preferences.rs) 将配置放在应用的 `app_config_dir()/preferences.json`，也可用 `PreferencesFile::new(path)` 指定路径。首次运行文件不存在时，`load` 返回类型的默认值。解析或读取失败会保留原文件并返回错误。此时应禁用保存，允许用户修复后重试，防止默认值覆盖原配置。

~~~rust
use serde::{Deserialize, Serialize};
use tauri_desktop_kit::{
    diagnostics::EventLog, errors::CommandError, preferences::PreferencesFile,
};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Settings {
    compact: bool,
}

fn load_settings(file: &PreferencesFile, log: Option<&EventLog>) -> Result<Settings, CommandError> {
    file.load().map_err(|_| {
        let error = CommandError::new("settings.read", "无法读取设置，请检查配置文件后重试。");
        if let Some(log) = log {
            let _ = log.record_error(error);
        }
        error
    })
}
~~~

在 `setup` 中调用 `PreferencesFile::for_app(app.handle())?` 并保存实例。`file.save(&settings)` 创建所需目录，在同目录写入临时文件、同步后原子替换。自定义字段迁移、保存触发时机和多窗口并发写入顺序归应用管理。

| 需要的信息 | 建议做法 |
| --- | --- |
| 应用名称与版本 | 用 [`app_info::AppInfo::read(&app)`](../src/app_info.rs) 读取宿主的名称、版本、标识、系统、架构、Tauri 版本和调试标志 |
| 前端可展示的错误 | [`CommandError`](../src/errors.rs) 仅序列化 `code` 与 `message`。使用固定错误码和可操作的提示，避免透传原始系统错误 |
| 本地记录 | 每个目录创建一个 [`EventLog::for_app(app.handle())`](../src/diagnostics.rs)，克隆共享轮换锁。`log.record(Level::Info, "app.start", "应用已启动")` 写摘要，`log.recent(100)` 从新到旧取有效行，跳过损坏记录 |

日志位于 `app_log_dir()`，保留 `events.jsonl` 和 `events.previous.jsonl`，每份最多 256 KiB。只记录可公开的摘要，不写入正文、完整路径、凭据、设备标识或原始异常。日志不可写时单独提示，避免误报业务保存失败。需要捕获 panic 时在主线程初始化阶段显式调用 `log.install_panic_hook()`。进程内首次配置生效，锁忙时跳过落盘，随后继续调用原钩子。

## 登录启动与快捷唤起

[登录启动](../src/autostart.rs)使用当前用户的 Windows 登录项。用 `autostart::is_enabled(&app)` 查询，仅在用户操作时调用 `autostart::set_enabled(&app, enabled)`，以返回的回读结果更新开关。条目名取自应用标识，命令指向当前程序的完整路径。移动便携程序前先关闭登录启动。同名条目指向其他命令时返回 `AlreadyExists`，系统禁用或状态无法识别时返回 `PermissionDenied`，保留已有条目。

[全局快捷键](../src/shortcut.rs)支持 Ctrl、Alt、Shift、Win 中一个或多个修饰键加单个英文字母或数字，例如 `Ctrl+Alt+K`。回调在后台执行，下面将唤起操作交给主线程。

~~~rust
use tauri::{AppHandle, Manager, Runtime};
use tauri_desktop_kit::{shortcut::GlobalShortcut, window};

fn bind<R: Runtime>(app: AppHandle<R>, key: &str) -> std::io::Result<GlobalShortcut> {
    GlobalShortcut::register(key, move || {
        let target = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(main) = target.get_webview_window("main") {
                let _ = window::reveal(&main);
            }
        });
    })
}
~~~

保留返回的句柄才能持续响应。改键时先注册新组合，成功后替换旧句柄，相同组合直接复用。非法格式返回 `InvalidInput`，已被占用返回 `AlreadyExists`。释放句柄会注销快捷键，已经开始的回调可能仍在执行。非激活挂件可改为唤起单独的控制面板。

## 打开文件和交换文本

[原生对话框](../src/files.rs)需要发起操作的 `WebviewWindow` 作为父窗口。扩展名筛选只影响界面，宿主仍须校验选定的路径和类型。用户取消返回 `Ok(None)`，保留编辑中的草稿。

~~~rust
use tauri::{Runtime, WebviewWindow};
use tauri_desktop_kit::files;

async fn open_note<R: Runtime>(window: WebviewWindow<R>) -> std::io::Result<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = files::pick_file(&window, &["txt"])? else {
            return Ok(None);
        };
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("txt")) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        files::read_text(&path, 1024 * 1024).map(Some)
    })
    .await
    .map_err(std::io::Error::other)?
}
~~~

- **读取和拖放文件时**，`read_text` 按原始字节限制大小，剥离开头的 UTF-8 BOM，拒绝无效 UTF-8 和 NUL。拖放文件同样检查类型、数量和大小。[控制中心](../examples/control-center/src-tauri/src/text.rs)只向主窗发送一次性 `text-drop` 序号，后续拖入会替换旧序号。Tauri 原生拖放事件仍可能携带路径，第三方页面应单独隔离。
- **选择保存位置时**，用 `pick_folder(&window)` 选目录，`save_file(&window, "笔记.txt", &["txt", "md"])` 选保存路径并由系统确认覆盖。对话框使用 COM 单线程单元（STA）。若工作线程已初始化为 MTA，改用独立的 STA 线程。
- **写入前**，确认类型、大小和覆盖意图后调用 `files::write_atomic(&path, text.as_bytes())`。父目录必须存在。新建时遇到并发创建的同名文件会报错。覆盖普通文件时 Windows 调用 `ReplaceFileW` 合并访问控制列表等元数据。文件被占用或替换失败时保留草稿并检查目标路径。此操作不做版本冲突检测和备份，重要文件另行备份。
- **用户选择复制或粘贴时**，按操作调用 [`clipboard::read_text(1024 * 1024)`](../src/clipboard.rs) 或 `clipboard::write_text(text)`。读上限按转换后的 UTF-8 字节数计算。无文本返回 `NotFound`，占用返回 `WouldBlock`，超限返回 `FileTooLarge`。宿主限制写入大小。写入拒绝 NUL，会替换剪贴板内容。若系统清空后写入失败，原内容无法恢复。剪贴板历史和同步由系统管理。
- 用户已启用**保存后通知**且写入成功时，调用 [`notification::send(aumid, product, "文本文件已保存。")`](../src/notification.rs)。使用与安装包或开始菜单快捷方式一致的应用用户模型 ID（AUMID）。库不注册身份。系统禁用时返回 `PermissionDenied`，提交成功后仍可能因勿扰模式不显示横幅。通知失败不改变保存结果。

## 迁移数据库和管理缓存

[Database](../src/sqlite.rs) 通过 `path_for_app` 在应用本机数据目录定位单个文件名。自选路径时先确保父目录存在。每条可信迁移 SQL 对应一个版本，从 1 起只向末尾追加。`open` 启用外键，读取 `user_version`，用一个事务执行全部待迁移脚本。失败回滚，已有版本过高则拒绝打开。脚本内不要自行提交事务或改版本号。

~~~rust
use std::time::Duration;
use tauri::{AppHandle, Runtime};
use tauri_desktop_kit::{
    cache::Cache,
    sqlite::{rusqlite, rusqlite::params, Database},
};

fn open<R: Runtime>(app: &AppHandle<R>) -> Result<(Database, Cache), Box<dyn std::error::Error + Send + Sync>> {
    let path = Database::path_for_app(app, "notes.sqlite3")?;
    let db = Database::open(&path, &[
        "CREATE TABLE notes (name TEXT PRIMARY KEY);",
        "ALTER TABLE notes ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;",
    ])?;
    let cache = Cache::new(8 * 1024 * 1024, Duration::from_secs(7 * 86400));
    cache.init(db.connection())?;
    Ok((db, cache))
}

fn store(db: &mut Database, cache: &Cache, name: &str, body: &[u8]) -> rusqlite::Result<()> {
    let tx = db.connection_mut().transaction()?;
    cache.put_in(&tx, name, body)?;
    tx.execute(
        "INSERT INTO notes (name, bytes) VALUES (?1, ?2)
         ON CONFLICT(name) DO UPDATE SET bytes = excluded.bytes",
        params![name, body.len()],
    )?;
    tx.commit()
}
~~~

[缓存](../src/cache.rs)和业务记录可用 `put_in` 一起提交，独立写入用 `put`。同一数据库共用 `desktop_kit_cache` 表，业务间约定键前缀、容量和期限。单项超容会报错并保留旧值。

`get` 命中时续期并刷新使用顺序，未命中或已过期返回 `None`。`keys` 和 `usage` 只查看有效条目，不续期。初始化和写入时清理过期记录，优先淘汰最久未使用的内容。容量只统计值的字节数，`remove` 和 `clear` 不保证数据库文件缩小或数据被安全擦除。

## 下载与取消任务

[Task](../src/tasks.rs) 表示一次执行。宿主用 `task.run(work).await` 包装自定义任务，用 `task.report(received, total)` 上报累计进度，未知总量传 `None`。克隆的句柄共享状态。`snapshot()` 读取当前快照，`subscribe()` 订阅最新值，连续更新可能合并。

[`downloads::fetch`](../src/downloads.rs) 内部已调用 `run`，直接传入新任务。以下示例将任务保留给宿主，供界面查看进度或取消。

~~~rust
use tauri::async_runtime::{spawn, JoinHandle};
use tauri_desktop_kit::{downloads::{fetch, DownloadError}, tasks::Task};

fn start() -> (Task, JoinHandle<Result<Vec<u8>, DownloadError>>) {
    let task = Task::new();
    let worker = task.clone();
    let handle = spawn(async move {
        let url = "https://raw.githubusercontent.com/tauri-apps/tauri/HEAD/README.md";
        fetch(url, 1024 * 1024, &worker).await
    });
    (task, handle)
}
~~~

- 正式构建仅允许不带凭据的 HTTPS URL，拒绝重定向，只接受 HTTP 200。连接超时 10 秒，整体超时 60 秒。调试构建另允许带端口的 `127.0.0.1` HTTP 源，跳过代理。
- `task.progress()` 提供已接收字节数和可选总量。库同时检查声明长度与实际接收量，最终返回完整的内存数据。`handle.await` 外层代表任务调度结果，内层为内容或 `DownloadError`。宿主限定来源、校验内容并决定是否写入。
- `cancel()` 可将待执行或运行中的任务置为取消，保留已报进度。异步工作会被丢弃，已派发的阻塞操作、子进程和已提交写入仍由宿主处理。重试时创建新任务。

[控制中心的下载示例](../examples/control-center/src-tauri/src/downloads.rs)仅接受公开仓库名，向 GitHub 请求默认分支的 README。每次下载一份，正文上限 1 MiB，保留最近 20 条记录，缓存总量 8 MiB，闲置 7 天过期。仓库名、记录和正文以明文保存在 `downloads.sqlite3`。清空缓存可保留历史，删除历史也不会删除已另存的文件。退出中断后不自动重发。

## 控制媒体和输出设备

`media::SUPPORTED`、`audio::SUPPORTED` 和 `capture::SUPPORTED` 只表示当前目标平台具备原生实现。运行时仍需处理无会话、无设备或系统服务不可用。

为当前应用保留一个 [`media::Player::default()`](../src/media.rs)，读取和控制共用该实例。首次读取连接系统服务，释放实例解除订阅。宿主安排轮询并在离开页面时停止。

~~~rust
use tauri_desktop_kit::media::{Action, Error, Player, Track};

fn refresh(player: &mut Player) -> Result<Option<Track>, Error> {
    player.current()
}

fn control(player: &mut Player, shown: &Track, action: Action) -> Result<(), Error> {
    player.control(&shown.token, action)
}
~~~

`Ok(None)` 表示系统没有选中的媒体会话，`Unavailable` 表示读取失败。根据 `can_play`、`can_pause`、`can_previous` 和 `can_next` 启用相应操作。传入用户看到的快照令牌。收到 `Changed` 时先刷新并等待用户重新操作，避免控制其他播放器。`Disabled` 表示当前操作不可用，`Rejected` 表示播放器拒绝请求。成功后重新读取实际状态。

`cover` 可提供不超过 1 MiB 的 PNG 或 JPEG 原图对应的数据地址。缺少封面或格式不支持时为 `None`。页面显示封面需在 CSP 的 `img-src` 中允许 `data:`。示例在令牌未变时省略重复封面，界面可沿用同一令牌的图片。

[`audio::devices()`](../src/audio.rs) 返回活动端点。按 `Kind::Input` 和 `Kind::Output` 分组，以 `id` 标识设备，`default` 标识对应方向的默认多媒体端点。选择目标不改变系统播放路由。音量和静音分别读取，`None` 表示未知。输入端只查询属性，不采样麦克风，静音状态也不能表明其他程序是否正在录音。

**调整输出会影响同一设备上的其他应用。** 只在用户明确操作时调用 `audio::set_volume(output_id, percent)` 或 `audio::set_mute(output_id, muted)`。音量范围为 0 到 100。调整音量不会自动解除静音。写入后刷新状态，收到 `DeviceUnavailable` 时重新枚举并选择输出端点。

## 分析输出频谱

已有 PCM 音频源时只需 [`spectrum`](../src/spectrum.rs)。每条连续流保留一个 `Analyzer::new(sample_rate)?`，采样率为 8 到 384 kHz。`analyzer.push(chunk.iter().copied())` 接受归一化的 `[f32; 2]` 左右声道样本对，单声道传 `[x, x]`。换源或中断后调用 `reset()`，采样率变化时重建分析器。

48 kHz 下使用 4096 点 Hann 窗，填满之后每半窗可更新一次。`push` 每次最多返回一帧，数据不足时返回 `None`。`Frame.rms` 为 0 到 1 的双声道线性均方根。`bands` 从 40 Hz 到 16 kHz，最高不超过采样率的一半。32 个对数频带将 −72 到 0 dBFS 映射为 0 到 1。

需要分析系统输出时，在用户开启后用输出端点 ID 启动 [WASAPI 回环](../src/capture.rs)。`capture` 不会自动启用 `audio`。回环包含所选设备的混合声音，可能来自多个应用，无法归因到单个媒体会话。采集线程在内存中处理原始样本，对外只提供最新的频带与电平。

~~~rust
use std::{thread, time::Duration};
use tauri_desktop_kit::{capture::{Capture, Error}, spectrum::Frame};

fn monitor(output_id: &str, mut publish: impl FnMut(Frame) -> bool) -> Result<(), Error> {
    let stream = Capture::start(output_id)?;
    while publish(stream.latest()?) {
        thread::sleep(Duration::from_millis(64));
    }
    stream.stop();
    Ok(())
}
~~~

在工作线程执行上例。切换设备、离页、隐藏窗口或退出时结束监测。`stop(self)` 或释放句柄都会等待线程停止。收到 `Device` 时刷新设备列表，收到 `Stream` 时结束本轮监测，允许用户重试。[示例命令](../examples/control-center/src-tauri/src/sound.rs)用独立 Tauri 通道传送频谱帧、错误和结束消息，停止时校验通道 ID，避免旧页面中断新监测。

## 检查并安装签名更新

[UpdateSession](../src/updater.rs) 支持手动操作和按需启用的启动策略。宿主启用 `updater`，在 `tauri.conf.json` 合并下列字段。地址和公钥是示意值，发行时改用产品自己的 HTTPS 源和公钥。示例中的 `createUpdaterArtifacts` 用于由 Tauri 直接签名的构建。仓库的发布脚本将构建与签名拆开，使用独立的 `signer sign` 步骤。

~~~json
{
  "bundle": {
    "active": true,
    "targets": ["nsis"],
    "createUpdaterArtifacts": true
  },
  "plugins": {
    "updater": {
      "endpoints": ["https://updates.example.invalid/desktop/latest.json"],
      "pubkey": "替换为应用公钥文件中的完整文本",
      "requireSignedVersion": true
    }
  }
}
~~~

在宿主 `setup` 中注册一次。`register` 负责注册官方插件并保留未配置、可用和配置失败三种结果。注册时不请求网络。未声明 `plugins.updater` 时返回 `Ok(None)`，可以隐藏更新入口。保留单实例插件的原有顺序，不重复注册 updater，也不向 WebView 授予 `updater:default`。

~~~rust
use tauri::Manager;
use tauri_desktop_kit::updater::UpdateSession;

let updates = UpdateSession::register(app.handle());
app.manage(updates);
~~~

| 调用 | 状态与宿主动作 |
| --- | --- |
| `on_launch(policy).await` | 宿主启动时调用一次。`Manual` 不联网，`Check` 只检查，`Download` 发现更新后下载并验签。只从 `Idle` 开始，不重复下载已恢复的包，三种策略均需用户另行确认安装 |
| `check().await` | 检查超时 20 秒。仅接受更高版本。HTTP 204 或无新版本进入 `Current`，发现可用版本进入 `Available` |
| `status()` | 读取阶段、版本、说明、进度和错误。用纯文本显示外部发行说明 |
| `download().await` | 下载超时 300 秒。按实际接收字节展示进度，未知总量时不显示百分比。成功验签后进入 `Ready` |
| `cancel()` | 仅请求取消检查或下载。等待原操作结束，确认状态为 `Cancelled` |
| `discard()` | 在 `Available` 或 `Ready` 时释放内容并回到 `Idle`。刷新页面会保留原生会话 |
| `install(can_exit)` | 先确认安装并暂停编辑，回调核实保存结果。保存检查失败时返回 `Unsaved`。交接失败回到 `Ready`，可再次确认安装。安装阶段不可取消，插件再次验证包 |

### 离线恢复

需要跨重启保留已验证的包时，启用 `update-cache`。在原生侧保留一个 [UpdateCache](../src/updater/cache.rs)。`UpdateCache::for_app(app)` 使用应用缓存目录下的 `pending-update.bin`。多个发布通道应分别调用 `UpdateCache::new(path)`，避免不同通道共用文件。

1. 在阻塞任务中调用 `cache.restore(&session)`。缺失或过期返回 `Ok(false)`，此时再调用 `on_launch`。有效的缓存进入 `Ready`，无需联网。恢复会重新匹配目标平台、传输策略和更高版本，用当前公钥核验包及签名绑定的版本，不显示缓存中未经签名的发行说明。
2. 每次进入 `Ready` 后可调用 `cache.save(&session)`。只有完整且验签通过的包可原子写入。缓存清单最多 256 KiB，包最多 512 MiB。该上限只适用于缓存，发布服务仍需控制网络下载大小。落盘失败不影响本次使用。
3. 放弃时用 `cache.discard(&session)` 同时清理文件和会话。仅调用 `session.discard()` 会留下磁盘副本。读取到损坏内容时记录错误，在提示用户后用 `clear()` 清除无效文件，允许手动重新检查。权限错误需保留现场。

控制中心只在配置更新源后启用此功能。关于页单独保存 `update-policy.json`，下次启动采用新策略。安装前会等待文本另存、偏好保存完成和用户确认，原生端再次核对磁盘偏好。宿主有其他编辑器或后台写入任务时，必须自行纳入保存检查。

### 发行与验证

1. Windows 使用 Tauri 2 的 NSIS 或 MSI 安装包。使用支持版本签名的 CLI，手动签名时运行 `tauri signer sign --app-version <版本> <安装包>`。私钥、密码和发布凭据只在隔离的发布环境中提供。更新包验签和 Windows Authenticode 是独立检查。
2. 动态清单返回 `version`、`notes`、`url` 和 `signature`，签名填写对应安装包的完整 `.sig` 内容。静态多平台清单可将后两项放在 `platforms` 下对应目标条目，例如 `windows-x86_64`。启用 HTTPS，允许跳转到 HTTPS 分发地址。调试构建可用同一端口的 `http://127.0.0.1:端口` 测试清单和包，此时跳过代理并拒绝重定向。禁止降级、跳过 TLS 校验或忽略版本签名。
3. 当前只缓存完整包，不支持断点续传。Windows 安装器接管后原进程直接退出，须提前保存工作。其他平台成功返回后由宿主决定何时重启。参考[更新命令](../examples/control-center/src-tauri/src/updates.rs)和[保存检查与安装确认](../examples/control-center/src/Updates.tsx)。
4. 在仓库根目录运行 `cargo test --locked --features update-cache`，用[公开测试数据](../src/updater/test-signature.json)检查状态转换和版本签名。见[安装包与更新演练](DEVELOPMENT.md#安装包与更新演练)。正式发布前还需在隔离机器上使用真实安装包、更新源和升级路径验收。

动态清单示例中的地址与签名仅示意字段格式。

~~~json
{
  "version": "1.2.3",
  "notes": "修复窗口恢复问题。",
  "url": "https://updates.example.invalid/desktop/1.2.3/setup.exe",
  "signature": "替换为 1.2.3 安装包的签名"
}
~~~
