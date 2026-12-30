//! 透明浮窗，使用独立 WebView。窗口由宿主创建和销毁，控制器只管理位置、层级和显示状态。
mod screens;
pub use screens::{displays, fullscreen, placement, select, Anchor, Display, Rect};

#[cfg(windows)]
mod native;

use std::time::Duration;
use tauri::{AppHandle, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::{mpsc, oneshot, watch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layer {
    Normal,
    Topmost,
    Desktop,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub display: Option<String>,
    pub anchor: Anchor,
    /// 逻辑像素。边距沿工作区边界而非整块屏幕计算。
    pub size: (u32, u32),
    pub margin: u32,
    pub layer: Layer,
    pub pass_through: bool,
    pub avoid_fullscreen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Display,
    Desktop,
    Window,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub visible: bool,
    pub avoiding: bool,
    pub error: Option<Error>,
}

/// 在异步命令或工作线程上调用 build。返回的浮窗初始隐藏，不在任务栏显示。
pub fn builder<'a, R: Runtime>(
    app: &'a AppHandle<R>,
    label: &str,
    url: WebviewUrl,
    size: (u32, u32),
) -> Result<WebviewWindowBuilder<'a, R, AppHandle<R>>, Error> {
    #[cfg(windows)]
    {
        Ok(WebviewWindowBuilder::new(app, label, url)
            .visible(false)
            .focused(false)
            .focusable(false)
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .skip_taskbar(true)
            .shadow(false)
            .transparent(true)
            .background_color(tauri::window::Color(0, 0, 0, 0))
            .inner_size(f64::from(size.0), f64::from(size.1)))
    }
    #[cfg(not(windows))]
    {
        let _ = (app, label, url, size);
        Err(Error::Unsupported)
    }
}

/// 异步创建隐藏的浮窗，等首个页面加载完成后再交给调用方。此方法会设置 on_page_load。
pub async fn build<R: Runtime>(
    builder: WebviewWindowBuilder<'_, R, AppHandle<R>>,
) -> Result<WebviewWindow<R>, Error> {
    let (ready, loaded) = mpsc::channel(1);
    let window = builder
        .on_page_load(move |_, event| {
            if matches!(event.event(), tauri::webview::PageLoadEvent::Finished) {
                let _ = ready.try_send(());
            }
        })
        .build()
        .map_err(|_| Error::Window)?;
    wait_for_page(loaded, || {
        let _ = window.destroy();
    })
    .await?;
    Ok(window)
}

// The hidden window has no owner until the caller receives it. Also clean it
// up when the caller cancels its future while WebView2 is still starting.
async fn wait_for_page(
    mut loaded: mpsc::Receiver<()>,
    destroy: impl FnOnce(),
) -> Result<(), Error> {
    struct Pending<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for Pending<F> {
        fn drop(&mut self) {
            if let Some(destroy) = self.0.take() {
                destroy();
            }
        }
    }
    let mut pending = Pending(Some(destroy));
    tokio::time::timeout(Duration::from_secs(10), loaded.recv())
        .await
        .map_err(|_| Error::Window)?
        .ok_or(Error::Window)?;
    pending.0 = None;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    rect: Rect,
    layer: Layer,
    pass_through: bool,
}

impl Frame {
    fn resolve(options: &Options, screen: &Display) -> Self {
        Self {
            rect: placement(screen, options.anchor, options.size, options.margin),
            layer: options.layer,
            pass_through: options.pass_through || options.layer == Layer::Desktop,
        }
    }
}

struct Request {
    options: Option<Options>,
    reply: oneshot::Sender<Result<Status, Error>>,
}

/// 对每个独立浮窗只创建一个控制器。隐藏后暂停检测，释放前可显式 await hide()。
pub struct Overlay {
    changes: mpsc::Sender<Request>,
    status: watch::Receiver<Status>,
}

impl Overlay {
    pub fn new<R: Runtime>(window: WebviewWindow<R>) -> Self {
        let (changes, requests) = mpsc::channel(1);
        let (sender, status) = watch::channel(Status::default());
        tauri::async_runtime::spawn(drive(window, requests, sender));
        Self { changes, status }
    }

    pub async fn show(&self, options: Options) -> Result<Status, Error> {
        self.change(Some(options)).await
    }

    pub async fn hide(&self) -> Result<(), Error> {
        self.change(None).await.map(|_| ())
    }

    pub fn status(&self) -> Status {
        *self.status.borrow()
    }

    async fn change(&self, options: Option<Options>) -> Result<Status, Error> {
        let (reply, answer) = oneshot::channel();
        self.changes
            .send(Request { options, reply })
            .await
            .map_err(|_| Error::Window)?;
        answer.await.map_err(|_| Error::Window)?
    }
}

