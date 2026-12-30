use std::sync::Mutex;
use tauri::ipc::Channel;

/// A request to check unsaved work, addressed only to the editor that registered.
/// The host decides whether to hide, prevent a close, or exit after confirmation.
#[derive(Default)]
pub struct ExitRequests(Mutex<Option<Channel<()>>>);

impl ExitRequests {
    /// Bind during editor initialization, before editing is enabled.
    pub fn bind(&self, channel: Channel<()>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(channel);
    }

    /// Call when the editor page starts navigating or is destroyed.
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// True means a decision is pending in the editor. Only an unbound editor
    /// returns false. A delivery failure must not authorize discarding work.
    pub fn request(&self) -> tauri::Result<bool> {
        let channel = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(channel) = channel {
            channel.send(())?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn reloading_replaces_the_editor_and_failed_delivery_never_approves_exit() {
        let requests = ExitRequests::default();
        assert!(!requests.request().unwrap());
        let (sent, received) = mpsc::channel();
        for id in [1, 2] {
            let sent = sent.clone();
            requests.bind(Channel::new(move |_| {
                sent.send(id).unwrap();
                Ok(())
            }));
            assert!(requests.request().unwrap());
            assert_eq!(received.try_recv().unwrap(), id);
        }
        requests.bind(Channel::new(|_| {
            Err(tauri::Error::AssetNotFound("gone".into()))
        }));
        assert!(requests.request().is_err());
        requests.clear();
        assert!(!requests.request().unwrap());
    }
}
