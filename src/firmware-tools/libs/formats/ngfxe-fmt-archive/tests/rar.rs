// SPDX-License-Identifier: MPL-2.0

//! `archive.rar` on synthetic archives: the testkit's RAR 4 and RAR 5 containers (`ngfxe_testkit::synth:: rar`, which
//! shares no code with the reader) around stored members and literal-only streams under its one fixed, hand-built code
//! and checks the listing, each member read and held to its CRC-32, a directory, the solid layouts (a run's later
//! members
//! continuing its stream and its tables), a volume's split member, and the refusals: a password's member, a password's
//! headers, a damaged header, a damaged member, a cut archive. What the coders do beyond literals is read from real
//! archives outside git (`tests/corpus.rs`, and the differential against bsdtar). Mutated archives are
//! `rar_hostile.rs`'s.

use ngfxe_bytes::Memory;
use ngfxe_fmt_archive::ids::RAR;
use ngfxe_fmt_archive::rar::{Method, RarContainer, RarFormat, Version};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Container, Probe};
use ngfxe_fw_core::{Error, Outcome, Verdict};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw::{self, Listed};
use ngfxe_testkit::synth::rar::{Archive, Lay, Member, rar4, rar5};

fn open(b: &[u8]) -> Result<RarContainer, Error> {
    let d = DefaultCtx::default();
    RarContainer::open(&Memory::source(b.to_vec()), &d.ctx())
}

/// Entry `i`'s bytes, as the VFS materialises them (a window, or a cut of its run's shared stream).
fn read(c: &RarContainer, i: usize) -> Result<Vec<u8>, Error> {
    let d = DefaultCtx::default();
    fw::Reader::new(c).entry(i, &d.ctx())
}

/// Entry `i` held to the CRC-32 its header lists (`RarCrc`).
fn verify(c: &RarContainer, i: usize) -> Result<Verdict, Error> {
    let d = DefaultCtx::default();
    let crc = c.listing().members[i].crc.ok_or(Error::NotFound)?;
    fw::Reader::new(c).verify(i, Listed::Crc32(crc), &d.ctx())
}

/// Bytes with every value, 0xFF among them (RAR 2.9's literal code gives it a 9-bit codeword).
fn bytes(seed: u64, n: usize) -> Vec<u8> {
    let mut r = Rng::seeded(seed);
    let mut v = r.bytes(n);
    v.extend(0..=255u8);
    v
}

fn members() -> Vec<Member> {
    vec![
        Member::dir("phone"),
        Member::file("phone/rh9900pra01.000", &bytes(1, 5_000), Lay::Stored),
        Member::file("phone/rh9900_01.00e", &bytes(2, 70_000), Lay::Literal),
        Member::file("phone/empty", &[], Lay::Stored),
        Member::file("notes.txt", b"hello, archive", Lay::Literal),
    ]
}

fn build(v: Version, m: &[Member], a: Archive) -> Vec<u8> {
    match v {
        Version::Rar4 => rar4(m, a),
        Version::Rar5 => rar5(m, a),
    }
}

#[test]
fn the_signatures_are_probed() {
    let probe = |b: &[u8]| {
        let p = Probe {
            head: b,
            tail: b,
            ..fw::head_only(b, None)
        };
        fw::probe(&RarFormat, &p)
    };
    for v in [Version::Rar4, Version::Rar5] {
        let c = probe(&build(v, &members(), Archive::default()));
        assert_eq!(c.len(), 1, "{v:?}");
        assert_eq!(c[0].format, RAR);
    }
    assert!(probe(b"Rar!\x1A\x07\x02\x00 a later signature").is_empty());
    assert!(probe(b"PK\x03\x04").is_empty());
}

#[test]
fn stored_and_literal_members_are_listed_and_read_in_both_formats() {
    for v in [Version::Rar4, Version::Rar5] {
        let m = members();
        let c = open(&build(v, &m, Archive::default())).unwrap();
        assert_eq!(c.listing().version, v);
        let names: Vec<&str> = c.listing().members.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "phone",
                "phone/rh9900pra01.000",
                "phone/rh9900_01.00e",
                "phone/empty",
                "notes.txt"
            ]
        );
        assert!(c.listing().members[0].dir);
        assert!(c.entries()[0].kind == ngfxe_fw_core::entry::EntryKind::Dir, "{v:?}");
        assert_eq!(c.listing().members[1].method, Method::Stored);
        assert!(c.listing().members[2].method.compressed());
        for (i, want) in m.iter().enumerate().skip(1) {
            assert_eq!(read(&c, i).unwrap(), want.data, "{v:?} {}", want.name);
            assert_eq!(verify(&c, i).unwrap(), Verdict::Pass, "{v:?} {}", want.name);
        }
        assert!(matches!(c.outcome(), Outcome::Supported));
        assert!(c.diagnostics().is_empty());
    }
}

#[test]
fn a_literal_block_of_every_size_field_is_read() {
    // RAR 5's block size takes one, two or three bytes; a stream past a block's most is several blocks
    for n in [10, 300, 70_000, 2_500_000] {
        let data = bytes(n as u64, n);
        for v in [Version::Rar4, Version::Rar5] {
            let c = open(&build(v, &[Member::file("x", &data, Lay::Literal)], Archive::default())).unwrap();
            assert_eq!(read(&c, 0).unwrap(), data, "{v:?} {n}");
        }
    }
}

