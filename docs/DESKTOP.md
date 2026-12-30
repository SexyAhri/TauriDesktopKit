# 桌面窗口与界面

普通窗口接收键盘输入，用户主动打开时可以请求焦点。时钟等非激活浮窗需要独立的 WebView 和显示策略。先按用途选择接口，再给相应窗口分配权限。

| 要做什么 | 入口 | 依赖 |
| --- | --- | --- |
| 让主窗适应工作区，记住位置和最大化状态 | [布局与恢复](#布局与恢复) | 默认提供 `window`，保存布局时启用 `window-state` |
| 复用工具窗，处理再次启动和收起到托盘 | [工具窗与托盘](#工具窗与托盘) | `window::WindowLauncher`，按需开启 `single-instance` 和 `tray` |
| 使用自绘标题栏、导航、底栏、语言或主题 | [接入界面组件](#接入界面组件) | 前端包按需选择，Rust 库不依赖 React |
| 显示 Windows 挂件，设置穿透和全屏避让 | [透明浮窗](#透明浮窗) | `overlay` |
| 允许主窗控制工具窗，限制子窗可调用的命令 | [按窗口分配权限](#按窗口分配权限) | 宿主的权限清单与 Tauri capabilities |

依赖来源和创建命令见[创建与分发](CREATE.md)。下文的 Rust 片段用于现有 Tauri 2 应用。只在原来的 `tauri-desktop-kit` 依赖上追加所需的 `features`，保留应用的标识、入口和关闭策略。

## 布局与恢复

在 `tauri.conf.json` 的 `app.windows` 中声明 `main`，设为 `"visible": false`，以普通尺寸创建。把以下代码放进宿主的 `setup`，布局完成后再显示。

~~~rust
use tauri::Manager;
use tauri_desktop_kit::window;

let main = app.get_webview_window("main").ok_or("未找到主窗口")?;
window::fit_configured(&main, 16)?;
main.show()?;
~~~

`fit_configured` 从配置读取客户区尺寸和最小尺寸，按工作区、边框和缩放居中。动态创建的窗口改用 `window::fit_window(&main, (720, 550), (340, 400), 16)?`，依次传入首选尺寸、最小尺寸和每边留白，单位为逻辑像素。小屏优先减少留白，必要时降低最小尺寸。当前屏幕不可用时回退到主屏，两者都不存在时保留原布局。只在创建时适配，避免覆盖用户后续调整。

### 下次启动恢复布局

开启 `window-state` 后用以下代码替换上面的布局片段。该特性包含 `preferences`，无需给前端文件权限。

~~~rust
use tauri::Manager;
use tauri_desktop_kit::{window, window_state::WindowState};

let main = app.get_webview_window("main").ok_or("未找到主窗口")?;
match WindowState::for_app(app.handle()) {
    Ok(layouts) => {
        let initial = layouts.restore_and_track(&main, 16)?;
        app.manage(layouts);
        initial.show(&main)?;
    }
    Err(_) => {
        eprintln!("无法读取窗口布局，已保留原文件。");
        window::fit_configured(&main, 16)?;
        main.show()?;
    }
}
~~~

1. 每个布局文件共用一个 [`WindowState`](../src/window_state.rs)。窗口按稳定标签存入应用配置目录的 `window-state.json`。解析失败时保留原文件，本次使用默认布局。
2. 每个新窗口在显示前调用一次 `restore_and_track`。恢复时按工作区、缩放、外框偏移和客户区尺寸重新定位。`ShowState::show` 先显示普通窗口，再按需最大化，保留 Windows 的还原位置。最小化、隐藏、焦点和置顶状态不会在启动时恢复。
3. 移动、调整尺寸或改变缩放只更新内存。在 `WindowEvent::CloseRequested`、`RunEvent::ExitRequested` 中调用 `layouts.flush()`，交给安装器前也要保存。无变化时跳过写入，失败后可以重试。进程异常终止可能丢失最近的移动。

### 切换显示器与系统背景

`restore_and_track` 和 `restore_with` 保留原来的首次布局规则。要在原显示器断开后保留逻辑尺寸，使用 `layouts.restore_with_policy(&main, 16, MissingDisplay::Primary, window::fit_configured)?`，导入 `window_state::MissingDisplay`。控件按目标屏缩放，外框限制在工作区内。最大化和最小化期间分别保留还原尺寸及上次最大化意图。`window_state::mode` 可查询普通、最大化、最小化和全屏状态。

给用户列出 `available_monitors`，实际移动前重新获取列表，根据原显示器标识及几何信息匹配目标。调用 `layouts.move_to_monitor(&main, &monitor, 16)?`，返回 `false` 表示目标已失效、窗口没有布局或当前模式不允许移动。控制中心只在多屏时显示选择器。

启用 `window-effects` 时，在 Windows 上只为需要原生背景的窗口配置 `transparent: true`。宿主先渲染不透明背景，在窗口 UI 线程调用 `window_effects::apply(&main, Material::Mica, dark)?`。取得 `Applied` 后仅在 `material` 为 `Mica` 或 `Acrylic` 时露出合成层。`Solid` 表示保留实色，`fallback` 可区分不支持、高对比度、透明效果关闭和查询失败。Windows 使用 DWM 系统背景属性并回读结果，其他平台保留实色。切换主题、系统偏好或重新聚焦后按需重新应用。不要同时让两个组件管理同一个窗口的 DWM 背景或边框。

### 定向事件

启用 `events` 后，通过 `events::Topic::<Appearance>::new("appearance-changed")?` 建立主题。`topic.send(app, "logs", &appearance)?` 仅面向该标签的 WebView 窗口，缺少窗口会返回错误。发送成功只代表事件已分发。需要回执或权限校验时由宿主使用命令或 Channel。Rust 侧保留订阅句柄，丢弃或调用 `unsubscribe()` 即移除。

~~~rust
use tauri::{Runtime, WebviewWindow};
use tauri_desktop_kit::events::{Subscription, Topic};

fn watch<R: Runtime>(logs: &WebviewWindow<R>) -> tauri::Result<Subscription<R>> {
    let topic = Topic::<bool>::new("compact-changed")?;
    Ok(topic.listen(logs, |payload| {
        if let Ok(compact) = payload {
            println!("compact = {compact}");
        }
    }))
}

fn stop<R: Runtime>(subscription: &mut Subscription<R>) {
    subscription.unsubscribe();
}
~~~

前端从 `@tauri-desktop-kit/react-window` 引入 `listenToWindow`，在 effect 中创建订阅、处理 `subscription.ready` 的错误并返回 `subscription.dispose`。先建立监听，再读取首次快照，丢弃晚于新事件的旧快照。仅为需要的标签授权监听及取消监听。参考控制中心的 `useWindowAppearance.ts`。

## 工具窗与托盘

### 按标签打开工具窗

在 `app.windows` 中保留主窗，追加以下对象。`create: false` 让宿主按需建窗。示例使用系统标题栏，换成自绘标题栏时再设置 `"decorations": false`。

~~~json
{
  "label": "logs",
  "title": "运行记录",
  "create": false,
  "visible": false,
  "width": 560,
  "height": 480,
  "minWidth": 340,
  "minHeight": 320
}
~~~

在 `setup` 中执行一次 `app.manage(WindowLauncher::new("logs"));`。将下列命令加入宿主的 `generate_handler!`，并[仅授权给调用方](#按窗口分配权限)。如果多个窗口共用入口，用 `getCurrentWindow().label` 选择对应页面，参考[前端入口](../examples/control-center/src/main.tsx)。

~~~rust
use tauri::{AppHandle, Manager, State};
use tauri_desktop_kit::window::{self, ShowState, WindowLauncher};

#[tauri::command]
async fn open_logs(app: AppHandle, launcher: State<'_, WindowLauncher>) -> Result<(), String> {
    launcher.open(&app, |logs| {
        if let Some(main) = app.get_webview_window("main") {
            window::fit_configured_beside(logs, &main, 16, 8)?;
        } else {
            window::fit_configured(logs, 16)?;
        }
        Ok(ShowState::Normal)
    }).await.map_err(|_| "无法打开运行记录，请重试。".to_owned())
}
~~~

首次创建时优先在主窗右侧对齐，其次左侧，空间不足则在同屏居中。上例留白为 16，窗口间距为 8，均为逻辑像素。需要恢复上次位置时，在闭包内返回 `layouts.restore_with(logs, 16, fallback)`。首次启动或找不到原屏时，才调用 `fallback` 布局函数。

每个标签保留一个 [`WindowLauncher`](../src/window.rs)。多窗口可把实例组合到一个结构体里统一注册，见[窗口策略](../examples/control-center/src-tauri/src/windows.rs)。同一实例串行处理请求，已有窗口只会显示、从最小化恢复并请求焦点。新窗初始化失败时启动器尝试销毁它。Windows 下从异步命令或后台任务创建 WebView2，避免在同步菜单或窗口回调中阻塞主线程。

### 短时复用

启用 `window-reuse` 时，为每个无草稿的普通工具窗保存一个 `window::IdleWindow::default()`。宿主停止业务后调用 `park`，同时隐藏外窗和 WebView 控件。只隐藏外窗时，WebView2 仍可能认为页面可见。恢复内容用 `resume`，它会取消回收，是否显示外窗、聚焦仍由宿主决定。隐藏或恢复失败时保留直接关闭路径。

~~~rust
use std::time::Duration;
use tauri::{Runtime, WebviewWindow};
use tauri_desktop_kit::window::{self, IdleWindow};

fn park<R: Runtime>(idle: &IdleWindow, logs: &WebviewWindow<R>) -> tauri::Result<()> {
    idle.park(logs, Duration::from_secs(8))
}

fn reopen<R: Runtime>(idle: &IdleWindow, logs: &WebviewWindow<R>) -> tauri::Result<()> {
    idle.resume(logs)?;
    window::reveal(logs)
}
~~~

窗口超时销毁后仍应走首次创建路径。计时器在 UI 线程确认窗口仍隐藏且计时仍有效才请求销毁。`pending()` 仅表示存在待处理的回收请求。使用 `Overlay` 等单独管理外窗和内容的控制器时，先等待 `hide().await`，再用 `release_after` 安排回收。重开前用 `cancel` 取消回收，再调用原控制器的显示接口。非激活浮窗不能用 `reveal`。

控制中心的[记录窗和时钟](../examples/control-center/src/ToolWindow.tsx)只在关闭后保留 8 秒。隐藏期间卸载页面，停止记录与外观订阅和时钟计时，仅保留唤醒监听。时钟还会解除桌面挂载。重开时重新读取最新数据，超时后按新窗口初始化。此策略减少短时间内重复建窗，不保证 WebView2 进程或缓存立即释放。涉及敏感内容或需确认保存的窗口应采用各自的关闭策略。

### 唤起与关闭

- 需要单实例时，用 [`instance::builder`](../src/instance.rs) 在其他插件之前注册官方插件。再次启动的参数与来源目录由宿主处理。用户明确要返回工作窗时，调用 `window::reveal(&main)`。
- [`tray::launcher`](../src/tray.rs) 左键释放时执行打开回调，右键显示宿主提供的菜单。宿主负责绑定菜单事件并调用 `.build(app)?`。
- 仅对允许收起的窗口调用 `tray::hide_on_close(win, event, tray_id)`。只有指定托盘存在并且隐藏成功，才会阻止关闭。托盘不可用或操作失败时保留正常关闭路径。另设明确的退出操作，退出前按需保存草稿和布局。完整示例见[主程序](../examples/control-center/src-tauri/src/main.rs)。

## 接入界面组件

### 系统语言与词条

`@tauri-desktop-kit/i18n` 的 `createTranslator(resources, fallback, preferred)` 可独立于 React 使用。`useTranslator` 在偏好为 `system` 时监听系统语言，显式指定语言时停止订阅。支持地区和书写系统匹配，词条缺失时回退到默认资源，再回退到键本身。`t` 按纯文本插值，`date` 和 `number` 使用解析得到的地区格式。产品选择词条、保存时机和跨窗同步策略。

~~~tsx
import { useTranslator } from "@tauri-desktop-kit/i18n/react"

const resources = {
  "zh-CN": { count: "共 {count} 项" },
  "en-US": { count: "Items {count}" },
}
export function Total({ count }: { count: number }) {
  const { t, number } = useTranslator(resources, "zh-CN", "system")
  return <output>{t("count", { count: number(count) })}</output>
}
~~~

在根元素设置 `lang`。控制中心在当前主窗预览语言，保存后再更新托盘、日志和时钟。需要拦截关闭时，编辑器用 `useExitRequests` 建立通道，在 Rust 初始化命令绑定 `window::ExitRequests`。收到关闭请求时由宿主决定暂时拦截、收起或请求确认。`ConfirmDialog` 默认把焦点放在取消操作，支持 Esc 和焦点归还。退出命令只授予主窗。

[脚手架](CREATE.md)创建的完整项目已经配置前端包。已有应用按需选择组件。

| 包 | 适用场景 |
| --- | --- |
| [`react-window`](../packages/react-window/src/index.ts) | 在现有标题栏使用 `useWindowControls` 控制最小化、最大化、关闭和置顶 |
| [`react-ui`](../packages/react-ui/src/index.ts) | 复用按钮、选项组、开关和标签等控件，保留应用布局 |
| [`react-shell`](../packages/react-shell/src/index.ts) | 组合 `Titlebar`、`DesktopShell` 和 `ActionBar`，同时安装 `react-ui` 与 `react-window` |
| [`theme`](../packages/theme/src/index.ts) | 使用主题和密度变量。无 Tailwind 时可直接导入 `@tauri-desktop-kit/theme/styles.css` |
| [`i18n`](../packages/i18n/src/index.ts) | 翻译和地区格式化。React 项目还可从 `@tauri-desktop-kit/i18n/react` 导入 Hook |

### 安装与样式

下例假设项目已经安装 React 19、React DOM 19、TypeScript、Vite、Tailwind CSS 4 及其 Vite 插件，并将独立底座放在应用根目录的 `vendor/`。在应用根目录执行，已有依赖满足要求时可保留原版本。

~~~powershell
npm.cmd install "@tauri-apps/api@^2.13.0" "radix-ui@^1.8.1" "lucide-react@^1.59.0" "cn@^0.5.2" "class-variance-authority@^0.7.1" "shadcn@^4.12.0" "tw-animate-css@^1.4.0"
npm.cmd install ./vendor/packages/react-ui ./vendor/packages/react-window ./vendor/packages/react-shell ./vendor/packages/theme ./vendor/packages/i18n
~~~

五个包直接导出源码。在 [TypeScript](../examples/control-center/tsconfig.json) 的 `compilerOptions` 和 [Vite](../examples/control-center/vite.config.ts) 的 `resolve` 中设置 `preserveSymlinks: true`，让链接包使用应用自己的依赖。TypeScript 使用 `moduleResolution: "bundler"` 与 `jsx: "react-jsx"`。控制中心的[日志列表](../examples/control-center/src/Logs.tsx)另用 `@shadcn/react ^0.2.0` 的 `MessageScroller`。

在入口文件导入 `src/index.css`，把需要的规则合入该样式文件。Tailwind 默认忽略 `node_modules`，两个包的 `@source` 路径相对于样式文件解析。

~~~css
@import "tailwindcss" source(none);
@import "tw-animate-css";
@import "shadcn/tailwind.css";
@import "@tauri-desktop-kit/theme/tailwind.css";
@import "@tauri-desktop-kit/react-ui/styles.css";
@import "@tauri-desktop-kit/react-shell/styles.css";

@source "./";
@source "../node_modules/@tauri-desktop-kit/react-ui/src";
@source "../node_modules/@tauri-desktop-kit/react-shell/src";

@layer base {
  * { @apply border-border; }
  body { @apply bg-background text-foreground; font-size: 13px; }
}
~~~

`theme/tailwind.css` 已包含[主题变量](../packages/theme/src/styles.css)和 `dark:` 变体。避免重复声明 `@custom-variant dark`。可在 `:root` 覆盖 `--primary`、`--primary-foreground`、`--accent` 等项目配色。标题栏高度 `--kit-title-height` 默认 36px，侧栏宽度 `--kit-sidebar-width` 默认 64px。图标与字标由 `Titlebar` 的 `icon` 和 `title` 传入，应用 ICO 在宿主配置。

### 组合标题栏、导航和底栏

已有自绘标题栏可直接调用 `useWindowControls()`，将 `minimize`、`toggleMaximize` 和 `close` 绑定到按钮，依据 `maximized` 切换图标，用 `failed` 展示操作错误。空白拖动区设置 `data-tauri-drag-region`。使用系统标题栏时无需这组调用。

需要完整工作窗时，在对应窗口设置 `"decorations": false` 并配置[标题栏权限](#按窗口分配权限)。以下组件保留编辑页，切换到预览再返回时仍能继续输入。

~~~tsx
import { useRef, useState } from "react"
import { BookOpen, Pencil } from "lucide-react"
import { ActionBar, DesktopShell, Titlebar } from "@tauri-desktop-kit/react-shell"
import { Button } from "@tauri-desktop-kit/react-ui"

export function Notes() {
  const editor = useRef<HTMLTextAreaElement>(null)
  const [page, setPage] = useState<"edit" | "read">("edit")
  const [text, setText] = useState("")
  return (
    <DesktopShell value={page} onValueChange={setPage} navigationLabel="笔记视图"
      renderTitlebar={toggle => <Titlebar title="笔记">{toggle}</Titlebar>}
      pages={[
        {
          id: "edit", label: "编辑", icon: <Pencil />, keepMounted: true,
          content: <>
            <textarea ref={editor} aria-label="正文" className="min-h-0 flex-1 resize-none p-4"
              value={text} onChange={event => setText(event.target.value)} />
            <ActionBar status={text ? "草稿" : ""}>
              <Button size="sm" disabled={!text} onClick={() => editor.current?.select()}>全选</Button>
            </ActionBar>
          </>,
        },
        {
          id: "read", label: "预览", icon: <BookOpen />,
          content: <article className="overflow-auto whitespace-pre-wrap wrap-anywhere p-4">
            {text || "还没有内容"}
          </article>,
        },
      ]} />
  )
}
~~~

- 每个 WebView 使用一套外壳。每页 `id` 唯一且稳定，宿主控制 `value`。默认切页会卸载旧页面，需保持表单或后台操作时开启 `keepMounted`。末尾页面组可用 `position: "end"` 在宽窗底部对齐。
- 同时指定 `keepMounted: true, mountOnEnter: true`，直到首次访问才挂载，之后保留状态。配合 `React.lazy` 可延后下载代码。隐藏不会自动停止组件的 effect。声音采集等需要随离开而停止的页面应保持默认卸载，或由宿主主动暂停。
- 将 `renderTitlebar` 收到的侧栏按钮放进标题区。宽度不超过 560px 时自动切换横向标签，并隐藏侧栏按钮。宽窗用 Ctrl+Shift+S 切换侧栏，快捷键冲突时传 `sidebarShortcut={false}`。用 `defaultSidebarOpen` 设定初始状态，`sidebarLabels` 和标题栏的 `labels` 可自定义文案。
- 固定底栏时让编辑区单独滚动，使用 `flex: 1`、`min-height: 0` 与 `overflow: auto`。将 `ActionBar` 放在滚动区外，左侧操作传给 `leading`，进度或错误传给 `status`，用 `error` 切换错误样式。子节点为右侧按钮。

### 同步主题和密度

~~~ts
import { applyAppearance, type Appearance } from "@tauri-desktop-kit/theme"

const initial: Appearance = { theme: "system", compact: false }
applyAppearance(initial)
~~~

在 React 的 `useLayoutEffect` 中随偏好变化调用，默认在 `document.documentElement` 设置 `data-theme` 和 `compact` 类，让菜单也继承主题。`system` 由 CSS 跟随系统，也可指定 `light` 或 `dark`。应用负责保存偏好。

若主窗支持预览草稿，只在保存成功后发送主题和密度。[独立记录窗](../examples/control-center/src/LogWindow.tsx)先订阅 `appearance-changed`，再读取 `window_appearance`。读取期间若收到新事件，就忽略旧的读取结果。关闭策略和其他业务数据无需随主题同步。

### 表单、通知与记录表格

从 `@tauri-desktop-kit/react-ui` 按需导入组件。`Field` 将 `id`、`aria-invalid` 和关联提示的 `aria-describedby` 交给子函数，把这些属性展开到真实输入控件。`ConfirmDialog` 把初始焦点放在取消按钮，操作执行期间传入 `busy`，让对应的宿主处理结果与错误。

`Notice` 在操作附近给出可关闭的反馈。传入 `dismissLabel` 和 `onDismiss`，成功或普通提示默认显示四秒，悬停和键盘聚焦时暂停。错误默认持续显示。连续同名操作用不同的 React key 重置时长。`Appearance.reduceMotion` 为真时关闭过渡并限制循环动画，缺省跟随系统设置。

`DataTable<T>` 使用原生表头、行和单元格，传入 `columns`、`rows` 和稳定的 `rowKey`。通过 `sort` 和 `onSort` 控制排序，列的 `compare` 只需给出升序比较。指定 `onSelect` 后用方向键、Home 和 End 移动焦点，回车或空格选行。控制中心的记录窗保留 `@shadcn/react/message-scroller` 滚动区，支持 Ctrl+F 搜索和 Esc 收起详情。复制命令仅接受仍能从最近 100 条中核对的原始记录，不给子窗授予读取剪贴板或访问文件的权限。

## 透明浮窗

Windows 上开启 `overlay`，由 Rust 固定窗口标签、本地 URL 和尺寸。从异步命令或工作线程创建专用 WebView。浮窗不获取键盘焦点，避免调用会请求焦点的 `reveal` 或 `WindowLauncher`，也不要套用普通窗口的布局恢复。

~~~rust
use tauri::{AppHandle, Runtime, WebviewUrl, WebviewWindow};
use tauri_desktop_kit::overlay::{self, Anchor, Error, Layer, Options, Overlay};

async fn start<R: Runtime>(app: &AppHandle<R>) -> Result<(WebviewWindow<R>, Overlay), Error> {
    let size = (228, 68);
    let builder = overlay::builder(app, "clock", WebviewUrl::App("index.html".into()), size)?
        .title("时钟")
        .disable_drag_drop_handler();
    let window = overlay::build(builder).await?;
    let clock = Overlay::new(window.clone());
    let options = Options {
        display: None,
        anchor: Anchor::Top,
        size,
        margin: 16,
        layer: Layer::Topmost,
        pass_through: true,
        avoid_fullscreen: true,
    };
    if let Err(error) = clock.show(options).await {
        let _ = window.destroy();
        return Err(error);
    }
    Ok((window, clock))
}
~~~

[`builder`](../src/overlay.rs) 创建初始隐藏、透明、不可聚焦的无边框窗口，关闭阴影和任务栏按钮。[钟面页面](../examples/control-center/src/ClockFace.tsx)的根节点也需要透明背景。`build` 设置 `on_page_load` 等待首个页面加载完成，超过 10 秒时尝试销毁窗口并返回 `Error::Window`。

### 切换层级与关闭

每个浮窗只保留一个 `Overlay`。在应用状态里保存窗口和控制器，切换位置或层级时，用 `show(options).await` 提交完整配置。

| 层级 | 位置 | 鼠标 |
| --- | --- | --- |
| `Layer::Normal` | 可被其他普通窗口遮挡 | 由 `pass_through` 决定 |
| `Layer::Topmost` | 普通窗口上方 | 由 `pass_through` 决定 |
| `Layer::Desktop` | Explorer 桌面图标后方 | 强制穿透 |

透明背景和鼠标穿透独立。关闭穿透后可单击浮窗，键盘焦点仍留在原工作窗。切到桌面层时保留用户原有的穿透偏好，回到其他层时再应用。

临时隐藏调用 `clock.hide().await`，停止检测，隐藏内容并解除桌面挂载。全屏避让期间继续检测并在恢复显示时重新启用内容。隐藏不会替应用清理定时器、订阅或敏感数据。永久关闭还要销毁 WebView。即便隐藏失败也要尝试销毁，参考[时钟管理](../examples/control-center/src-tauri/src/overlay.rs)中的串行操作和配置回退。

~~~rust
use tauri::{Runtime, WebviewWindow};
use tauri_desktop_kit::overlay::{Error, Overlay};

async fn stop<R: Runtime>(window: WebviewWindow<R>, clock: Overlay) -> Result<(), Error> {
    let hidden = clock.hide().await;
    window.destroy().map_err(|_| Error::Window)?;
    hidden
}
~~~

### 屏幕选择和全屏避让

可用[显示器接口](../src/overlay/screens.rs)预览结果，无需先创建浮窗。

~~~rust
use tauri_desktop_kit::overlay::{displays, fullscreen, placement, select, Anchor, Rect};

fn preview(id: Option<&str>) -> std::io::Result<Option<(Rect, bool)>> {
    let screens = displays()?;
    Ok(select(&screens, id).map(|screen| {
        let rect = placement(screen, Anchor::Top, (228, 68), 16);
        (rect, fullscreen(screen, rect))
    }))
}
~~~

- `displays()` 返回主屏在前的快照。`Display.id` 是当前设备名，显示器连接变化后可能重新分配。`select` 找不到目标时依次选择主屏、首屏，空列表返回 `None`。
- 窗口尺寸和边距均使用逻辑像素。保留每屏 DPI 感知，由 `placement` 在工作区内换算到物理像素。150% 缩放下，228 × 68 对应 342 × 102，边距 16 对应 24。读取 DPI 失败时使用 1 倍。`Rect` 允许负坐标。`Anchor` 支持四角和四边中点。空间不足时先减小边距，再缩小窗口。
- `fullscreen` 检查覆盖浮窗中心的首个外部应用窗口，判断客户区是否覆盖整屏。会跳过本进程、桌面、任务栏、工具窗、隐藏和最小化窗口，不读取标题或内容。普通最大化通常只盖住工作区，几何判定也无法确认独占全屏。

启用后约每 600 毫秒重新检测。`status().visible` 表示控制器已显示窗口，其他窗口仍可能遮挡它。`avoiding` 表示暂时避让全屏，退出全屏后自动恢复。

| 情况 | 行为与处理 |
| --- | --- |
| 选定屏幕断开 | 暂用主屏，同一设备名恢复后自动切回 |
| `Error::Display` | 已显示过的浮窗会隐藏并按上次成功配置继续检测。首次显示失败需重新调用 `show` |
| `Error::Desktop` 或 `Error::Window` | 停止检测。读取 `status().error` 并处理，重新调用 `show`。无法挂载时保留普通或置顶选项 |
| 非 Windows 平台 | `builder` 返回 `Error::Unsupported`，`displays` 返回 `io::ErrorKind::Unsupported`，`fullscreen` 返回 `false` |

[桌面挂载](../src/overlay/native.rs)依赖 Explorer 的 `Progman`、`WorkerW` 和 `SHELLDLL_DefView` 结构。控制器会复查并尝试重新定位，但这些窗口结构没有公开的兼容保证，系统更新或 Explorer 重启后可能失效。

## 按窗口分配权限

Cargo 特性决定编译哪些能力。宿主在 `generate_handler!` 注册命令，在[权限清单](../examples/control-center/src-tauri/permissions/control-center.toml)声明允许的命令，再通过 [`app.security.capabilities`](../examples/control-center/src-tauri/tauri.conf.json) 按窗口分配。下表中的核心权限均以 `core:window:` 为前缀。

| 前端行为 | 按需授予的权限或替代接口 |
| --- | --- |
| 自绘标题栏拖动和双击 | `allow-start-dragging`、`allow-internal-toggle-maximize` |
| 最小化、读取和切换最大化状态 | `allow-minimize`、`allow-is-maximized`、`allow-toggle-maximize` |
| 默认关闭 | `allow-close`。需要保存确认或限制目标时，传 `requestClose` 调用宿主专用命令 |
| 标题栏开启 `pinnable` | 查询使用 `allow-is-always-on-top`。写入可传 `setPinned` 调用受限命令，默认写入需要 `allow-set-always-on-top`。切换中可用 `pinning` 显示忙碌状态 |

控制中心按下面的范围授权。订阅事件的窗口另需 `core:event:allow-listen` 和 `core:event:allow-unlisten`。

| 窗口 | 应用命令范围 |
| --- | --- |
| 主窗和记录窗共享 | 读取运行记录、复制经校验的单条记录、应用当前窗口材质、关闭当前调用窗口 |
| 仅主窗 `main` | 打开记录窗、收起托盘、管理偏好与[系统和数据服务](SERVICES.md)，通过 `overlay_status` 和 `set_overlay` 控制时钟 |
| 记录窗 `logs` 和时钟 `clock` | 读取已保存的外观 `window_appearance` 和自身启用状态 `tool_active`，监听事件。时钟仅有这组权限 |
| 仅记录窗 `logs` | 设置自身置顶 |

部分核心窗口接口可以接受目标标签。窗口间信任级别不同时，优先像[示例标题栏](../examples/control-center/src/Titlebar.tsx)一样让 Rust 从调用上下文取得窗口并校验标签，避免向前端开放任意建窗、关闭或置顶写入权限。不要把外部网页加入本地窗口能力组。
