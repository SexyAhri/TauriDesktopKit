use super::{Action, Error, Track};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};
use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::{Buffer, DataReader, InputStreamOptions},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

impl From<windows::core::Error> for Error {
    fn from(_: windows::core::Error) -> Self {
        Self::Unavailable
    }
}

type Job = Box<dyn FnOnce(&mut State) + Send>;

#[derive(Default)]
pub(super) struct Worker {
    jobs: Option<mpsc::Sender<Job>>,
}

impl Worker {
    pub(super) fn current(&mut self) -> Result<Option<Track>, Error> {
        self.request(State::current)
    }

    pub(super) fn control(&mut self, token: &str, action: Action) -> Result<(), Error> {
        if self.jobs.is_none() {
            return Err(Error::Changed);
        }
        let token = token.to_owned();
        self.request(move |state| state.control(&token, action))
    }

    fn request<T: Send + 'static>(
        &mut self,
        query: impl FnOnce(&mut State) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        // 宿主的阻塞线程池会轮换线程，WinRT 初始化、会话与订阅保持在同一 MTA 线程。
        let sender = match &self.jobs {
            Some(sender) => sender,
            None => {
                let (sender, receiver) = mpsc::channel::<Job>();
                thread::Builder::new()
                    .name("desktop-kit-media".into())
                    .spawn(move || {
                        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                            return;
                        }
                        if let Ok(manager) = Manager::RequestAsync().and_then(|op| op.join()) {
                            let mut state = State {
                                manager,
                                active: None,
                            };
                            for run in receiver {
                                run(&mut state);
                            }
                        }
                        unsafe { RoUninitialize() };
                    })
                    .map_err(|_| Error::Unavailable)?;
                self.jobs.insert(sender)
            }
        };
        let (response, pending) = mpsc::channel();
        let result = sender
            .send(Box::new(move |state| {
                let _ = response.send(query(state));
            }))
            .map_err(|_| Error::Unavailable)
            .and_then(|_| {
                pending
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap_or(Err(Error::Unavailable))
            });
        if matches!(result, Err(Error::Unavailable)) {
            self.jobs = None;
        }
        result
    }
}

struct State {
    manager: Manager,
    active: Option<Active>,
}

impl State {
    fn selected(&self) -> Result<Option<Session>, Error> {
        match self.manager.GetCurrentSession() {
            Ok(session) => Ok(Some(session)),
            // windows-rs 把成功调用返回的空 COM 指针映射成 Error::empty()。
            Err(e) if e.code().0 == 0 => Ok(None),
            Err(_) => Err(Error::Unavailable),
        }
    }

    fn current(&mut self) -> Result<Option<Track>, Error> {
        let Some(session) = self.selected()? else {
            self.active = None;
            return Ok(None);
        };
        if self.active.as_ref().is_none_or(|a| !a.fresh(&session)) {
            self.active = Some(Active::read(session.clone())?);
        }
        let active = self.active.as_ref().ok_or(Error::Changed)?;
        let playback = Playback::read(&session)?;
        Ok(Some(active.track(&playback)))
    }

    fn control(&self, token: &str, action: Action) -> Result<(), Error> {
        let current = self.active.as_ref().ok_or(Error::Changed)?;
        let selected = self.selected()?.ok_or(Error::Changed)?;
        if current.token != token || !current.fresh(&selected) {
            return Err(Error::Changed);
        }
        // 只对显示过的对象操作，避免按应用名匹配到同一浏览器的其他标签页。
        let session = &current.session;
        let operation = Playback::read(session)?.operation(action)?;
        let request = match operation {
            Operation::Play => session.TryPlayAsync(),
            Operation::Pause => session.TryPauseAsync(),
            Operation::Toggle => session.TryTogglePlayPauseAsync(),
            Operation::Previous => session.TrySkipPreviousAsync(),
            Operation::Next => session.TrySkipNextAsync(),
        }?;
        if request.join()? {
            Ok(())
        } else {
            Err(Error::Rejected)
        }
    }
}

struct Active {
    session: Session,
    changed: Arc<AtomicBool>,
    subscription: i64,
    token: String,
    title: String,
    artist: String,
    album: String,
    cover: Option<String>,
}

impl Drop for Active {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.subscription);
    }
}

impl Active {
    fn read(session: Session) -> Result<Self, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let changed = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&changed);
        let subscription =
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                signal.store(true, Ordering::Release);
                Ok(())
            }))?;
        let mut active = Self {
            session,
            changed,
            subscription,
            token: NEXT.fetch_add(1, Ordering::Relaxed).to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover: None,
        };
        let properties = active.session.TryGetMediaPropertiesAsync()?.join()?;
        active.title = text(properties.Title());
        active.artist = text(properties.Artist());
        active.album = text(properties.AlbumTitle());
        active.cover = cover(&properties);
        Ok(active)
    }

    fn fresh(&self, session: &Session) -> bool {
        self.session == *session && !self.changed.load(Ordering::Acquire)
    }

    fn track(&self, playback: &Playback) -> Track {
        Track {
            token: self.token.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            cover: self.cover.clone(),
            playing: playback.status == Status::Playing,
            can_play: playback.operation(Action::Play).is_ok(),
            can_pause: playback.operation(Action::Pause).is_ok(),
            can_previous: playback.operation(Action::Previous).is_ok(),
            can_next: playback.operation(Action::Next).is_ok(),
        }
    }
}

