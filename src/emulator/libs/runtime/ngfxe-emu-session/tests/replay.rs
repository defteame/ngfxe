// SPDX-License-Identifier: MPL-2.0

//! `ngfxe_emu_session::replay::entry_of`'s rules hold for every command, on values from `ngfxe-emu-proto`'s seeded
//! generator (`testing`, which draws every command variant; the protocol's round-trip test checks that).

use ngfxe_emu_proto::api::{Command, ReplayEntry};
use ngfxe_emu_proto::payload::{InputKind, InputSupply, Pcm, Scene};
use ngfxe_emu_proto::testing::{G, command};
use ngfxe_emu_proto::{encode_replay_record, encode_value};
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

/// An input is hashed in two parts, the picture's points where they lie: the same bytes, and so the same hash, as its kept
/// file has, for counts of points on both sides of each length their own count is written in. The record made of it ends
/// with that hash.
#[test]
fn an_input_is_hashed_as_it_is_kept_and_its_record_ends_with_the_hash() {
    let picture = |n: usize| {
        InputSupply::Camera(Scene {
            name: "live".into(),
            width: 320,
            height: 1,
            rgb: (0..n).map(|i| (i * 7 % 251) as u8).collect(),
        })
    };
    let sound = InputSupply::Mic(Pcm {
        rate: 8_000,
        samples: vec![1, -2, 300],
    });
    let pictures = [0, 1, 127, 128, 16_383, 16_384, 70_000].map(picture);
    for s in pictures.iter().chain([&sound]) {
        let kept = encode_value(s).unwrap();
        let (head, points) = replay::supply_parts(s);
        assert_eq!([&head, points].concat(), kept);
        let sha256 = replay::supply_sha256(s);
        assert_eq!(sha256, replay::sha256(&kept));
        let record = |sha256| encode_replay_record(&replay::supplied(3, 1 << 40, s.kind(), sha256)).unwrap();
        let (whole, blank) = (record(sha256), record([0; replay::HASH]));
        let at = whole.len() - replay::HASH;
        assert_eq!(
            (&whole[at..], &whole[..at], whole.len()),
            (&sha256[..], &blank[..at], blank.len())
        );
    }
}
