use std::{
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tauri::{async_runtime, Runtime, WebviewWindow};

type Slot = Mutex<Option<Pending>>;

struct Pending {
    id: Arc<()>,
    task: async_runtime::JoinHandle<()>,
}

// A timeout may already have posted a callback to the UI thread when the host
// reopens the window. Only a matching callback may consume the current slot.
struct Expiry {
    slot: Weak<Slot>,
    id: Arc<()>,
}

impl Expiry {
    fn claim(&self) -> bool {
        let Some(slot) = self.slot.upgrade() else {
            return false;
        };
        let mut pending = slot.lock().unwrap_or_else(|e| e.into_inner());
        if pending
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(&p.id, &self.id))
        {
            *pending = None;
            return true;
        }
        false
    }
}

impl Drop for Expiry {
    fn drop(&mut self) {
        // Also clear a failed dispatch. Never clear a newer timer.
        self.claim();
    }
}

/// Optional, bounded reuse for one secondary window. Keep one instance per
/// label. The host decides whether to intercept closing, hides the window and
/// stops its activities. Call `cancel` before revealing or replacing it.
///
/// This does not suspend a webview, authorize closing an editor, or own its
/// contents. Never defer destruction of a window that must close immediately.
#[derive(Default)]
pub struct IdleWindow {
    slot: Arc<Slot>,
}

impl IdleWindow {
    /// After the grace period, request destruction on the UI thread only if
    /// the original window is still hidden and the timer was not cancelled.
    pub fn release_after<R: Runtime>(&self, window: &WebviewWindow<R>, grace: Duration) {
        let target = window.clone();
        self.schedule(grace, move |expiry| {
            let window = target.clone();
            let _ = target.run_on_main_thread(move || {
                if window.is_visible().is_ok_and(|visible| !visible) && expiry.claim() {
                    let _ = window.destroy();
                }
            });
        });
    }

    /// Whether the host parked this window and has not yet reclaimed it.
    pub fn pending(&self) -> bool {
        self.slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Disarm a pending release. Returns true only for an outstanding timer.
    pub fn cancel(&self) -> bool {
        let old = self.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(pending) = old {
            pending.task.abort();
            return true;
        }
        false
    }

    fn schedule(&self, grace: Duration, fire: impl FnOnce(Expiry) + Send + 'static) {
        let id = Arc::new(());
        let expiry = Expiry {
            slot: Arc::downgrade(&self.slot),
            id: id.clone(),
        };
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let task = async_runtime::spawn(async move {
            tokio::time::sleep(grace).await;
            fire(expiry);
        });
        let old = slot.replace(Pending { id, task });
        drop(slot);
        if let Some(pending) = old {
            pending.task.abort();
        }
    }
}

impl Drop for IdleWindow {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn queued(timer: &IdleWindow) -> Expiry {
        let (send, receive) = mpsc::channel();
        timer.schedule(Duration::ZERO, move |expiry| send.send(expiry).unwrap());
        receive.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn queued_releases_cannot_destroy_a_reopened_or_replaced_window() {
        let timer = IdleWindow::default();
        assert!(!timer.cancel());
        let cancelled = queued(&timer);
        assert!(timer.cancel());
        let replaced = queued(&timer);
        let current = queued(&timer);
        assert!(!cancelled.claim());
        drop(replaced);
        assert!(timer.pending());
        assert!(current.claim());
        assert!(!current.claim());
        assert!(!timer.pending());
    }

    #[test]
    fn failure_to_dispatch_or_dropping_the_owner_disarms_the_release() {
        let timer = IdleWindow::default();
        drop(queued(&timer));
        assert!(!timer.pending());
        let late = queued(&timer);
        drop(timer);
        assert!(!late.claim());
    }
}
