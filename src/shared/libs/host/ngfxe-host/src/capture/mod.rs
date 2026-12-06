// SPDX-License-Identifier: MPL-2.0

//! The host's live camera: the capture devices listed, opened and read on demand, for a frontend to push into its
//! session (`Command::CameraFrame`). The `capture` feature; native only (the web's are the browser's `getUserMedia`).
//!
//! | | Windows | Linux, macOS |
//! |---|---|---|
//! | camera | DirectShow (`dshow`, its thread and handle `handle`): every capture device, USB cameras and DirectShow's virtual ones (OBS Virtual Camera) | none: listed empty |
//!
//! The live microphone is the desktop core's (`ngfxe-app-driver`'s `native::mic`, over `cpal`): the headless rule keeps
//! audio-device crates at the app libraries and above, and this crate is below them.
//!
//! Why not Media Foundation (`nokhwa`) on Windows: measured on Windows 11 (2026-09-25), `nokhwa` 0.10.11, whose
//! Windows backend is Media Foundation, listed no camera where DirectShow listed five, among them OBS Virtual Camera
//! (OBS 31.1.2 registers a DirectShow source filter, not a Media Foundation virtual camera). DirectShow also reaches
//! every USB camera (through the kernel-streaming proxy). On Linux and macOS `nokhwa` would be the backend (V4L2,
//! AVFoundation), but its V4L2 bindings run `bindgen` (libclang) at build time, which the Linux build image lacks, so
//! the live camera is Windows-only.
//!
//! Every live medium is personal data: nothing here writes one anywhere.

#[cfg(windows)]
mod dshow;
#[cfg(windows)]
mod handle;
pub mod pixels;

/// A camera the host has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraInfo {
    /// Its name, as the host lists it (what [`Camera::open`] takes).
    pub name: String,
    /// The host API that lists and opens it.
    pub backend: &'static str,
}

/// A frame taken: RGB888, row-major, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Pixels per row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// `width × height × 3` bytes.
    pub rgb: Vec<u8>,
    /// Counts the frames the camera handed out.
    pub seq: u64,
}

/// The host's cameras.
///
/// # Errors
/// The host API's refusal to list them.
pub fn cameras() -> Result<Vec<CameraInfo>, String> {
    #[cfg(windows)]
    {
        dshow::cameras()
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

/// An open camera: it runs until dropped, and takes a frame when asked ([`Camera::request`], at most 15 a second),
/// shrunk by a whole factor while it still covers what [`Camera::open`] was asked for.
pub struct Camera {
    #[cfg(windows)]
    inner: handle::DshowCamera,
}

impl Camera {
    /// Opens the camera the host lists as `name`, its format chosen to cover `want` (the phone's sensor).
    ///
    /// # Errors
    /// No such camera, or it does not open, connect or start (busy, refused, a format this build does not read).
    pub fn open(name: &str, want: (u32, u32)) -> Result<Camera, String> {
        #[cfg(windows)]
        {
            handle::open(name, want).map(|inner| Camera { inner })
        }
        #[cfg(not(windows))]
        {
            let _ = want;
            Err(format!(
                "{name}: no live camera on this platform (DirectShow is Windows-only)"
            ))
        }
    }

    /// Asks for a frame.
    pub fn request(&self) {
        #[cfg(windows)]
        self.inner.request();
    }

    /// The newest frame taken since the last call.
    #[must_use]
    pub fn take(&self) -> Option<Frame> {
        #[cfg(windows)]
        {
            self.inner.take()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Why the camera stopped giving frames, once it did.
    #[must_use]
    pub fn failed(&self) -> Option<String> {
        #[cfg(windows)]
        {
            self.inner.failed()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// The start's steps, in order, and how long each took.
    #[must_use]
    pub fn start_steps(&self) -> &[(&'static str, std::time::Duration)] {
        #[cfg(windows)]
        {
            self.inner.start_steps()
        }
        #[cfg(not(windows))]
        {
            &[]
        }
    }

    /// A description of the device and its format.
    #[must_use]
    pub fn description(&self) -> &str {
        #[cfg(windows)]
        {
            self.inner.description()
        }
        #[cfg(not(windows))]
        {
            ""
        }
    }
}
