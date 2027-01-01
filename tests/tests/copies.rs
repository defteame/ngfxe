// SPDX-License-Identifier: MPL-2.0

//! Copies held equal (the copy rule, `docs/architecture/overview.md#copy-rule`): values kept in two layers that may not
//! name each other.
//!
//! - A translator profile's header: `ngfxe_app_shell::dsp::profile_entries`, `ngfxe_xlat_c55x::cache` and, for a phone with
//!   several DSPs, `ngfxe_xlat_c55x::phone_profile`.
//! - The civil calendar: `ngfxe_gsm::sms::scts` and `ngfxe_host::clock`.
//! - The fire code (45.003 §4.1.2): `ngfxe_gsm::coding::cyclic` and `ngfxe_ip_upp::coder`.
//! - A JAD's attributes: `ngfxe_media::manifest`, `ngfxe_ipnet::apps::attr` and the cover's `jad_attr`.
//! - A revision folder's number: `ngfxe_host::roots::rev_number` and `ngfxe_emu_proto::factory`.
//! - An accessory's id at its connector: every family's boards and `ngfxe_emu_proto::common::PlugAt::RECORDED`.

use ngfxe_app_shell::dsp::profile_entries;
use ngfxe_catalogue::catalogue::IMAGE_CATALOGUE;
use ngfxe_desc::AccessoryKind;
use ngfxe_emu_proto::common::PlugAt;
use ngfxe_emu_proto::factory;
use ngfxe_gsm::coding::cyclic;
use ngfxe_gsm::sms;
use ngfxe_host::clock::{civil_from_days, days_from_civil};
use ngfxe_host::roots;
use ngfxe_ip_upp::coder;
use ngfxe_ipnet::apps;
use ngfxe_media::manifest::{Attributes, Grammar};
use ngfxe_part_input::cover::push;
use ngfxe_testkit::Rng;
use ngfxe_xlat::field::Field;
use ngfxe_xlat_c55x::cache::{ProfileEntry, parse_profile, profile_bytes};
use ngfxe_xlat_c55x::field::C55xFields as _;
use ngfxe_xlat_c55x::front::Key;
use ngfxe_xlat_c55x::phone_profile::phone_profile_bytes;

/// A profile of `n` entries, each with a check and a hint.
fn profile(n: u32) -> Vec<ProfileEntry> {
    (0..n)
        .map(|i| ProfileEntry {
            pc: 0x100 + i * 4,
            key: Key::from_words([u64::from(i), 1, 2, 3, 4]),
            checks: vec![(Field::BK[0], i64::from(i))],
            hints: vec![(Field::SP, -1)],
        })
        .collect()
}

/// The shell counts the entries of the profile the translator writes, from none to past a byte's count, and refuses
/// what the translator does not read as a profile.
#[test]
fn the_shell_counts_a_translator_profile_as_the_translator_writes_it() {
    for n in [0, 1, 3, 255, 256, 1000] {
        let e = profile(n);
        let bytes = profile_bytes(&e);
        assert_eq!(profile_entries(&bytes), Some(n), "{n} entries");
        assert_eq!(parse_profile(&bytes).map(|e| e.len()), Some(e.len()));
        // a phone's two DSPs' in one file, counted together
        let two = phone_profile_bytes(b"firmware", &[bytes, profile_bytes(&profile(2))]);
        assert_eq!(profile_entries(&two), Some(n + 2), "{n} entries and 2");
    }
    for not in [&b"XLP2\0\0\0\0"[..], b"XLP3\x01", b"", b"xlp3\0\0\0\0"] {
        assert_eq!(profile_entries(not), None, "{not:?}");
        assert_eq!(parse_profile(not), None, "{not:?}");
    }
}

/// The service centre's time stamp (23.040 §9.2.3.11, two digits a field in swapped nibbles) dates every day of
/// 2000–2099, its leap days among them, as the host's calendar does.
#[test]
fn the_time_stamps_calendar_is_the_hosts() {
    let digits = |b: u8| u32::from(b & 0x0F) * 10 + u32::from(b >> 4);
    let first = days_from_civil(2000, 1, 1);
    let last = days_from_civil(2099, 12, 31);
    for day in first..=last {
        let secs = u64::try_from(day - first).unwrap() * 86_400 + 12 * 3600 + 34 * 60 + 56;
        let ts = sms::scts(secs);
        let (y, m, d) = civil_from_days(day);
        assert_eq!(
            [
                digits(ts[0]),
                digits(ts[1]),
                digits(ts[2]),
                digits(ts[3]),
                digits(ts[4]),
                digits(ts[5])
            ],
            [u32::try_from(y % 100).unwrap(), m, d, 12, 34, 56],
            "{y:04}-{m:02}-{d:02}"
        );
    }
}

