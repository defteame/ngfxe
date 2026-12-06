// SPDX-License-Identifier: MPL-2.0

//! The program's updates (`ngfxe-update`'s `shell`): a staged update swapped in before the window (`at_start`), the
//! check at start and once a day, and the page's `update_watch` and `update` commands.

use std::path::Path;

use ngfxe_update::Ask;
use ngfxe_update::shell::{ProgramCopy, Shell};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, WebviewWindow};

/// The release's file for this program: the portable zip.
const ASSET: &str = "ngfxe-windows-x64-portable.zip";

/// Swaps in a staged update (settings in `config`); true when the program should end at once, the updated one started.
pub(crate) fn at_start(config: &Path, portable: bool) -> bool {
    ngfxe_update::shell::at_start(copy(config, portable)).unwrap_or_else(|e| {
        eprintln!("ngfxe-desktop: {e}");
        false
    })
}

/// The updater while the program runs (settings in `config`).
pub(crate) fn start(config: &Path, portable: bool) -> Shell {
    Shell::start(copy(config, portable))
}

/// This copy: its release file, its settings in `config`, whether it is portable (the marker beside it, which an update
/// never replaces).
fn copy(config: &Path, portable: bool) -> ProgramCopy<'_> {
    ProgramCopy {
        asset: ASSET,
        config,
        portable,
    }
}

/// At the program's end: starts the updated program where a restart asked for it.
pub(crate) fn at_end(shell: &Shell) {
    if let Err(e) = shell.relaunch() {
        eprintln!("ngfxe-desktop: {e}");
    }
}

/// The update's state for the page; each change is sent on its channel.
#[tauri::command]
pub(crate) fn update_watch(state: State<'_, Shell>, channel: Channel<InvokeResponseBody>) -> serde_json::Value {
    state.watch(Box::new(move |json| {
        let _ = channel.send(InvokeResponseBody::Json(json));
    }))
}

/// The page's request (`ngfxe_update::Ask`); a restart closes the window first.
#[tauri::command]
pub(crate) fn update(window: WebviewWindow, state: State<'_, Shell>, ask: Ask) -> Result<serde_json::Value, String> {
    let (status, close) = state.ask(ask)?;
    if close {
        let _ = window.destroy();
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_firmware_studios_update_commands_are_the_same_code() {
        let (path, text) = crate::tests::studio("update.rs");
        assert_eq!(
            crate::tests::code_of(&text, "#[tauri::command]", false),
            crate::tests::code_of(include_str!("update.rs"), "#[tauri::command]", false),
            "{}",
            path.display()
        );
    }
}
