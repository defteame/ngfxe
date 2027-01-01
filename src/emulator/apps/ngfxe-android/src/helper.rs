// SPDX-License-Identifier: MPL-2.0

//! The files helpers of this host. An app starts no programs of its own on Android, but the system gives it more
//! processes: the shell hands one the far ends of two pipes, and it serves there as the desktop app's helper does
//! ([`ngfxe_app_driver::native::files_helper::serve_bound`]). A flash that breaks the reader ends that process, never the app.

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use ngfxe_app_driver::native::files_helper::{Started, Starter};

use crate::Shell;

/// The helpers of the process, by their numbers.
pub(crate) struct Helpers {
    shell: Arc<dyn Shell>,
    last: AtomicI32,
}

impl Helpers {
    pub(crate) fn new(shell: Arc<dyn Shell>) -> Helpers {
        Helpers {
            shell,
            last: AtomicI32::new(0),
        }
    }
}

impl Starter for Helpers {
    fn start(&self) -> Result<Started, String> {
        let pipe = || std::io::pipe().map_err(|e| e.to_string());
        let ((asked, asks), (answers, answered)) = (pipe()?, pipe()?);
        let number = self.last.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        self.shell.help(number, asked, answered)?;
        Ok(Started {
            asks: Box::new(asks),
            answers: Box::new(answers),
            process: Box::new(Runs {
                shell: Arc::clone(&self.shell),
                number,
            }),
        })
    }
}

/// A helper that runs, or is about to.
struct Runs {
    shell: Arc<dyn Shell>,
    number: i32,
}

impl Drop for Runs {
    fn drop(&mut self) {
        self.shell.help_over(self.number);
    }
}