/// The fire code's two copies agree: the generator (the model's without its D⁴⁰ term) and the remainder of random
/// 184-bit blocks (the model's bits from 16-bit words, low octet first, each octet least significant bit first).
#[test]
fn the_fire_codes_two_copies_are_one() {
    assert_eq!(cyclic::FIRE_G & !(1 << 40), coder::FIRE_G);
    assert_eq!((cyclic::FIRE.r, cyclic::FIRE.g), (40, coder::FIRE_G));
    let mut rng = Rng::salted(0x6669_7265, 1);
    for _ in 0..500 {
        let bits: Vec<u8> = (0..coder::DATA_BITS).map(|_| rng.u8() & 1).collect();
        let mut words = [0u16; coder::WORDS];
        for (k, b) in bits.iter().enumerate() {
            words[k / 16] |= u16::from(*b) << (k % 16);
        }
        assert!((0..coder::DATA_BITS).all(|k| coder::bit(&words, k) == bits[k]));
        assert_eq!(
            coder::fire_remainder(&words, coder::DATA_BITS),
            cyclic::FIRE.remainder(&bits),
            "{bits:?}"
        );
    }
}

/// A JAD's attributes read alike by the install flow, the operator's offer and the cover's push.
#[test]
fn jad_attributes_read_alike() {
    let rows = [
        "\u{FEFF}MIDlet-Name: GPS\nMIDlet-Jar-URL: GPS.jar\n",
        "MIDlet-Name: GPS\r\nMIDlet-Jar-URL: GPS.jar\r\nMIDlet-Version: 1.0\r\n",
        "MIDlet-Name: GPS\rMIDlet-Jar-URL: GPS.jar\r",
        "MIDlet-Name: A\nMIDlet-Name: B\n",
        "MIDlet-Name: \t GPS \t\nMIDlet-Jar-URL:GPS.jar  \n MIDlet-Version\t: 2 \n",
        "\n\nMIDlet-Name: GPS\n\n\r\nMIDlet-Jar-URL: http://example.com/GPS.jar\n\n",
        "MIDlet-Jar-URL: GPS.jar",
    ];
    for jad in rows {
        let want = Attributes::parse(jad.as_bytes(), Grammar::Jad).expect(jad);
        for key in ["MIDlet-Name", "MIDlet-Jar-URL", "MIDlet-Version"] {
            assert_eq!(apps::attr(jad, key), want.get(key), "the offer's {key} in {jad:?}");
            assert_eq!(push::jad_attr(jad, key), want.get(key), "the cover's {key} in {jad:?}");
        }
    }
}

/// A revision folder's number read alike by the host and the factory, the folders the factory names among them.
#[test]
fn the_host_reads_a_revision_folder_as_the_factory_does() {
    let names = [
        "r0",
        "r3",
        "R3",
        "r10",
        "r03",
        "r+3",
        "r-1",
        "r",
        "rx",
        "r 3",
        "3",
        ".partial",
        "r4294967295",
        "r4294967296",
    ];
    for name in names {
        assert_eq!(roots::rev_number(name), factory::rev_number(name), "{name:?}");
    }
    for rev in [0, 1, 9, 10, u32::MAX] {
        let dir = factory::rev_dir("xy1-0100", rev);
        let name = dir.rsplit('/').next().unwrap();
        assert_eq!(roots::rev_number(name), Some(rev), "{dir}");
    }
}

/// Every accessory a phone takes while it runs has its number in a replay log, in every family, also one this build
/// leaves out: the apps' log would miss one without, and its replay would run on as if nothing had been plugged in. An
/// accessory with a model of its own is fitted when the phone is made and is in the log's options.
#[test]
fn a_replay_log_has_a_number_for_every_accessory_a_phone_takes() {
    for f in IMAGE_CATALOGUE.families {
        let mut taken = 0;
        for board in f.products.iter().flat_map(|p| p.boards) {
            for c in board.connectors {
                for a in c.options.iter().filter(|a| a.kind != AccessoryKind::Model) {
                    let plug = PlugAt::new(c.id, a.id);
                    assert!(plug.recorded().is_some(), "{}: the {} at the {}", board.id, a.id, c.id);
                    taken += 1;
                }
            }
        }
        assert!(taken > 0, "the {} family's phones take none", f.name);
    }
}
