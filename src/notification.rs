//! 按宿主的 Windows 应用标识提交纯文本通知。

/// 使用宿主自己的 AppUserModelID。系统禁用通知时返回 PermissionDenied。
/// 成功表示系统接收了请求，横幅仍受勿扰模式和通知中心设置影响。
#[cfg(windows)]
pub fn send(app_id: &str, title: &str, body: &str) -> std::io::Result<()> {
    native::send(app_id, title, body)
}

#[cfg(not(windows))]
pub fn send(_: &str, _: &str, _: &str) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
mod native {
    use std::io;
    use windows::{
        core::{HRESULT, HSTRING},
        Data::Xml::Dom::XmlDocument,
        Win32::{
            Foundation::{ERROR_NOT_FOUND, E_ACCESSDENIED, RPC_E_CHANGED_MODE},
            System::WinRT::{
                RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED,
            },
        },
        UI::Notifications::{
            NotificationSetting, ToastNotification, ToastNotificationManager, ToastTemplateType,
        },
    };

    struct Apartment;

    impl Apartment {
        fn enter() -> windows::core::Result<Self> {
            // WebView 主线程可能已使用 STA，后台线程通常使用 MTA。
            unsafe {
                if let Err(error) = RoInitialize(RO_INIT_MULTITHREADED) {
                    if error.code() != RPC_E_CHANGED_MODE {
                        return Err(error);
                    }
                    RoInitialize(RO_INIT_SINGLETHREADED)?;
                }
            }
            Ok(Self)
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            // 每次成功的 RoInitialize 都要在同一线程配对释放。
            unsafe { RoUninitialize() }
        }
    }

    fn content(title: &str, body: &str) -> windows::core::Result<XmlDocument> {
        let xml = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
        let lines = xml.GetElementsByTagName(&HSTRING::from("text"))?;
        lines.Item(0)?.SetInnerText(&HSTRING::from(title))?;
        lines.Item(1)?.SetInnerText(&HSTRING::from(body))?;
        Ok(xml)
    }

    fn check_setting(setting: windows::core::Result<NotificationSetting>) -> io::Result<()> {
        match setting {
            Ok(NotificationSetting::Enabled) => Ok(()),
            Ok(_) => Err(io::ErrorKind::PermissionDenied.into()),
            // 首次提交前，Windows 可能还没有为该标识建立设置记录。
            Err(error) if error.code() == HRESULT::from_win32(ERROR_NOT_FOUND.0) => Ok(()),
            Err(error) => Err(system_error(error)),
        }
    }

    fn system_error(error: windows::core::Error) -> io::Error {
        if error.code() == E_ACCESSDENIED {
            io::ErrorKind::PermissionDenied.into()
        } else {
            error.into()
        }
    }

    pub(super) fn send(app_id: &str, title: &str, body: &str) -> io::Result<()> {
        if app_id.trim().is_empty()
            || title.trim().is_empty()
            || [app_id, title, body]
                .iter()
                .any(|value| value.contains('\0'))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let _apartment = Apartment::enter()?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))
            .map_err(system_error)?;
        check_setting(notifier.Setting())?;
        let toast = ToastNotification::CreateToastNotification(&content(title, body)?)?;
        notifier.Show(&toast).map_err(system_error)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn template_keeps_literal_text_without_sending() -> windows::core::Result<()> {
            let _apartment = Apartment::enter()?;
            let xml = content("报告 & 备注", "<text>字面内容 ✓</text>")?;
            let lines = xml.GetElementsByTagName(&HSTRING::from("text"))?;
            assert_eq!(lines.Length()?, 2);
            assert_eq!(lines.Item(0)?.InnerText()?.to_string_lossy(), "报告 & 备注");
            assert_eq!(
                lines.Item(1)?.InnerText()?.to_string_lossy(),
                "<text>字面内容 ✓</text>"
            );
            Ok(())
        }

        #[test]
        fn notification_policy_is_observed() {
            assert_eq!(
                system_error(windows::core::Error::from_hresult(E_ACCESSDENIED)).kind(),
                io::ErrorKind::PermissionDenied
            );
            check_setting(Ok(NotificationSetting::Enabled)).unwrap();
            for setting in [
                NotificationSetting::DisabledForUser,
                NotificationSetting::DisabledForApplication,
                NotificationSetting::DisabledByGroupPolicy,
                NotificationSetting::DisabledByManifest,
            ] {
                assert_eq!(
                    check_setting(Ok(setting)).unwrap_err().kind(),
                    io::ErrorKind::PermissionDenied
                );
            }
        }

        #[test]
        fn only_missing_initial_settings_allow_first_submission() {
            let query_error = |code| check_setting(Err(windows::core::Error::from_hresult(code)));
            query_error(HRESULT::from_win32(ERROR_NOT_FOUND.0)).unwrap();
            assert_eq!(
                query_error(E_ACCESSDENIED).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
            assert!(query_error(windows::Win32::Foundation::E_FAIL).is_err());
        }
    }
}

#[cfg(all(test, not(windows)))]
#[test]
fn unsupported_on_other_platforms() {
    assert_eq!(
        send("example", "Title", "Body").unwrap_err().kind(),
        std::io::ErrorKind::Unsupported
    );
}
