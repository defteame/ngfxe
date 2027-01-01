// SPDX-License-Identifier: MPL-2.0

//! The Android app's library: the core compiled natively, in the process of the app, for the page the app shows
//! (`docs/architecture/apps.md#the-android-app`).
//!
//! The core is the desktop app's (`ngfxe-app-driver`'s `native` layer); the page is the web app's, in the system's web
//! view.
//!
//! - [`Program`]: the process's one core, for one page at a time; what the page posts goes in, what the core says goes
//!   to the shell ([`Shell`]). It knows nothing of Java.
//! - [`Pickers`]: the core's file dialogs, as questions to the shell.
//! - [`Cameras`]: the device's cameras, their pictures set upright, and the app's right to them and to the microphone.
//! - [`Pictures`]: the one place for a picture on its way to the page.
//! - `helper`: what reads a phone's files, in a process of its own that the shell starts.
//! - `java`: the shell's class `com.ngfxe.Core`, the methods Java calls and those this library calls.
//!
//! The core belongs to the process, neither to the page nor to the window: Android ends pages and windows on their own.
//! A new page gets a new core, which goes on from the moment the earlier one was left in
//! (`ngfxe_app_driver::native::Options::resume`).

mod cameras;
mod dialogs;
mod helper;
mod java;
mod pictures;
mod program;

pub use cameras::{Cameras, Sensors, Yuv};
pub use dialogs::Pickers;
pub use pictures::Pictures;
pub use program::{Program, Shell, Start};
