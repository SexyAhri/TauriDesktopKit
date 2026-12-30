// Keep the service errors usable with ? even when IPC errors are not selected.
// Each mapping is exhaustive, so adding a case requires a stable public code.
macro_rules! service_error {
    ($feature:literal, $ty:ty, { $($pat:pat => $code:literal),+ $(,)? }) => {
        #[cfg(feature = $feature)]
        impl $ty {
            /// Stable diagnostic key. Map it to a product-specific, localized message.
            pub const fn code(&self) -> &'static str {
                match self { $($pat => $code),+ }
            }
        }
        #[cfg(feature = $feature)]
        impl std::fmt::Display for $ty {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.code())
            }
        }
        #[cfg(feature = $feature)]
        impl std::error::Error for $ty {}
    };
}

service_error!("audio", crate::audio::Error, {
    Self::Unsupported => "audio.platform",
    Self::Unavailable => "audio.read",
    Self::DeviceUnavailable => "audio.device",
    Self::InvalidVolume => "audio.range",
    Self::WriteFailed => "audio.write",
});
service_error!("media", crate::media::Error, {
    Self::Unsupported => "media.platform",
    Self::Unavailable => "media.read",
    Self::Changed => "media.changed",
    Self::Disabled => "media.disabled",
    Self::Rejected => "media.rejected",
});
service_error!("capture", crate::capture::Error, {
    Self::Unsupported => "spectrum.platform",
    Self::Device => "spectrum.device",
    Self::Stream => "spectrum.stream",
});
service_error!("overlay", crate::overlay::Error, {
    Self::Unsupported => "overlay.platform",
    Self::Display => "overlay.display",
    Self::Desktop => "overlay.desktop",
    Self::Window => "overlay.window",
});
service_error!("downloads", crate::downloads::DownloadError, {
    Self::AlreadyStarted => "download.started",
    Self::Cancelled => "download.cancelled",
    Self::InvalidUrl => "download.url",
    Self::Http(_) => "download.http",
    Self::Timeout => "download.timeout",
    Self::TooLarge => "download.size",
    Self::Network => "download.network",
});
service_error!("updater", crate::updater::Error, {
    Self::Configuration => "update.config",
    Self::Transport => "update.transport",
    Self::Check => "update.check",
    Self::Download => "update.download",
    Self::Signature => "update.signature",
    Self::InvalidState => "update.state",
    Self::Unsaved => "update.unsaved",
    Self::Install => "update.install",
});

#[cfg(all(test, feature = "downloads"))]
#[test]
fn error_codes_are_stable_and_do_not_erase_native_details() {
    use crate::{downloads::DownloadError, tasks::TaskError};
    use std::error::Error;
    let error = TaskError::Failed(DownloadError::Http(404));
    let source = error.source().unwrap();
    assert_eq!(source.to_string(), "download.http");
    assert_eq!(
        source.downcast_ref::<DownloadError>(),
        Some(&DownloadError::Http(404))
    );
    assert_eq!(DownloadError::Cancelled.code(), "download.cancelled");
}