#[test]
fn a_solid_runs_later_members_continue_its_stream() {
    for v in [Version::Rar4, Version::Rar5] {
        let mut m = vec![
            Member::file("a", &bytes(3, 900), Lay::Literal),
            Member::file("b", &bytes(4, 1_200), Lay::Literal),
            Member::file("c", &bytes(5, 40), Lay::Literal),
        ];
        m[1].solid = true;
        m[2].solid = true;
        let c = open(&build(v, &m, Archive::default())).unwrap();
        assert!(c.listing().members[1].method.solid() && c.listing().members[2].method.solid());
        // one run: the later members are cuts of its stream after the first
        let d = DefaultCtx::default();
        let at = |i: usize| match c.open_entry(i, &d.ctx()).unwrap().0 {
            EntrySource::Shared { stream, offset, .. } => (stream, offset),
            other => panic!("{other:?}"),
        };
        assert_eq!(at(0), (0, 0));
        assert_eq!(at(1), (0, 900 + 256));
        assert_eq!(at(2), (0, 900 + 256 + 1_200 + 256));
        for (i, want) in m.iter().enumerate() {
            assert_eq!(read(&c, i).unwrap(), want.data, "{v:?} {}", want.name);
        }
        // a solid member without its run's start: its tables are not there
        let lone = open(&build(v, &m[1..], Archive::default())).unwrap();
        assert!(read(&lone, 0).is_err(), "{v:?}");
    }
}

#[test]
fn a_member_split_across_volumes_is_listed_and_refused() {
    for v in [Version::Rar4, Version::Rar5] {
        let mut m = members();
        m[2].split = true;
        let c = open(&build(
            v,
            &m,
            Archive {
                volume: true,
                ..Archive::default()
            },
        ))
        .unwrap();
        assert_eq!(c.listing().members[2].method, Method::Split);
        assert!(matches!(read(&c, 2), Err(Error::Unsupported { .. })), "{v:?}");
        assert_eq!(read(&c, 1).unwrap(), m[1].data, "the others read");
        assert!(c.diagnostics().iter().any(|d| d.code == codes::RAR0003.code));
        assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    }
}

#[test]
fn a_passwords_member_and_a_passwords_headers_are_refused() {
    for v in [Version::Rar4, Version::Rar5] {
        let mut m = members();
        m[1].encrypted = true;
        let c = open(&build(v, &m, Archive::default())).unwrap();
        assert_eq!(c.listing().members[1].method, Method::Encrypted);
        assert!(matches!(read(&c, 1), Err(Error::Unsupported { .. })), "{v:?}");
        assert!(c.diagnostics().iter().any(|d| d.code == codes::RAR0001.code));
        assert_eq!(read(&c, 2).unwrap(), m[2].data);
        let e = open(&build(
            v,
            &members(),
            Archive {
                encrypted_headers: true,
                ..Archive::default()
            },
        ))
        .unwrap_err();
        assert!(matches!(e, Error::Unsupported { .. }), "{v:?}: {e}");
    }
}

#[test]
fn damage_is_refused_never_read() {
    for v in [Version::Rar4, Version::Rar5] {
        // a compressed member whose bytes are not its header's CRC-32: its decode refuses them
        let mut m = members();
        m[2].crc = Some(0x1234_5678);
        m[1].crc = Some(0x1234_5678);
        let c = open(&build(v, &m, Archive::default())).unwrap();
        assert!(
            read(&c, 2).is_err(),
            "{v:?}: a compressed member that decodes to other bytes"
        );
        // a stored member is a window: its verdict says it
        assert_eq!(verify(&c, 1).unwrap(), Verdict::Fail);
        // a header whose CRC disagrees refuses the archive
        let mut b = build(v, &members(), Archive::default());
        let at = b.windows(9).position(|w| w == b"rh9900pra").unwrap();
        b[at] ^= 0x20;
        assert!(matches!(open(&b), Err(Error::Format { .. })), "{v:?}");
        // a literal stream damaged: refused (its decode or its CRC-32)
        let mut b = build(
            v,
            &[Member::file("x", &bytes(9, 4_000), Lay::Literal)],
            Archive::default(),
        );
        let n = b.len();
        b[n - 600] ^= 0x5A;
        if let Ok(c) = open(&b) {
            assert!(read(&c, 0).is_err(), "{v:?}");
        }
    }
}

#[test]
fn a_cut_archive_is_refused_or_lists_what_is_whole() {
    for v in [Version::Rar4, Version::Rar5] {
        let full = build(v, &members(), Archive::default());
        for keep in [9, 40, full.len() / 2, full.len() - 3] {
            match open(&full[..keep]) {
                Err(Error::Format { .. }) => {}
                Err(e) => panic!("{v:?} cut at {keep}: {e}"),
                Ok(c) => {
                    // a cut between blocks: every member listed is whole
                    for (i, m) in c.listing().members.iter().enumerate() {
                        assert!(m.data.end <= keep as u64);
                        let _ = read(&c, i);
                    }
                }
            }
        }
        // an archive without its end block lists all its members
        let c = open(&build(
            v,
            &members(),
            Archive {
                no_end: true,
                ..Archive::default()
            },
        ))
        .unwrap();
        assert_eq!(c.listing().members.len(), 5);
    }
}

#[test]
fn rar_is_registered_with_the_family() {
    assert!(ngfxe_fmt_archive::formats().iter().any(|f| f.id() == RAR));
}
