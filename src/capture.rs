//! 指定输出端点的回环分析。原始样本仅由采集线程持有。

use crate::spectrum::Frame;

pub const SUPPORTED: bool = cfg!(windows);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    /// ID 不是可用的输出端点，或端点已失效。
    Device,
    /// 无法启动或继续读取音频流。
    Stream,
}

pub struct Capture {
    #[cfg(windows)]
    worker: native::Worker,
}

impl Capture {
    /// 同步等待指定输出端点启动，建议在阻塞线程调用。不会回退到其他设备。
    #[cfg(windows)]
    pub fn start(id: &str) -> Result<Self, Error> {
        if id.is_empty() || id.contains('\0') {
            return Err(Error::Device);
        }
        Ok(Self {
            worker: native::Worker::start(id.to_owned())?,
        })
    }

    #[cfg(not(windows))]
    pub fn start(_: &str) -> Result<Self, Error> {
        Err(Error::Unsupported)
    }

    /// 只保留最新一帧。无播放时为零，采集线程异常退出后返回错误。
    #[cfg(windows)]
    pub fn latest(&self) -> Result<Frame, Error> {
        self.worker.latest()
    }

    #[cfg(not(windows))]
    pub fn latest(&self) -> Result<Frame, Error> {
        Err(Error::Unsupported)
    }

    /// 停止并等待线程释放资源。直接丢弃句柄效果相同。
    pub fn stop(self) {
        drop(self);
    }
}

#[cfg(windows)]
mod native {
    use super::{Error, Frame};
    use crate::spectrum::Analyzer;
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc, Arc, Mutex,
        },
        thread::{self, JoinHandle},
        time::{Duration, Instant},
    };
    use wasapi::{DeviceEnumerator, DeviceState, Direction, SampleType, StreamMode, WaveFormat};

    const RATE: u32 = 48_000;

    struct Shared {
        stop: AtomicBool,
        frame: Mutex<Result<Frame, Error>>,
    }

    pub(super) struct Worker {
        state: Arc<Shared>,
        thread: Option<JoinHandle<()>>,
    }

    impl Worker {
        pub(super) fn start(id: String) -> Result<Self, Error> {
            let state = Arc::new(Shared {
                stop: AtomicBool::new(false),
                frame: Mutex::new(Ok(Frame::default())),
            });
            let shared = Arc::clone(&state);
            let (ready, started) = mpsc::channel();
            let thread = thread::Builder::new()
                .name("kit-loopback".into())
                .spawn(move || {
                    let result = if wasapi::initialize_mta().is_ok() {
                        let result = capture(&id, &shared, &ready);
                        wasapi::deinitialize();
                        result
                    } else {
                        Err(Error::Stream)
                    };
                    if let Err(error) = result {
                        if let Ok(mut frame) = shared.frame.lock() {
                            *frame = Err(error);
                        }
                        let _ = ready.send(Err(error));
                    }
                })
                .map_err(|_| Error::Stream)?;
            let worker = Self {
                state,
                thread: Some(thread),
            };
            started.recv().map_err(|_| Error::Stream)??;
            Ok(worker)
        }

        pub(super) fn latest(&self) -> Result<Frame, Error> {
            let frame = self.state.frame.lock().map_err(|_| Error::Stream)?;
            if frame.is_ok() && self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
                return Err(Error::Stream);
            }
            frame.clone()
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            self.state.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn capture(
        id: &str,
        shared: &Shared,
        ready: &mpsc::Sender<Result<(), Error>>,
    ) -> Result<(), Error> {
        let device = DeviceEnumerator::new()
            .and_then(|enumerator| enumerator.get_device(id))
            .map_err(|_| Error::Device)?;
        // WASAPI 对输入端点执行 Capture 会直接打开麦克风，必须先查明实际数据方向。
        if device.get_direction() != Direction::Render
            || device.get_state().map_err(|_| Error::Device)? != DeviceState::Active
        {
            return Err(Error::Device);
        }
        let mut client = device.get_iaudioclient().map_err(|_| Error::Device)?;
        let format = WaveFormat::new(32, 32, &SampleType::Float, RATE as usize, 2, None);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 0,
        };
        client
            .initialize_client(&format, &Direction::Capture, &mode)
            .map_err(|_| Error::Stream)?;
        let event = client.set_get_eventhandle().map_err(|_| Error::Stream)?;
        let reader = client.get_audiocaptureclient().map_err(|_| Error::Stream)?;
        let capacity = client.get_buffer_size().map_err(|_| Error::Stream)? as usize;
        let mut bytes = vec![0; capacity * 8];
        let mut analyzer = Analyzer::new(RATE).map_err(|_| Error::Stream)?;
        let mut last = None::<Instant>;
        client.start_stream().map_err(|_| Error::Stream)?;
        let _ = ready.send(Ok(()));
        while !shared.stop.load(Ordering::Relaxed) {
            // 暂停播放时可能完全没有事件。定期检查端点与停止请求，清空过期电平。
            let _ = event.wait_for_event(40);
            if last.is_some_and(|time| time.elapsed() >= Duration::from_millis(150)) {
                last = None;
                analyzer.reset();
                *shared.frame.lock().map_err(|_| Error::Stream)? = Ok(Frame::default());
            }
            while !shared.stop.load(Ordering::Relaxed)
                && reader
                    .get_next_packet_size()
                    .map_err(|_| Error::Device)?
                    .unwrap_or(0)
                    > 0
            {
                let (count, info) = reader
                    .read_from_device(&mut bytes)
                    .map_err(|_| Error::Stream)?;
                if count == 0 {
                    break;
                }
                if info.flags.data_discontinuity {
                    analyzer.reset();
                }
                let samples = bytes[..count as usize * 8]
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|pair| {
                        if info.flags.silent {
                            [0.0; 2]
                        } else {
                            [
                                f32::from_le_bytes(pair[..4].try_into().unwrap()),
                                f32::from_le_bytes(pair[4..].try_into().unwrap()),
                            ]
                        }
                    });
                if let Some(frame) = analyzer.push(samples) {
                    *shared.frame.lock().map_err(|_| Error::Stream)? = Ok(frame);
                }
                last = Some(Instant::now());
            }
        }
        client.stop_stream().map_err(|_| Error::Stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_ids_do_not_open_a_default_device() {
        for id in ["", "device\0other"] {
            let error = if SUPPORTED {
                Error::Device
            } else {
                Error::Unsupported
            };
            assert_eq!(Capture::start(id).err(), Some(error));
        }
    }
}
