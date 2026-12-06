// SPDX-License-Identifier: MPL-2.0

//! `ngfxe` in a new process, for trials whose claims are about processes (the boot guard's two runs, a restore in a new
//! process, a host-link phone beside the PC that drives it).
//!
//! The trial binary is its own `ngfxe`: with [`CLI_VAR`] set, its `main` hands the arguments to `ngfxe_cli::main_with`
//! before registering any trial ([`serve`]).
//!
//! A long-lived child (a phone on a link) is held: it exits when its stdin, a pipe the parent holds, closes, so no
//! phone outlives its parent, even a killed one. Only `ngfxe run`, which starts no copy of the program,
//! is held: a copy would inherit [`CLI_VAR`] and, with a stdin of its own (the scenario runner's jobs), exit at once.
//!
//! Streams come back as the checkers read them: each byte one character, every line ending `\n` (`\r\n` and a lone
//! `\r` read as `\n`).

#![allow(clippy::exit)]

use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

// a run's streams decoded as the scenario runner decodes them
use ngfxe_scenarios::job::decode;

/// `NGFXE_TRIAL_AS_NGFXE`: when set, the trial binary runs as `ngfxe` ([`serve`]); the value `held` also makes it exit
/// when its parent's end of stdin closes. Unset: the binary runs its trials.
pub const CLI_VAR: &str = "NGFXE_TRIAL_AS_NGFXE";

/// [`CLI_VAR`]'s value for a held child.
pub(crate) const HELD: &str = "held";

/// Call first in the trial binary's `main`: when started as `ngfxe` ([`CLI_VAR`]), runs the command line and exits
/// with its code. A held child also exits, with code 3, when its stdin closes.
#[allow(
    clippy::disallowed_methods,
    reason = "a held child watches its stdin: the parent's end of it closing means the parent has gone"
)]
pub fn serve() {
    let Some(how) = std::env::var_os(CLI_VAR) else {
        return;
    };
    if how == HELD {
        std::thread::spawn(|| {
            let mut b = [0u8; 64];
            loop {
                match std::io::stdin().read(&mut b) {
                    Ok(0) | Err(_) => std::process::exit(3),
                    Ok(_) => {}
                }
            }
        });
    }
    let args: Vec<std::ffi::OsString> = std::iter::once(std::ffi::OsString::from("ngfxe"))
        .chain(std::env::args_os().skip(1))
        .collect();
    let mut con = ngfxe_host::console::Console::process();
    let code = ngfxe_cli::main_with(args, &mut con);
    drop(con);
    std::process::exit(i32::from(code));
}

/// A finished child: its exit code (-1 when it had none) and its streams as text.
#[derive(Clone, Debug, Default)]
pub struct Ran {
    /// The exit code.
    pub code: i32,
    /// stdout.
    pub out: String,
    /// stderr.
    pub err: String,
}

/// `ngfxe ARGS…` in a new process (this binary, [`CLI_VAR`] set), in `cwd` when given; its exit code and streams.
///
/// # Errors
/// The process cannot be started.
pub fn ngfxe(args: &[String], cwd: Option<&Path>) -> Result<Ran, String> {
    let exe = std::env::current_exe().map_err(|e| format!("this trial binary: {e}"))?;
    let mut c = Command::new(&exe);
    c.args(args).env(CLI_VAR, "1").stdin(Stdio::null());
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    let o = c.output().map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    Ok(Ran {
        code: o.status.code().unwrap_or(-1),
        out: decode(&o.stdout),
        err: decode(&o.stderr),
    })
}
