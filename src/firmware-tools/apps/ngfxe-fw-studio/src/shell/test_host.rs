// SPDX-License-Identifier: MPL-2.0

//! The desktop test's host (feature `test-host`, in no package): what a person does outside the page, played by the
//! desktop test (`src/firmware-tools/apps/ngfxe-fw-studio-ui/test/studio-desktop-e2e.mjs`) through the page, as
//! `ngfxe-desktop`'s `test_host` does.
//!
//! - Dialogs are answered from a [`Script`]: the test queues each answer (the paths to pick, or where to save) before
//!   it clicks what asks for one. A dialog with no answer queued is closed, never shown (it would hold the test). Each
//!   dialog's title and offer is kept for the test to read.
//! - A drop on the window is played as Tauri's comes: its paths go to the core as the protocol's `drop`.
//! - Quitting is the program's exit, which the test cannot click.
//! - A link to the web is noted, not opened (`super::outside`).
//! - The window reports what it shows (`super::look`) and its minimum size, as the desktop app's test host does.
//!
//! The IPC command `test_host` takes `{ answer?: [[path…]…], drop?: [path…], quit?: true }` and answers `{ asked:
//! [{ title, offered }…], outside: [url…], window: { title, theme, choice, dark, kept, size, least } }`: what the
//! dialogs asked and the links noted since the last call, and what the window shows.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};
use tauri::{AppHandle, Manager as _, State};

use ngfxe_fw_studio::native::core_thread::Dialogs;

use super::Shell;

/// The dialogs' script.
#[derive(Default)]
pub(crate) struct Script {
    /// The answers queued, the next first.
    answers: Mutex<VecDeque<Vec<PathBuf>>>,
    /// What was asked since the test last read it: each dialog's title and what it offered.
    asked: Mutex<Vec<Value>>,
    /// The links the browser would have opened since the test last read them.
    outside: Mutex<Vec<String>>,
}

impl Script {
    /// A page on the web a link led to, noted (`super::outside`).
    pub(crate) fn outside(&self, url: &tauri::Url) {
        self.outside
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_string());
    }

    fn next(&self, title: &str, offered: Option<&str>) -> Vec<PathBuf> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(json!({ "title": title, "offered": offered }));
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_default()
    }
}

impl Dialogs for Script {
    fn pick_files(&self, title: &str) -> Vec<PathBuf> {
        self.next(title, None)
    }

    fn save_file(&self, title: &str, suggested: &str) -> Option<PathBuf> {
        self.next(title, Some(suggested)).into_iter().next()
    }
}

/// A JSON array of paths.
fn paths(v: &Value) -> Result<Vec<PathBuf>, String> {
    v.as_array()
        .ok_or("a list of paths")?
        .iter()
        .map(|p| {
            p.as_str()
                .map(PathBuf::from)
                .ok_or_else(|| "a path is a string".to_owned())
        })
        .collect()
}

/// The test's request: answers queued, a drop played; returns what was asked since the last call.
#[tauri::command]
pub(crate) fn test_host(app: AppHandle, state: State<'_, Shell>, request: Value) -> Result<Value, String> {
    let script = &state.script;
    if let Some(answers) = request.get("answer") {
        let queued = answers
            .as_array()
            .ok_or("answer: a list of answers")?
            .iter()
            .map(paths)
            .collect::<Result<Vec<_>, _>>()?;
        script
            .answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(queued);
    }
    if let Some(d) = request.get("drop") {
        state.dropped(&paths(d)?);
    }
    if request.get("quit").and_then(Value::as_bool) == Some(true) {
        app.exit(0);
    }
    let asked = std::mem::take(&mut *script.asked.lock().unwrap_or_else(PoisonError::into_inner));
    let outside = std::mem::take(&mut *script.outside.lock().unwrap_or_else(PoisonError::into_inner));
    let window = app.get_webview_window("main").map(|w| {
        let mut facts = state.look.facts(&w);
        facts["least"] = json!(super::MIN_SIZE);
        facts
    });
    Ok(json!({ "asked": asked, "outside": outside, "window": window }))
}
