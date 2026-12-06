// SPDX-License-Identifier: MPL-2.0

//! The foreground window's program and title, for the test host only (feature `test-host`): read when the main window
//! loses the focus (`crate::test_host`), so a scene whose menu closed can say what took it. Windows only.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the Win32 calls that read the foreground window's program and title

/// The foreground window's program (its image's file name) and its title; empty where either cannot be read.
#[cfg(windows)]
pub(crate) fn foreground() -> (String, String) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    use windows::core::PWSTR;
    // SAFETY: GetForegroundWindow takes nothing and returns a handle (null where no window is in front) that needs no
    // release.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return (String::new(), String::new());
    }
    let mut text = [0_u16; 256];
    // SAFETY: the handle is the one just returned (a window gone since gives an empty title); the buffer is this
    // frame's own, its length passed with it.
    let n = unsafe { GetWindowTextW(hwnd, &mut text) };
    let title = String::from_utf16_lossy(text.get(..usize::try_from(n).unwrap_or(0)).unwrap_or(&[]));
    let mut pid = 0_u32;
    // SAFETY: the handle as above; the out-parameter is this frame's own `u32`.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    let mut program = String::new();
    // SAFETY: OpenProcess reads none of our memory; the handle it returns is closed below, once.
    if let Ok(process) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        let mut name = [0_u16; 1024];
        let mut len = u32::try_from(name.len()).unwrap_or(0);
        // SAFETY: the process handle is the one just opened; the buffer and its length are this frame's own, the
        // length in and out as the call asks.
        if unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &raw mut len) }
            .is_ok()
        {
            let full = String::from_utf16_lossy(name.get(..usize::try_from(len).unwrap_or(0)).unwrap_or(&[]));
            program = full.rsplit(['\\', '/']).next().unwrap_or(&full).to_owned();
        }
        // SAFETY: the handle is the one OpenProcess returned, closed this once.
        let _ = unsafe { CloseHandle(process) };
    }
    (program, title)
}

/// No foreground to read off Windows.
#[cfg(not(windows))]
pub(crate) fn foreground() -> (String, String) {
    (String::new(), String::new())
}
