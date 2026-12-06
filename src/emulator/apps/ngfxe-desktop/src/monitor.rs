// SPDX-License-Identifier: MPL-2.0

//! The raw DPI of the window's monitor, for the phone's real size: pixels per inch from the monitor's own size, not
//! the person's scaling ([`raw_dpi`]). Windows only (`GetDpiForMonitor`'s `MDT_RAW_DPI`); elsewhere, or where unknown,
//! the page measures the screen with a card.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the two Win32 calls that ask the monitor's raw DPI

use tauri::WebviewWindow;

/// The raw DPI of the window's monitor, the mean of its two axes; none where unknown.
#[cfg(windows)]
pub(crate) fn raw_dpi(window: &WebviewWindow) -> Option<f64> {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_RAW_DPI};
    let hwnd = window.hwnd().ok()?;
    // SAFETY: MonitorFromWindow reads nothing through the handle it is given (a window gone gives the nearest monitor
    // or none), and the monitor handle it returns needs no release.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_invalid() {
        return None;
    }
    let (mut x, mut y) = (0_u32, 0_u32);
    // SAFETY: the monitor handle is the one just returned; the two out-parameters are this frame's own `u32`s.
    unsafe { GetDpiForMonitor(monitor, MDT_RAW_DPI, &raw mut x, &raw mut y) }.ok()?;
    // a monitor that reports no size (a projector, a remote session) gives no usable value
    let sane = |d: u32| (40..2000).contains(&d);
    (sane(x) && sane(y)).then(|| (f64::from(x) + f64::from(y)) / 2.0)
}

/// None: only Windows is asked.
#[cfg(not(windows))]
pub(crate) fn raw_dpi(_window: &WebviewWindow) -> Option<f64> {
    None
}
