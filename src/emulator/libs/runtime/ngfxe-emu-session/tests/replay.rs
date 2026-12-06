// SPDX-License-Identifier: MPL-2.0

//! `ngfxe_emu_session::replay::entry_of`'s rules hold for every command, on values from `ngfxe-emu-proto`'s seeded
//! generator (`testing`, which draws every command variant; the protocol's round-trip test checks that).

use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::payload::InputKind;
use ngfxe_emu_proto::testing::{G, command};
use ngfxe_emu_session::replay::{self, entry_of};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn logged_entries_keep_the_invariant(seed in any::<u64>()) {
        let c = command(&mut G::new(seed));
        match (&c, entry_of(&c)) {
            (Command::Pause | Command::Resume | Command::CameraFrame { .. } | Command::MicPcm { .. }, None) => {}
            (Command::LoadSnapshot(b), Some(ReplayEntry::Load { sha256 })) => {
                prop_assert_eq!(sha256, replay::sha256(b));
            }
            (Command::Supply(s), Some(ReplayEntry::Supply { kind, sha256 })) => {
                prop_assert_eq!(kind, s.kind());
                prop_assert_eq!(sha256, replay::supply_sha256(s));
            }
            // a built-in sound: logged as its supply, by the SHA-256 the machine named
            (Command::SoundAnswer(a), Some(ReplayEntry::Supply { kind, sha256 })) => {
                prop_assert_eq!(kind, InputKind::Sound);
                prop_assert_eq!(sha256, a.sha256);
            }
            (_, Some(ReplayEntry::Command(logged))) => {
                let never = matches!(
                    logged,
                    Command::LoadSnapshot(_)
                        | Command::Supply(_)
                        | Command::Pause
                        | Command::Resume
                        | Command::CameraFrame { .. }
                        | Command::MicPcm { .. }
                        | Command::SoundAnswer(_)
                );
                prop_assert!(!never, "{:?} logged as a command", logged);
                prop_assert_eq!(&logged, &c);
            }
            (c, e) => prop_assert!(false, "{:?} logged as {:?}", c, e),
        }
    }
}
