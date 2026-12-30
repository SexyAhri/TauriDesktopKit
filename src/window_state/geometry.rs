use crate::window::fit_axis;
use serde::{Deserialize, Serialize};

/// 显示器的物理工作区，不包括任务栏。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Screen {
    pub name: Option<String>,
    pub origin: (i32, i32),
    pub extent: (u32, u32),
    pub scale: f64,
}

impl Screen {
    fn valid(&self) -> bool {
        let valid_axis =
            |origin: i32, extent| extent > 0 && origin.checked_add_unsigned(extent).is_some();
        self.scale.is_finite()
            && self.scale > 0.0
            && valid_axis(self.origin.0, self.extent.0)
            && valid_axis(self.origin.1, self.extent.1)
    }
}

/// 保存原始物理像素和缩放倍数，避免经整数逻辑像素中转时丢失精度。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Placement {
    screen: Screen,
    offset: (i64, i64),
    inner: (u32, u32),
}

impl Placement {
    pub(super) fn valid(&self) -> bool {
        self.screen.valid() && self.inner.0 > 0 && self.inner.1 > 0
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Bounds {
    pub position: (i32, i32),
    pub inner: (u32, u32),
    pub minimum: (u32, u32),
}

pub(super) fn capture(
    screen: &Screen,
    position: (i32, i32),
    inner: (u32, u32),
) -> Option<Placement> {
    if !screen.valid() || inner.0 == 0 || inner.1 == 0 {
        return None;
    }
    Some(Placement {
        screen: screen.clone(),
        offset: (
            i64::from(position.0) - i64::from(screen.origin.0),
            i64::from(position.1) - i64::from(screen.origin.1),
        ),
        inner,
    })
}

pub(super) fn select_screen(saved: &Placement, screens: &[Screen]) -> Option<usize> {
    let old = &saved.screen;
    if !old.valid() {
        return None;
    }
    // 同型号显示器可能同名。无名屏只按原点匹配，避免随意选中另一块屏幕。
    screens
        .iter()
        .enumerate()
        .filter(|(_, screen)| {
            screen.valid()
                && screen.name == old.name
                && (old.name.is_some() || screen.origin == old.origin)
        })
        .min_by_key(|(_, screen)| {
            u64::from(screen.origin.0.abs_diff(old.origin.0))
                + u64::from(screen.origin.1.abs_diff(old.origin.1))
        })
        .map(|(index, _)| index)
}

pub(super) fn restore(
    saved: &Placement,
    screen: &Screen,
    frame: (u32, u32),
    minimum: (u32, u32),
    margin: u32,
) -> Option<Bounds> {
    if !saved.valid() || !screen.valid() {
        return None;
    }
    let ratio = screen.scale / saved.screen.scale;
    if !ratio.is_finite() || ratio <= 0.0 {
        return None;
    }
    let pixels = |logical: u32| (f64::from(logical) * screen.scale).round() as u32;
    let fit = |origin, extent: u32, frame, offset: i64, inner, minimum| {
        let room = extent.checked_sub(frame).filter(|&room| room > 0)?;
        let inner = (f64::from(inner) * ratio).round() as u32;
        let minimum = pixels(minimum);
        // 仅在原尺寸放不下时留白，且优先保留最小尺寸。允许用户把窗口贴边。
        let margin = if inner > room {
            pixels(margin).min(room.saturating_sub(minimum) / 2)
        } else {
            0
        };
        let mut axis = fit_axis(origin, extent, frame, 1.0, inner, minimum, margin);
        let offset = (offset as f64 * ratio).round() as u32;
        axis.position = origin.saturating_add_unsigned(offset.min(room - axis.inner));
        Some(axis)
    };
    let x = fit(
        screen.origin.0,
        screen.extent.0,
        frame.0,
        saved.offset.0,
        saved.inner.0,
        minimum.0,
    )?;
    let y = fit(
        screen.origin.1,
        screen.extent.1,
        frame.1,
        saved.offset.1,
        saved.inner.1,
        minimum.1,
    )?;
    Some(Bounds {
        position: (x.position, y.position),
        inner: (x.inner, y.inner),
        minimum: (x.minimum, y.minimum),
    })
}

/// A different display has no meaningful previous edge offset. Preserve the
/// logical client size and center the entire frame in its current work area.
pub(super) fn relocate(
    saved: &Placement,
    target: &Screen,
    frame: (u32, u32),
    minimum: (u32, u32),
    margin: u32,
) -> Option<Bounds> {
    let mut bounds = restore(saved, target, frame, minimum, margin)?;
    let center = |origin: i32, extent: u32, frame: u32, inner: u32| {
        origin.saturating_add_unsigned(extent.saturating_sub(frame).saturating_sub(inner) / 2)
    };
    bounds.position = (
        center(target.origin.0, target.extent.0, frame.0, bounds.inner.0),
        center(target.origin.1, target.extent.1, frame.1, bounds.inner.1),
    );
    Some(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left() -> Screen {
        Screen {
            name: Some("left".into()),
            origin: (-1920, -40),
            extent: (1920, 1040),
            scale: 1.25,
        }
    }

    #[test]
    fn preserves_exact_pixels_and_edges_on_the_same_screen() {
        let screen = left();
        let saved = capture(&screen, (-1920, -40), (1901, 1001)).unwrap();
        let json = serde_json::to_string(&saved).unwrap();
        let loaded = serde_json::from_str(&json).unwrap();
        let bounds = restore(&loaded, &screen, (16, 39), (400, 300), 24).unwrap();
        assert_eq!(bounds.position, screen.origin);
        assert_eq!(bounds.inner, (1901, 1001));
        assert_eq!(bounds.minimum, (500, 375));
    }

    #[test]
    fn disconnected_screen_retains_logical_size_and_centers_the_complete_frame() {
        let saved = capture(&left(), (-1890, 40), (900, 600)).unwrap();
        let target = Screen {
            name: Some("laptop".into()),
            origin: (32, -900),
            extent: (1540, 900),
            scale: 1.5,
        };
        let bounds = relocate(&saved, &target, (20, 48), (340, 320), 16).unwrap();
        assert_eq!(bounds.inner, (1080, 720));
        assert_eq!(bounds.position, (252, -834));
        let small = Screen {
            extent: (590, 540),
            ..target
        };
        let bounds = relocate(&saved, &small, (20, 48), (340, 320), 16).unwrap();
        assert_eq!(bounds.minimum, (510, 480));
        assert_eq!(bounds.inner, (522, 480));
        assert_eq!(bounds.position, (56, -894));
    }

    #[test]
    fn moves_with_taskbar_and_scales_offsets_and_size_once() {
        let saved = capture(&left(), (-1818, 22), (751, 501)).unwrap();
        let screen = Screen {
            origin: (40, 60),
            scale: 1.5,
            ..left()
        };
        let bounds = restore(&saved, &screen, (18, 48), (400, 300), 24).unwrap();
        assert_eq!(bounds.position, (162, 134));
        assert_eq!(bounds.inner, (901, 601));
        assert_eq!(bounds.minimum, (600, 450));
    }

    #[test]
    fn matches_nearest_namesake_and_leaves_missing_screen_fallback_to_caller() {
        let saved = capture(&left(), (-1500, 0), (800, 600)).unwrap();
        let moved = Screen {
            origin: (-1920, 0),
            ..left()
        };
        let other = Screen {
            origin: (0, 0),
            ..left()
        };
        assert_eq!(select_screen(&saved, &[other, moved]), Some(1));
        let replacement = Screen {
            name: Some("other".into()),
            ..left()
        };
        assert_eq!(select_screen(&saved, &[replacement]), None);
        assert_eq!(select_screen(&saved, &[]), None);
    }

    #[test]
    fn unnamed_screens_require_a_matching_origin() {
        let screen = Screen {
            name: None,
            ..left()
        };
        let saved = capture(&screen, screen.origin, (700, 400)).unwrap();
        let other = Screen {
            origin: (0, 0),
            ..screen.clone()
        };
        assert_eq!(select_screen(&saved, std::slice::from_ref(&other)), None);
        assert_eq!(select_screen(&saved, &[other, screen]), Some(1));
    }

    #[test]
    fn keeps_outer_frame_visible_and_prioritizes_minimum_over_margin() {
        let saved = capture(&left(), (-2000, 600), (1250, 950)).unwrap();
        let small = Screen {
            origin: (0, 50),
            extent: (816, 440),
            scale: 1.0,
            ..left()
        };
        let bounds = restore(&saved, &small, (16, 40), (600, 390), 24).unwrap();
        assert_eq!(bounds.inner, (752, 390));
        assert_eq!(bounds.minimum, (600, 390));
        assert_eq!(bounds.position, (0, 60));
    }

    #[test]
    fn rejects_unusable_geometry_including_corrupt_saved_data() {
        let mut saved = capture(&left(), (0, 0), (10, 10)).unwrap();
        assert!(capture(&left(), (0, 0), (0, 10)).is_none());
        assert!(restore(&saved, &left(), (1920, 0), (1, 1), 0).is_none());
        for scale in [0.0, -1.0, f64::INFINITY, f64::NAN] {
            saved.screen.scale = scale;
            assert!(restore(&saved, &left(), (0, 0), (1, 1), 0).is_none());
        }
        let impossible = Screen {
            origin: (i32::MAX, 0),
            ..left()
        };
        assert!(capture(&impossible, (0, 0), (1, 1)).is_none());
    }

    #[test]
    fn clamps_extreme_coordinates_and_sizes_without_overflow() {
        let screen = Screen {
            origin: (i32::MIN, i32::MIN),
            ..left()
        };
        let saved = capture(&screen, (i32::MAX, i32::MAX), (u32::MAX, 1)).unwrap();
        let bounds = restore(&saved, &left(), (10, 40), (u32::MAX, 200), u32::MAX).unwrap();
        assert_eq!(bounds.inner, (1910, 250));
        assert_eq!(bounds.position, (-1920, 710));
        assert_eq!(bounds.minimum, bounds.inner);
    }
}
