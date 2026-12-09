// SPDX-License-Identifier: MPL-2.0

//! The files helper as the core starts it: a process for each phone whose files are open, the app's own program started
//! in a mode of its own ([`Program`], [`serve`]), bound in memory and ended with the app. A thread hands it what it is
//! asked, so the core never waits on its pipe, and another takes its answers.

use std::io::BufReader;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

pub(super) use ngfxe_app_files::native::disk::To;
pub(super) use ngfxe_app_files::native::wire::{Answer, Ask, Flash, What};
use ngfxe_app_files::native::{helper, wire};
use ngfxe_host::local::Bounds;

/// The most memory a helper may take, bytes: a phone's flash, its files and a batch, many times over.
const MEMORY: usize = 1 << 30;

/// How long a helper may take to say its first word.
const BEGINS: Duration = Duration::from_secs(60);

/// How the files helper is started: the program, and what tells it to be one ([`serve`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// The program.
    pub path: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
    /// How long it may take to say its first word, before it is ended.
    pub begins: Duration,
}

impl Program {
    /// `path` started with `arg`.
    #[must_use]
    pub fn new(path: PathBuf, arg: &str) -> Program {
        Program {
            path,
            args: vec![arg.to_owned()],
            begins: BEGINS,
        }
    }
}

/// Runs this process as a files helper over its standard input and output, until its input ends: the program's whole work
/// when it is started in that mode.
pub fn serve() {
    helper::run(std::io::stdin(), std::io::stdout().lock());
}

/// The way to a helper: what it is asked, and the bytes beside it.
pub(super) type Way = Sender<(Ask, Vec<u8>)>;

/// A files helper running. Dropped, its process is ended.
pub(super) struct Helper {
    child: Child,
    _bounds: Bounds,
    to: Way,
}

impl Helper {
    /// Starts `program`; each answer goes to `say`, and `None` once its process ended.
    ///
    /// # Errors
    /// The host's, in words.
    pub(super) fn start(
        program: &Program,
        say: impl Fn(Option<(Answer, Vec<u8>)>) + Send + 'static,
    ) -> Result<Helper, String> {
        let mut c = Command::new(&program.path);
        c.args(&program.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // no console window of its own (`CREATE_NO_WINDOW`)
            c.creation_flags(0x0800_0000);
        }
        let mut child = c.spawn().map_err(|e| format!("{}: {e}", program.path.display()))?;
        let bounds = Bounds::of(&child, MEMORY);
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("no pipe to it".to_owned());
        };
        let (to, asks) = channel::<(Ask, Vec<u8>)>();
        let asking = std::thread::Builder::new()
            .name("ngfxe-files-ask".to_owned())
            .spawn(move || {
                while let Ok((a, bytes)) = asks.recv() {
                    if wire::write(&mut input, &a, &[&bytes]).is_err() {
                        break;
                    }
                }
            });
        let answers = std::thread::Builder::new()
            .name("ngfxe-files-answer".to_owned())
            .spawn(move || {
                let mut output = BufReader::new(output);
                while let Ok(Some(a)) = wire::read::<Answer>(&mut output) {
                    say(Some(a));
                }
                say(None);
            });
        // dropped here on a failure, its process ended
        let h = Helper {
            child,
            _bounds: bounds,
            to,
        };
        asking.and(answers).map(|_| h).map_err(|e| e.to_string())
    }

    /// The way to it, for the running phone's flash.
    pub(super) fn sender(&self) -> Way {
        self.to.clone()
    }

    /// Asks it.
    pub(super) fn ask(&self, a: Ask) {
        let _ = self.to.send((a, Vec::new()));
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
