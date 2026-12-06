// SPDX-License-Identifier: MPL-2.0

//! What a desktop program's shell does with its update, whichever program it is (the two shells' IPC commands are a
//! few lines over this):
//!
//! - at its start, before its window ([`at_start`]): a staged update put off at the last run swapped in, the new
//!   program started in this one's place (the shell then ends at once), the old files tidied;
//! - while it runs ([`Shell`]): the update started for the program at its executable's place, its settings in the
//!   program's configuration folder; the page's watch (each change told as JSON: [`Shell::watch`]); what the page asks
//!   ([`Shell::ask`]: at a restart, the shell closes its window as at its end); at the end, the new program started
//!   ([`Shell::relaunch`]).
//!
//! A copy updates itself in one click where it is portable: its folder holds the portable copy's marker, which an
//! update never replaces (`ngfxe_host::portable` decides where the program keeps its data).

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use ngfxe_host::portable;

use crate::net::Api;
use crate::swap::Relaunch;
use crate::{Ask, Done, Install, Program, Start, Timing, Updater};

/// A copy of a program as its shell knows it: its release's file, its settings' folder, whether it is portable (the
/// portable copy's marker, `ngfxe_host::portable::MARKER`, beside it; an update never replaces it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgramCopy<'a> {
    /// Its release's file (`ngfxe-windows-x64-portable.zip`).
    pub asset: &'a str,
    /// Its settings' folder (where `update.json` is kept).
    pub config: &'a Path,
    /// A portable copy (its marker beside it): it may update itself.
    pub portable: bool,
}

/// This program and where it is (`copy`); none when the system does not say where its executable is.
#[must_use]
pub fn here(copy: ProgramCopy<'_>) -> Option<(Program, Install)> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let name = exe.file_name()?.to_string_lossy().into_owned();
    Some((
        Program {
            asset: copy.asset.to_owned(),
            exe: name,
        },
        Install {
            dir,
            config: copy.config.to_path_buf(),
            portable: copy.portable,
            keep: vec![portable::MARKER.to_owned()],
        },
    ))
}

/// The start's part for the program `copy`: whether the program ends at once, the updated one started in
/// its place. A start of the updated program that fails is `Err` and the program runs on (the new files are in place:
/// its next start runs them).
///
/// # Errors
/// The system's refusal to start the updated program.
pub fn at_start(copy: ProgramCopy<'_>) -> Result<bool, String> {
    let Some((program, install)) = here(copy) else {
        return Ok(false);
    };
    match crate::swap_staged(&program, &install, crate::release_version().as_ref()) {
        Start::Run => Ok(false),
        Start::Relaunch(r) => r
            .spawn()
            .map(|()| true)
            .map_err(|e| format!("the updated program did not start: {e}")),
    }
}

/// Where the page watches: told each change, as JSON.
type Sink = Box<dyn Fn(String) + Send + Sync>;

/// The update while the program runs.
pub struct Shell {
    updater: Option<Updater>,
    sink: Arc<Mutex<Option<Sink>>>,
    relaunch: Mutex<Option<Relaunch>>,
}

impl Shell {
    /// The update of the program `copy`, its checks begun (GitHub's, or the environment's test server:
    /// [`Api::from_env`]).
    #[must_use]
    pub fn start(copy: ProgramCopy<'_>) -> Shell {
        let sink: Arc<Mutex<Option<Sink>>> = Arc::new(Mutex::new(None));
        let s = Arc::clone(&sink);
        let updater = here(copy).map(|(program, install)| {
            Updater::start(
                program,
                install,
                crate::release_version(),
                Api::from_env(),
                Timing::default(),
                Box::new(move |status| {
                    if let Some(tell) = s.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
                        && let Ok(json) = serde_json::to_string(status)
                    {
                        tell(json);
                    }
                }),
            )
        });
        Shell {
            updater,
            sink,
            relaunch: Mutex::new(None),
        }
    }

    /// The page watches at `sink` (each change told there, a page's watch before it replaced): the state now.
    pub fn watch(&self, sink: Sink) -> serde_json::Value {
        *self.sink.lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
        self.updater
            .as_ref()
            .and_then(|u| serde_json::to_value(u.status()).ok())
            .unwrap_or(serde_json::Value::Null)
    }

    /// What the page asks: the state after it, and whether the shell closes its window now (a restart's swap done, the
    /// updated program to start at the end: [`Shell::relaunch`]).
    ///
    /// # Errors
    /// Why it could not be (`Updater::act`).
    pub fn ask(&self, ask: Ask) -> Result<(serde_json::Value, bool), String> {
        let u = self.updater.as_ref().ok_or("this program cannot say where it is")?;
        let close = match u.act(ask)? {
            Done::Status(_) => false,
            Done::Relaunch(r) => {
                *self.relaunch.lock().unwrap_or_else(PoisonError::into_inner) = Some(r);
                true
            }
        };
        let state = serde_json::to_value(u.status()).map_err(|e| e.to_string())?;
        Ok((state, close))
    }

    /// At the program's end: the updated program started, where a restart asked for it.
    ///
    /// # Errors
    /// The system's refusal (the new files are in place: the next start runs them).
    pub fn relaunch(&self) -> Result<(), String> {
        match self.relaunch.lock().unwrap_or_else(PoisonError::into_inner).take() {
            Some(r) => r.spawn().map_err(|e| format!("the updated program did not start: {e}")),
            None => Ok(()),
        }
    }
}
