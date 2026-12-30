//! Opt-in system backgrounds for ordinary transparent windows. The host
//! keeps an opaque CSS surface until the requested material is confirmed.
//! Do not combine this with another owner of the DWM frame or backdrop.

use serde::{Deserialize, Serialize};
use tauri::{Runtime, WebviewWindow};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    #[default]
    Solid,
    Mica,
    Acrylic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fallback {
    Unsupported,
    HighContrast,
    TransparencyDisabled,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Applied {
    pub material: Material,
    pub fallback: Option<Fallback>,
}

fn outcome(requested: Material, result: Result<(), Fallback>) -> Applied {
    match (requested, result) {
        (Material::Solid, _) | (_, Ok(())) => Applied {
            material: requested,
            fallback: None,
        },
        (_, Err(reason)) => Applied {
            material: Material::Solid,
            fallback: Some(reason),
        },
    }
}

/// Run on the window's UI thread. Reapply when the resolved light/dark
/// preference or accessibility settings change. A fallback requires an
/// opaque surface, even if the previous frame was translucent.
pub fn apply<R: Runtime>(
    window: &WebviewWindow<R>,
    requested: Material,
    dark: bool,
) -> tauri::Result<Applied> {
    #[cfg(windows)]
    {
        let hwnd = window.hwnd()?;
        let result = native::configure(hwnd.0, requested, dark);
        Ok(outcome(requested, result))
    }
    #[cfg(not(windows))]
    {
        let _ = (window, dark);
        Ok(outcome(requested, Err(Fallback::Unsupported)))
    }
}

#[cfg(any(windows, test))]
fn allowed(contrast: bool, transparent: Option<bool>, composition: bool) -> Result<(), Fallback> {
    if contrast {
        Err(Fallback::HighContrast)
    } else if transparent == Some(false) {
        Err(Fallback::TransparencyDisabled)
    } else if transparent.is_none() || !composition {
        Err(Fallback::Unavailable)
    } else {
        Ok(())
    }
}

#[cfg(windows)]
mod native {
    use super::{allowed, Fallback, Material};
    use std::mem::size_of;
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmIsCompositionEnabled,
            DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Controls::MARGINS,
            WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST},
        },
    };

    fn supported() -> Result<(), Fallback> {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let mut composition = 0;
        // SAFETY: both output pointers refer to initialized, correctly sized locals.
        unsafe {
            if SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&raw mut contrast).cast(),
                0,
            ) == 0
                || DwmIsCompositionEnabled(&mut composition) < 0
            {
                return Err(Fallback::Unavailable);
            }
        }
        let transparent = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|key| key.get_u32("EnableTransparency"))
            .ok()
            .map(|value| value != 0);
        allowed(
            contrast.dwFlags & HCF_HIGHCONTRASTON != 0,
            transparent,
            composition != 0,
        )
    }

    fn set(hwnd: HWND, key: i32, value: i32) -> bool {
        // SAFETY: both attributes here take a 32-bit integer (BOOL or enum).
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                key as u32,
                (&raw const value).cast(),
                size_of::<i32>() as u32,
            ) >= 0
        }
    }

    fn backdrop(hwnd: HWND) -> Result<i32, Fallback> {
        let mut value = 0i32;
        // SAFETY: SYSTEMBACKDROP_TYPE is a signed 32-bit enum.
        let hr = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&raw mut value).cast(),
                size_of::<i32>() as u32,
            )
        };
        (hr >= 0).then_some(value).ok_or(Fallback::Unsupported)
    }

    fn extend(hwnd: HWND, margin: i32) -> bool {
        let margins = MARGINS {
            cxLeftWidth: margin,
            cxRightWidth: margin,
            cyTopHeight: margin,
            cyBottomHeight: margin,
        };
        // SAFETY: the HWND comes from this WebviewWindow and the structure lives through the call.
        unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
    }

    pub(super) fn configure(hwnd: HWND, requested: Material, dark: bool) -> Result<(), Fallback> {
        let effect = match requested {
            Material::Solid => DWMSBT_NONE,
            Material::Mica => DWMSBT_MAINWINDOW,
            Material::Acrylic => DWMSBT_TRANSIENTWINDOW,
        };
        let clear = || {
            set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
            extend(hwnd, 0);
        };
        if requested == Material::Solid {
            clear();
            return Ok(());
        }
        let attempt = || {
            supported()?;
            backdrop(hwnd)?;
            if !set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark))
                || !extend(hwnd, -1)
                || !set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, effect)
                || backdrop(hwnd)? != effect
            {
                return Err(Fallback::Unavailable);
            }
            Ok(())
        };
        let result = attempt();
        if result.is_err() {
            clear();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_or_unknown_system_policy_keeps_an_opaque_surface() {
        for (contrast, transparent, composition, expected) in [
            (true, Some(false), false, Fallback::HighContrast),
            (false, Some(false), true, Fallback::TransparencyDisabled),
            (false, None, true, Fallback::Unavailable),
            (false, Some(true), false, Fallback::Unavailable),
        ] {
            let result = allowed(contrast, transparent, composition);
            for effect in [Material::Mica, Material::Acrylic] {
                let applied = outcome(effect, result);
                assert_eq!(applied.material, Material::Solid);
                assert_eq!(applied.fallback, Some(expected));
            }
        }
    }

    #[test]
    fn explicit_solid_does_not_require_dwm() {
        assert_eq!(
            outcome(Material::Solid, Err(Fallback::Unsupported)).fallback,
            None
        );
        let applied = outcome(Material::Mica, allowed(false, Some(true), true));
        assert_eq!(applied.material, Material::Mica);
        assert_eq!(applied.fallback, None);
    }
}