async fn drive<R: Runtime>(
    window: WebviewWindow<R>,
    mut requests: mpsc::Receiver<Request>,
    updates: watch::Sender<Status>,
) {
    let mut options = None;
    let mut last = None;
    loop {
        let request = if options.is_some() {
            tokio::time::timeout(Duration::from_millis(600), requests.recv())
                .await
                .ok()
        } else {
            Some(requests.recv().await)
        };
        let request = match request {
            Some(Some(change)) => Some(change),
            Some(None) => {
                if last.is_some() {
                    let _ = apply(&window, last, None).await;
                }
                return;
            }
            None => None,
        };
        let desired = request.as_ref().map_or(&options, |change| &change.options);
        let result = refresh(&window, desired.as_ref(), &mut last, request.is_some()).await;
        let status = match result {
            Ok(status) => status,
            Err(reason) => {
                // 切换显示模式时枚举可能短暂失败。保留上一次成功的配置，恢复后重新定位。
                if last.is_some() || reason != Error::Display {
                    let _ = apply(&window, last, None).await;
                    last = None;
                }
                if reason != Error::Display {
                    // 不兼容的桌面宿主和窗口错误由调用方处理，避免重复请求挂载。
                    options = None;
                }
                Status {
                    error: Some(reason),
                    ..Status::default()
                }
            }
        };
        updates.send_replace(status);
        if let Some(change) = request {
            if result.is_ok() {
                options = change.options;
            }
            let _ = change.reply.send(result);
        }
    }
}

async fn refresh<R: Runtime>(
    window: &WebviewWindow<R>,
    options: Option<&Options>,
    last: &mut Option<Frame>,
    requested: bool,
) -> Result<Status, Error> {
    let mut next = None;
    if let Some(options) = options {
        let screens = displays().map_err(|e| match e.kind() {
            std::io::ErrorKind::Unsupported => Error::Unsupported,
            _ => Error::Display,
        })?;
        let screen = select(&screens, options.display.as_deref()).ok_or(Error::Display)?;
        let frame = Frame::resolve(options, screen);
        if !options.avoid_fullscreen || !fullscreen(screen, frame.rect) {
            next = Some(frame);
        }
    }
    // An overlay may start behind a fullscreen application. Hide its WebView
    // on that first request even though no native frame has been shown yet.
    if *last != next
        || (requested && next.is_none())
        || next.is_some_and(|f| f.layer == Layer::Desktop)
    {
        apply(window, *last, next).await?;
        *last = next;
    }
    Ok(Status {
        visible: next.is_some(),
        avoiding: options.is_some() && next.is_none(),
        error: None,
    })
}

// Win32 窗口子类必须由创建窗口的线程安装。所有请求按顺序完成，不跨 await 持有原生句柄。
#[cfg(windows)]
async fn apply<R: Runtime>(
    window: &WebviewWindow<R>,
    previous: Option<Frame>,
    next: Option<Frame>,
) -> Result<(), Error> {
    let (sender, receiver) = oneshot::channel();
    let target = window.clone();
    window
        .run_on_main_thread(move || {
            let result = match next {
                Some(_) if previous == next && native::desktop_attached(&target) => Ok(()),
                Some(frame) => {
                    let content = if previous.is_none() {
                        target.as_ref().show().map_err(|_| Error::Window)
                    } else {
                        Ok(())
                    };
                    content.and_then(|()| {
                        native::present(&target, frame.rect, frame.layer, frame.pass_through)
                            .map_err(|_| {
                                if frame.layer == Layer::Desktop {
                                    Error::Desktop
                                } else {
                                    Error::Window
                                }
                            })
                    })
                }
                None => {
                    let hidden = native::hide(&target).map_err(|_| Error::Window);
                    hidden.and(target.as_ref().hide().map_err(|_| Error::Window))
                }
            };
            let _ = sender.send(result);
        })
        .map_err(|_| Error::Window)?;
    receiver.await.map_err(|_| Error::Window)?
}

#[cfg(not(windows))]
async fn apply<R: Runtime>(
    _: &WebviewWindow<R>,
    _: Option<Frame>,
    _: Option<Frame>,
) -> Result<(), Error> {
    Err(Error::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_pages_are_destroyed_on_failure_and_abort_only() {
        use std::cell::Cell;
        tauri::async_runtime::block_on(async {
            let count = Cell::new(0);
            let cleanup = || count.set(count.get() + 1);
            let (ready, loaded) = mpsc::channel(1);
            ready.try_send(()).unwrap();
            wait_for_page(loaded, cleanup).await.unwrap();
            assert_eq!(count.get(), 0);
            let (ready, loaded) = mpsc::channel(1);
            drop(ready);
            assert_eq!(wait_for_page(loaded, cleanup).await, Err(Error::Window));
            assert_eq!(count.get(), 1);
            let (_ready, loaded) = mpsc::channel(1);
            assert!(
                tokio::time::timeout(Duration::ZERO, wait_for_page(loaded, cleanup))
                    .await
                    .is_err()
            );
            assert_eq!(count.get(), 2);
        });
    }

    #[test]
    fn desktop_forces_passthrough_without_changing_the_normal_preference() {
        let bounds = Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let screen = Display {
            id: "one".into(),
            bounds,
            work: bounds,
            primary: true,
            scale: 1.0,
        };
        let mut options = Options {
            display: None,
            anchor: Anchor::Top,
            size: (228, 68),
            margin: 16,
            layer: Layer::Desktop,
            pass_through: false,
            avoid_fullscreen: true,
        };
        assert!(Frame::resolve(&options, &screen).pass_through);
        options.layer = Layer::Normal;
        assert!(!Frame::resolve(&options, &screen).pass_through);
    }
}
