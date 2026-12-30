//! Typed, targeted Tauri events. A destination is not an authorization
//! boundary. Send only IPC-safe payloads and grant emit/listen separately.
use serde::{de::DeserializeOwned, Serialize};
use std::marker::PhantomData;
use tauri::{AppHandle, Emitter, EventId, EventTarget, Listener, Manager, Runtime, WebviewWindow};

/// One named JSON payload shared by Rust senders and receivers.
pub struct Topic<T> {
    name: String,
    payload: PhantomData<fn() -> T>,
}

impl<T> Topic<T> {
    /// Validate before calling Tauri's panicking listener API.
    pub fn new(name: impl Into<String>) -> tauri::Result<Self> {
        let name = name.into();
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_alphanumeric() || "-/:_".contains(ch))
        {
            return Err(tauri::Error::IllegalEventName(name));
        }
        Ok(Self {
            name,
            payload: PhantomData,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Never broadcast on a miss. Success indicates dispatch, not delivery
    /// confirmation. Use a command or a channel for request/response flows.
    pub fn send<R: Runtime>(&self, app: &AppHandle<R>, label: &str, value: &T) -> tauri::Result<()>
    where
        T: Serialize,
    {
        app.get_webview_window(label)
            .ok_or(tauri::Error::WindowNotFound)?;
        app.emit_to(EventTarget::webview_window(label), &self.name, value)
    }

    pub fn listen<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        receive: impl Fn(serde_json::Result<T>) + Send + 'static,
    ) -> Subscription<R>
    where
        T: DeserializeOwned,
    {
        let id = window.listen(self.name.clone(), move |event| {
            receive(serde_json::from_str(event.payload()));
        });
        Subscription {
            app: window.app_handle().clone(),
            id: Some(id),
        }
    }
}

#[must_use = "Dropping the subscription unregisters its handler"]
pub struct Subscription<R: Runtime> {
    app: AppHandle<R>,
    id: Option<EventId>,
}

impl<R: Runtime> Subscription<R> {
    pub fn unsubscribe(&mut self) {
        if let Some(id) = self.id.take() {
            self.app.unlisten(id);
        }
    }
}

impl<R: Runtime> Drop for Subscription<R> {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tauri::{test::mock_app, WebviewUrl, WebviewWindowBuilder};

    #[test]
    fn directed_delivery_never_falls_back_to_broadcast_and_drop_removes_listeners() {
        let app = mock_app();
        let window = |label| {
            WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap()
        };
        let first = window("first");
        let second = window("second");
        let topic = Topic::<u32>::new("app/state:changed").unwrap();
        let (tx, rx) = mpsc::channel();
        let listen = |window: &WebviewWindow<_>, id| {
            let tx = tx.clone();
            topic.listen(window, move |result| tx.send((id, result.ok())).unwrap())
        };
        let first_guard = listen(&first, 1);
        let mut second_guard = listen(&second, 2);
        topic.send(app.handle(), "second", &7).unwrap();
        assert_eq!(rx.try_recv().unwrap(), (2, Some(7)));
        assert!(rx.try_recv().is_err());
        assert!(matches!(
            topic.send(app.handle(), "missing", &9),
            Err(tauri::Error::WindowNotFound)
        ));
        app.emit_to("first", topic.name(), "not an integer")
            .unwrap();
        assert_eq!(rx.try_recv().unwrap(), (1, None));
        drop(first_guard);
        second_guard.unsubscribe();
        second_guard.unsubscribe();
        for label in ["first", "second"] {
            topic.send(app.handle(), label, &11).unwrap();
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn invalid_event_names_fail_before_registration() {
        for name in ["", "app bad", "a.b", "invalid*"] {
            assert!(Topic::<()>::new(name).is_err());
        }
    }
}
