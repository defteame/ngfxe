// SPDX-License-Identifier: MPL-2.0

//! The window of the copy that holds a data folder, marked by that copy and found by a second start
//! ([`super`]). The mark is a window property (`NAME`) holding the folder's mark, so no other window of this or
//! another program is taken for it. Windows only: elsewhere no window is marked and none found.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the Win32 calls that mark a window, find it and bring it to the front

use tauri::WebviewWindow;

use super::First;

#[cfg(windows)]
pub(super) use win32::{find, front, mark};

#[cfg(windows)]
mod win32 {
    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetLastActivePopup, GetPropW, IsIconic, SMTO_ABORTIFHUNG, SW_RESTORE, SendMessageTimeoutW,
        SetForegroundWindow, SetPropW, ShowWindowAsync, WM_NULL,
    };
    use windows::core::{PCWSTR, w};

    use super::{First, WebviewWindow};

    /// The property's name.
    const NAME: PCWSTR = w!("ngfxe.data-folder");
    /// How long a window may take to answer, milliseconds.
    const ANSWER_MS: u32 = 1000;
    /// The most windows looked at: the list is the system's and can change under the walk.
    const MOST: usize = 10_000;

    /// Marks the window with `mark`. The system drops the property with the window.
    pub(in crate::one_copy) fn mark(w: &WebviewWindow, mark: usize) {
        let Ok(hwnd) = w.hwnd() else { return };
        // SAFETY: the handle is this program's own window, alive while `w` is; the name is a constant string; the value
        // is a number no one follows as a pointer.
        let _ = unsafe { SetPropW(hwnd, NAME, Some(HANDLE(std::ptr::without_provenance_mut(mark)))) };
    }

    /// The window marked with `mark`.
    pub(in crate::one_copy) fn find(mark: usize) -> First<HWND> {
        let mut after = None;
        for _ in 0..MOST {
            // SAFETY: only reads the system's list of top-level windows; the null strings ask for any class and title.
            let next = unsafe { FindWindowExW(None, after, PCWSTR::null(), PCWSTR::null()) };
            let Ok(hwnd) = next else { break };
            // SAFETY: a handle just returned (a window gone since has no property); the name is a constant string.
            if unsafe { GetPropW(hwnd, NAME) }.0.addr() == mark {
                return if answers(hwnd) {
                    First::Window(hwnd)
                } else {
                    First::Silent
                };
            }
            after = Some(hwnd);
        }
        First::NoWindow
    }

    /// Whether the window's program handles its messages: it answers an empty one in time.
    fn answers(hwnd: HWND) -> bool {
        // SAFETY: WM_NULL carries nothing and does nothing; the call ends after ANSWER_MS whatever the other program
        // does, and no result is asked for.
        let r = unsafe { SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, ANSWER_MS, None) };
        r.0 != 0
    }

    /// Brings the window, or the dialog open over it, to the front, restored where it was minimised.
    pub(in crate::one_copy) fn front(hwnd: &HWND) {
        // SAFETY: these calls take a window's handle and nothing else, and do nothing for one that has gone. The
        // restore is posted, so a window that has stopped answering holds nothing up.
        unsafe {
            if IsIconic(*hwnd).as_bool() {
                let _ = ShowWindowAsync(*hwnd, SW_RESTORE);
            }
        }
        // the restore is through before the window is asked to the front
        answers(*hwnd);
        // SAFETY: as above.
        unsafe {
            let _ = SetForegroundWindow(GetLastActivePopup(*hwnd));
        }
    }
}

/// No window is marked off Windows.
#[cfg(not(windows))]
pub(super) fn mark(_w: &WebviewWindow, _mark: usize) {}

/// None is found.
#[cfg(not(windows))]
pub(super) fn find(_mark: usize) -> First<()> {
    First::NoWindow
}

/// Nothing to bring to the front.
#[cfg(not(windows))]
pub(super) fn front(_w: &()) {}
