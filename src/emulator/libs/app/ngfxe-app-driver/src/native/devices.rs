// SPDX-License-Identifier: MPL-2.0

//! The host's cameras as the core uses them, and whether the system lets the app use them and its microphones
//! ([`Devices`]). The desktop app's are the computer's own ([`Computer`]: `ngfxe_host::capture`); a host whose system
//! gives cameras another way, or asks the person before it does, brings its own ([`super::Options::devices`]).
//!
//! A camera is opened as the phone's camera is, and dropped as the phone is done with it, closes or goes out of sight:
//! what this layer holds is what the system shows a light for.

pub use ngfxe_app_proto::protocol::LiveDevice;
pub use ngfxe_host::capture::{Frame, pixels};

/// The host's cameras, and the system's word on them and on the microphones.
pub trait Devices: Send + Sync + 'static {
    /// The cameras by name, the one to use unless the person says otherwise first.
    ///
    /// # Errors
    /// Why there is no list.
    fn cameras(&self) -> Result<Vec<String>, String>;

    /// The microphones by name, the system's default first; each opens by it ([`super::mic::Microphone::open`]).
    ///
    /// # Errors
    /// Why there is no list.
    fn microphones(&self) -> Result<Vec<String>, String> {
        super::mic::microphones().map(|v| v.into_iter().map(|m| m.name).collect())
    }

    /// Opens the camera of that name, its pictures no smaller than `want` where it has such. It may still be starting
    /// when this returns: one that cannot says so then ([`Camera::failed`]).
    ///
    /// # Errors
    /// Why not, in the person's words.
    fn open(&self, name: &str, want: (u32, u32)) -> Result<Box<dyn Camera>, String>;

    /// Whether the system lets the app use `device` now, with no question to the person.
    fn allowed(&self, _device: LiveDevice) -> bool {
        true
    }

    /// Has the system ask the person for `device`, and waits for the answer: called on a thread of its own, and only
    /// where [`Devices::allowed`] says no.
    fn ask(&self, _device: LiveDevice) -> bool {
        true
    }
}

/// A camera open. Dropped, it is closed.
pub trait Camera: Send {
    /// Asks for a frame.
    fn request(&self);
    /// The newest frame taken since the last call.
    fn take(&self) -> Option<Frame>;
    /// Why it gives no frames, once it does not.
    fn failed(&self) -> Option<String>;
}

/// The computer's own cameras; its system asks for nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Computer;

impl Devices for Computer {
    fn cameras(&self) -> Result<Vec<String>, String> {
        ngfxe_host::capture::cameras().map(|v| v.into_iter().map(|c| c.name).collect())
    }

    fn open(&self, name: &str, want: (u32, u32)) -> Result<Box<dyn Camera>, String> {
        ngfxe_host::capture::Camera::open(name, want).map(|c| Box::new(c) as Box<dyn Camera>)
    }
}

impl Camera for ngfxe_host::capture::Camera {
    fn request(&self) {
        ngfxe_host::capture::Camera::request(self);
    }

    fn take(&self) -> Option<Frame> {
        ngfxe_host::capture::Camera::take(self)
    }

    fn failed(&self) -> Option<String> {
        ngfxe_host::capture::Camera::failed(self)
    }
}
