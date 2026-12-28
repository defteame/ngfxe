// SPDX-License-Identifier: MPL-2.0

//! A program run on a Windows desktop of its own, for a check that drives a window and must not put it on the screen of
//! the person at the computer.

use std::path::Path;
use std::process::Command;

/// A command that runs `program` on a Windows desktop of its own (`tools/browser/own-desktop.ps1` of the repository
/// `root`): no window of what it starts is on the person's screen or takes their input, and all of it ends with the
/// command. Its arguments, input, output and exit code are the program's.
#[must_use]
pub fn command(root: &Path, program: &str) -> Command {
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(root.join("tools/browser/own-desktop.ps1"))
        .arg(program);
    c
}
