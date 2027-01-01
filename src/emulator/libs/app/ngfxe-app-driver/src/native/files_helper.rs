// SPDX-License-Identifier: MPL-2.0

//! The files helper as the core starts it: a process for each phone whose files are open, ended with the app. How it is
//! started is the host's ([`Starter`]): the desktop app's is its own program in a mode of its own ([`Program`],
//! [`serve`]), bound in memory. A thread hands it what it is asked, so the core never waits on its pipe, and another
//! takes its answers.

use std::io::{BufReader, Read, Write};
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

/// How a host starts a files helper.
pub trait Starter: Send + Sync + 'static {
    /// Starts one, and never waits for what it says: the core's thread asks.
    ///
    /// # Errors
    /// The host's, in words.
    fn start(&self) -> Result<Started, String>;

    /// How long it may take to say its first word, before it is ended.
    fn begins(&self) -> Duration {
        BEGINS
    }
}

/// A files helper started: it serves ([`serve_over`]) what it reads from one pipe and answers into another.
pub struct Started {
    /// What it is asked.
    pub asks: Box<dyn Write + Send>,
    /// What it answers.
    pub answers: Box<dyn Read + Send>,
    /// What runs it: dropped, it is ended.
    pub process: Box<dyn Send>,
}

/// The files helper as a process of a program: the program, and what tells it to be one ([`serve`]).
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

impl Starter for Program {
    fn start(&self) -> Result<Started, String> {
        let mut c = Command::new(&self.path);
        c.args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // no console window of its own (`CREATE_NO_WINDOW`)
            c.creation_flags(0x0800_0000);
        }
        let mut child = c.spawn().map_err(|e| format!("{}: {e}", self.path.display()))?;
        let bounds = Bounds::of(&child, MEMORY);
        let (asks, answers) = (child.stdin.take(), child.stdout.take());
        let process = Process { child, _bounds: bounds };
        let (Some(asks), Some(answers)) = (asks, answers) else {
            return Err("no pipe to it".to_owned());
        };
        Ok(Started {
            asks: Box::new(asks),
            answers: Box::new(answers),
            process: Box::new(process),
        })
    }

    fn begins(&self) -> Duration {
        self.begins
    }
}

/// A program running as a files helper.
struct Process {
    child: Child,
    _bounds: Bounds,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs this process as a files helper over its standard input and output, until its input ends: the program's whole work
/// when it is started in that mode.
pub fn serve() {
    serve_over(std::io::stdin(), std::io::stdout().lock());
}

/// Serves as a files helper: what `asks` holds, answered into `answers`, until `asks` ends.
pub fn serve_over(asks: impl Read + Send + 'static, answers: impl Write) {
    helper::run(asks, answers);
}

/// [`serve_over`] for a process that nothing bounds from outside, as where the system starts it and not the app: it first
/// bounds itself ([`ngfxe_host::local::bound_self`]). Nothing else may run in it.
pub fn serve_bound(asks: impl Read + Send + 'static, answers: impl Write) {
    ngfxe_host::local::bound_self(MEMORY);
    serve_over(asks, answers);
}

/// The way to a helper: what it is asked, and the bytes beside it.
pub(super) type Way = Sender<(Ask, Vec<u8>)>;

/// A files helper running. Dropped, its process is ended.
pub(super) struct Helper {
    to: Way,
    _process: Box<dyn Send>,
}

impl Helper {
    /// Starts one by `starter`; each answer goes to `say`, and `None` once its process ended.
    ///
    /// # Errors
    /// The host's, in words.
    pub(super) fn start(
        starter: &dyn Starter,
        say: impl Fn(Option<(Answer, Vec<u8>)>) + Send + 'static,
    ) -> Result<Helper, String> {
        let Started {
            asks: mut input,
            answers: output,
            process,
        } = starter.start()?;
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
        let h = Helper { to, _process: process };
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
