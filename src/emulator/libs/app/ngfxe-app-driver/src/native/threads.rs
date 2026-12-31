// SPDX-License-Identifier: MPL-2.0

//! The threads this computer has for a phone's parts beside its main one (`ngfxe_app_model::threads`): by its count of
//! processors, or as many as `NGFXE_THREADS` fixes.

use std::num::NonZero;

use ngfxe_app_model::threads::{Computer, Lent, Parts, fixed};
use ngfxe_emu_session::Spawner;

/// This computer. The app on Android runs a phone of several nodes whole on the main thread: none has been measured
/// there.
pub(super) fn computer() -> Computer {
    Computer {
        cores: std::thread::available_parallelism().map_or(1, NonZero::get),
        fixed: ngfxe_host::roots::read_env("NGFXE_THREADS").and_then(|v| fixed(&v.to_string_lossy())),
        several: !cfg!(target_os = "android"),
    }
}

/// The threads it lends a phone with `parts` that opens now: none without `core`, which starts them.
pub(super) fn lent(parts: Parts, core: Option<&Spawner>) -> Lent {
    let by_count = computer().lent(parts);
    Lent {
        beside: if core.is_some() { by_count.beside } else { 0 },
        ..by_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a way to start a thread there is none, whatever the count.
    #[test]
    fn no_thread_is_lent_that_can_t_be_started() {
        let threads = Spawner::new(drop);
        for (count, joined) in [(0, false), (1, false), (1, true), (2, true)] {
            let parts = Parts { count, joined };
            assert_eq!(lent(parts, None).beside, 0);
            assert_eq!(lent(parts, Some(&threads)), computer().lent(parts));
        }
    }

    /// Each part of a phone gets a thread by the count of processors, the modem's before the engine's; those of a phone of
    /// several nodes none on Android.
    #[test]
    fn a_phone_of_several_nodes_has_no_thread_more_on_android() {
        let here = Computer {
            fixed: None,
            ..computer()
        };
        let [engine, modem, one] = [(2, true), (1, true), (1, false)].map(|(count, joined)| Parts { count, joined });
        let several = |cores| u8::from(here.cores >= cores && !cfg!(target_os = "android"));
        assert_eq!(
            [engine, modem, one].map(|p| here.most(p)),
            [several(6) + several(8), several(6), u8::from(here.cores >= 4)],
            "{here:?}"
        );
        let three = Computer { fixed: Some(3), ..here };
        assert_eq!([engine, modem, one].map(|p| three.most(p)), [2, 1, 1]);
        assert!(three.any());
    }
}
