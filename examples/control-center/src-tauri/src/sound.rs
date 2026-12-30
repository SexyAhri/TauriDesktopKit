use serde::{Deserialize, Serialize};
use std::{sync::Mutex, time::Duration};
use tauri::{
    async_runtime::spawn_blocking, ipc::Channel, AppHandle, Manager, State, WebviewWindow,
};
use tauri_desktop_kit::{audio, capture, errors::CommandError, media, spectrum::Frame};

type Result<T> = std::result::Result<T, CommandError>;
const BUSY: CommandError = CommandError::new("sound.busy", "声音服务暂时不可用，请重试。");
const PLATFORM: CommandError = CommandError::new("sound.platform", "此系统不支持这项操作。");

#[derive(Default)]
pub struct Sound {
    player: Mutex<media::Player>,
    stream: Mutex<Option<u32>>,
}

impl Sound {
    pub fn stop(&self, channel: Option<u32>) {
        if let Ok(mut active) = self.stream.lock() {
            if channel.is_none() || *active == channel {
                *active = None;
            }
        }
    }
}

async fn work<T: Send + 'static>(task: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    spawn_blocking(task).await.map_err(|_| BUSY)?
}

fn media_error(reason: media::Error) -> CommandError {
    match reason {
        media::Error::Unsupported => PLATFORM,
        media::Error::Unavailable => {
            CommandError::new("media.read", "无法读取当前播放内容，请刷新。")
        }
        media::Error::Changed => {
            CommandError::new("media.changed", "播放内容已切换，请确认后重试。")
        }
        media::Error::Disabled => CommandError::new("media.disabled", "播放器当前不支持这项操作。"),
        media::Error::Rejected => {
            CommandError::new("media.rejected", "播放器未接受操作，请在播放器中确认。")
        }
    }
}

#[tauri::command]
pub async fn current_media(
    app: AppHandle,
    previous: Option<String>,
) -> Result<Option<media::Track>> {
    work(move || {
        let sound = app.state::<Sound>();
        let mut player = sound.player.lock().map_err(|_| BUSY)?;
        let mut track = player.current().map_err(media_error)?;
        if let Some(now) = &mut track {
            if previous.as_ref() == Some(&now.token) {
                now.cover = None;
            }
        }
        Ok(track)
    })
    .await
}

#[tauri::command]
pub async fn control_media(app: AppHandle, token: String, action: media::Action) -> Result<()> {
    work(move || {
        let sound = app.state::<Sound>();
        let mut player = sound.player.lock().map_err(|_| BUSY)?;
        player.control(&token, action).map_err(media_error)
    })
    .await
}

fn device_error(reason: audio::Error) -> CommandError {
    match reason {
        audio::Error::Unsupported => PLATFORM,
        audio::Error::Unavailable => CommandError::new("audio.read", "无法读取音频设备，请刷新。"),
        audio::Error::DeviceUnavailable => {
            CommandError::new("audio.device", "输出设备已断开，请重新选择。")
        }
        audio::Error::InvalidVolume => CommandError::new("audio.range", "音量须在 0 到 100 之间。"),
        audio::Error::WriteFailed => {
            CommandError::new("audio.write", "未能调整设备，请检查系统声音设置。")
        }
    }
}

#[tauri::command]
pub async fn audio_devices() -> Result<Vec<audio::Device>> {
    work(|| audio::devices().map_err(device_error)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Adjustment {
    Volume(u8),
    Muted(bool),
}

#[tauri::command]
pub async fn adjust_output(id: String, change: Adjustment) -> Result<()> {
    work(move || {
        match change {
            Adjustment::Volume(value) => audio::set_volume(&id, value),
            Adjustment::Muted(muted) => audio::set_mute(&id, muted),
        }
        .map_err(device_error)
    })
    .await
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Reading {
    Frame(Frame),
    Stopped,
    Failed { error: CommandError },
}

fn stream_error(reason: capture::Error) -> CommandError {
    match reason {
        capture::Error::Unsupported => PLATFORM,
        capture::Error::Device => {
            CommandError::new("spectrum.device", "无法使用该输出设备，请重新选择。")
        }
        capture::Error::Stream => {
            CommandError::new("spectrum.stream", "频谱分析中断，请重新开启。")
        }
    }
}

fn monitor(window: &WebviewWindow, id: &str, frames: &Channel<Reading>) -> Result<()> {
    let sound = window.state::<Sound>();
    let active = || sound.stream.lock().is_ok_and(|s| *s == Some(frames.id()));
    let visible = || window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true);
    if !active() || !visible() {
        return Ok(());
    }
    let capture = capture::Capture::start(id).map_err(stream_error)?;
    // 定期复查原生可见性。隐藏到托盘时 WebView 不一定会触发 visibilitychange。
    while visible() {
        for _ in 0..4 {
            if !active() {
                return Ok(());
            }
            let frame = capture.latest().map_err(stream_error)?;
            if frames.send(Reading::Frame(frame)).is_err() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(64));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn start_spectrum(window: WebviewWindow, id: String, frames: Channel<Reading>) -> Result<()> {
    *window.state::<Sound>().stream.lock().map_err(|_| BUSY)? = Some(frames.id());
    spawn_blocking(move || {
        let end = match monitor(&window, &id, &frames) {
            Ok(()) => Reading::Stopped,
            Err(error) => Reading::Failed { error },
        };
        window.state::<Sound>().stop(Some(frames.id()));
        let _ = frames.send(end);
    });
    Ok(())
}

#[tauri::command]
pub fn stop_spectrum(sound: State<'_, Sound>, channel: u32) {
    sound.stop(Some(channel));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_an_old_view_does_not_cancel_a_new_stream() {
        let sound = Sound::default();
        *sound.stream.lock().unwrap() = Some(10);
        sound.stop(Some(8));
        assert_eq!(*sound.stream.lock().unwrap(), Some(10));
        sound.stop(Some(10));
        assert!(sound.stream.lock().unwrap().is_none());
        *sound.stream.lock().unwrap() = Some(11);
        sound.stop(None);
        assert!(sound.stream.lock().unwrap().is_none());
    }

    #[test]
    fn only_one_typed_output_change_at_a_time() {
        let parse = serde_json::from_str::<Adjustment>;
        assert!(matches!(
            parse(r#"{"volume":0}"#),
            Ok(Adjustment::Volume(0))
        ));
        assert!(matches!(
            parse(r#"{"muted":true}"#),
            Ok(Adjustment::Muted(true))
        ));
        for invalid in [
            r#"{"volume":4,"muted":true}"#,
            r#"{"volume":-1}"#,
            r#"{"input":true}"#,
        ] {
            assert!(parse(invalid).is_err());
        }
    }
}
