// SPDX-License-Identifier: MPL-2.0

//! Which settings of this phone were others when a snapshot was taken that its options refuse ([`TakenBy::Settings`]).
//! The snapshot holds a hash of the options alone ([`crate::identity`]), so what the apps let a person choose is tried,
//! one setting and then two, until a phone made so is the snapshot's ([`taken`]). Three of them, or a SIM card with
//! another PIN, stay unnamed.
//!
//! [`TakenBy::Settings`]: ngfxe_emu_spec::TakenBy::Settings

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_assembly::Assembled;
use ngfxe_emu_proto::options::{LIVE, SessionOptions};
use ngfxe_emu_spec::{Setting, Settings};
use ngfxe_emu_state::d4sn;

use crate::made_before::taken;

/// A setting as it may have been.
#[derive(Clone, Copy, Debug)]
enum Then {
    /// The operator network the other way.
    Network,
    /// This `--sim`.
    Sim(&'static str),
    /// This `--battery`, percent.
    Battery(Option<u8>),
    /// This `--camera`.
    Camera(Option<&'static str>),
}

impl Then {
    fn setting(self) -> Setting {
        match self {
            Then::Network => Setting::Network,
            Then::Sim(_) => Setting::Sim,
            Then::Battery(_) => Setting::Battery,
            Then::Camera(_) => Setting::Camera,
        }
    }

    /// The options `o` with it.
    fn on(self, o: &SessionOptions) -> SessionOptions {
        let mut o = o.clone();
        match self {
            Then::Network => o.net.cell.on = !o.net.cell.on,
            Then::Sim(spec) => o.sim.spec = String::from(spec),
            Then::Battery(percent) => o.battery.cell = percent.map(|p| p.to_string()),
            Then::Camera(scene) => o.camera.scene = scene.map(String::from),
        }
        o
    }
}

/// The settings that were others when the snapshot `file` was taken on this phone, the machine `a` made by the options
/// `o`; none of them where they stay unnamed. `None` for a snapshot of these very options, of another phone, of another
/// start of its flash, and for bytes that are no snapshot.
#[must_use]
pub(crate) fn settings_then(o: &SessionOptions, a: &Assembled, file: &[u8]) -> Option<Settings> {
    let its = d4sn::read_header(file, "").ok()?.id;
    let ours = d4sn::SnapId {
        options: its.options,
        ..a.id
    };
    if its != ours || its == a.id {
        return None;
    }
    let few: Vec<Then> = [
        Then::Network,
        Then::Sim("full"),
        Then::Sim("none"),
        Then::Camera(None),
        Then::Camera(Some("none")),
        Then::Camera(Some(LIVE)),
    ]
    .into();
    let charges = || core::iter::once(None).chain((0..=100).map(Some)).map(Then::Battery);
    let is = |o: &SessionOptions| taken(o, a, file).is_some();
    let one = few.iter().copied().chain(charges()).find(|t| is(&t.on(o)));
    if let Some(t) = one {
        return Some(Settings::default().with(t.setting()));
    }
    for (i, first) in few.iter().enumerate() {
        let with = first.on(o);
        let second = few[i + 1..].iter().copied().chain(charges()).find(|t| is(&t.on(&with)));
        if let Some(t) = second {
            return Some(Settings::default().with(first.setting()).with(t.setting()));
        }
    }
    Some(Settings::default())
}