fn text(value: windows::core::Result<windows::core::HSTRING>) -> String {
    value
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn cover(properties: &Properties) -> Option<String> {
    let stream = properties
        .Thumbnail()
        .ok()?
        .OpenReadAsync()
        .ok()?
        .join()
        .ok()?;
    let size = stream.Size().ok()?;
    if !(1..=1024 * 1024).contains(&size) {
        return None;
    }
    let count = size as u32;
    let buffer = Buffer::Create(count).ok()?;
    let data = stream
        .ReadAsync(&buffer, count, InputStreamOptions::None)
        .ok()?
        .join()
        .ok()?;
    if data.Length().ok()? != count {
        return None;
    }
    let mut bytes = vec![0; count as usize];
    DataReader::FromBuffer(&data)
        .ok()?
        .ReadBytes(&mut bytes)
        .ok()?;
    image_url(&bytes)
}

fn image_url(bytes: &[u8]) -> Option<String> {
    let mime = match bytes {
        [0x89, b'P', b'N', b'G', 13, 10, 26, 10, ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpeg",
        _ => return None,
    };
    Some(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(bytes)
    ))
}

#[derive(Debug, PartialEq, Eq)]
enum Operation {
    Play,
    Pause,
    Toggle,
    Previous,
    Next,
}

#[derive(Default)]
struct Playback {
    status: Status,
    play: bool,
    pause: bool,
    toggle: bool,
    previous: bool,
    next: bool,
}

impl Playback {
    fn read(session: &Session) -> Result<Self, Error> {
        let info = session.GetPlaybackInfo()?;
        let controls = info.Controls()?;
        Ok(Self {
            status: info.PlaybackStatus()?,
            play: controls.IsPlayEnabled().unwrap_or(false),
            pause: controls.IsPauseEnabled().unwrap_or(false),
            toggle: controls.IsPlayPauseToggleEnabled().unwrap_or(false),
            previous: controls.IsPreviousEnabled().unwrap_or(false),
            next: controls.IsNextEnabled().unwrap_or(false),
        })
    }

    fn operation(&self, action: Action) -> Result<Operation, Error> {
        let playing = match self.status {
            Status::Playing => true,
            Status::Paused | Status::Stopped | Status::Opened => false,
            _ => return Err(Error::Disabled),
        };
        match action {
            Action::Previous if self.previous => Ok(Operation::Previous),
            Action::Next if self.next => Ok(Operation::Next),
            Action::Play if playing => Err(Error::Changed),
            Action::Pause if !playing => Err(Error::Changed),
            Action::Play if self.play => Ok(Operation::Play),
            Action::Pause if self.pause => Ok(Operation::Pause),
            Action::Play | Action::Pause if self.toggle => Ok(Operation::Toggle),
            _ => Err(Error::Disabled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_presented_session_can_receive_requests() {
        let mut player = crate::media::Player::default();
        assert_eq!(player.control("1", Action::Play), Err(Error::Changed));
    }

    #[test]
    fn toggle_only_players_do_not_reverse_outdated_intent() {
        let mut playback = Playback {
            status: Status::Paused,
            toggle: true,
            ..Playback::default()
        };
        assert_eq!(playback.operation(Action::Play), Ok(Operation::Toggle));
        assert_eq!(playback.operation(Action::Pause), Err(Error::Changed));
        playback.status = Status::Playing;
        assert_eq!(playback.operation(Action::Play), Err(Error::Changed));
        assert_eq!(playback.operation(Action::Pause), Ok(Operation::Toggle));
        playback.pause = true;
        assert_eq!(playback.operation(Action::Pause), Ok(Operation::Pause));
    }

    #[test]
    fn controls_respect_transport_capabilities_and_transition_state() {
        let mut playback = Playback {
            status: Status::Opened,
            play: true,
            previous: true,
            ..Playback::default()
        };
        assert_eq!(playback.operation(Action::Play), Ok(Operation::Play));
        assert_eq!(playback.operation(Action::Next), Err(Error::Disabled));
        assert_eq!(
            playback.operation(Action::Previous),
            Ok(Operation::Previous)
        );
        playback.next = true;
        assert_eq!(playback.operation(Action::Next), Ok(Operation::Next));
        playback.status = Status::Changing;
        for action in [Action::Play, Action::Pause, Action::Previous, Action::Next] {
            assert_eq!(playback.operation(action), Err(Error::Disabled));
        }
    }

    #[test]
    fn artwork_accepts_only_local_raster_signatures() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
        assert_eq!(
            image_url(&STANDARD.decode(png).unwrap()),
            Some(format!("data:image/png;base64,{png}"))
        );
        assert_eq!(
            image_url(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            None
        );
        assert_eq!(image_url(b"https://example.invalid/cover.jpg"), None);
        assert_eq!(image_url(&[]), None);
    }
}
