// SPDX-License-Identifier: MPL-2.0

//! The PPM grammar on synthetic windows (`ngfxe-testkit`'s builders, which share no code with this crate): both byte
//! orders, both header versions, the `PPMV` magic, chunk sums (correct, zero, wrong), the terminators, the opaque
//! `CDB\0`, a die's erased tail, and a UCP's content list with its CRCs; property tests for round trips and for
//! hostile bytes.

use ngfxe_fmt_ppm::fman;
use ngfxe_fmt_ppm::model::{End, Magic, Ppm, SubList};
use ngfxe_fw_core::Endian;
use ngfxe_testkit::synth::ppm::{ChunkSpec, FmanEntry, SubSpec, Sum, WindowSpec, fman_chunk, window};
use proptest::prelude::*;

fn sub(id: u32, name: &[u8; 4], body: &[u8]) -> SubSpec {
    SubSpec {
        id,
        name: *name,
        flags: [0x98, 0, 0, 0],
        body: body.to_vec(),
    }
}

fn language_pack(big_endian: bool, v1: bool) -> WindowSpec {
    let mut cdb = ChunkSpec::new(b"CDB\0", b"V2.30", Vec::new());
    cdb.opaque = Some(vec![0, 0, 0, 7, 0xAA, 0xBB, 0xCC, 0xDD]);
    cdb.terminator = None;
    let mut font = ChunkSpec::new(b"FONT", b"D4_FONT", vec![sub(1, b"F001", &[1, 2, 3, 4, 5])]);
    font.sum = Sum::Zero;
    let mut aord = ChunkSpec::new(b"AORD", b"V010803", vec![sub(1, b"ENGL", &[9; 7])]);
    aord.sum = Sum::Wrong;
    WindowSpec {
        big_endian,
        v1,
        ..WindowSpec::ppm(vec![
            ChunkSpec::new(b"LPCS", b"V190302", vec![sub(0x35, b"COMM", &[0; 0x200])]),
            ChunkSpec::new(
                b"TEXT",
                b"JES0343",
                vec![
                    sub(0x35, b"COMM", b"abc"),
                    sub(1, b"ENGL", b"hello"),
                    sub(3, b"GERM", b"x"),
                ],
            ),
            font,
            aord,
            cdb,
        ])
    }
}

#[test]
fn language_packs_in_both_orders_and_both_versions() {
    for big in [true, false] {
        for v1 in [false, true] {
            let mut spec = language_pack(big, v1);
            if !big {
                spec.chunks.retain(|c| &c.tag != b"CDB\0");
            }
            spec.tail = 0x100;
            let w = window(&spec);
            let p = Ppm::parse(&w).unwrap();
            let what = format!("big={big} v1={v1}");
            assert_eq!(p.header.order, if big { Endian::Big } else { Endian::Little }, "{what}");
            assert_eq!(p.header.version(), u8::from(v1), "{what}");
            assert!(p.complete(), "{what}: {:?}", p.end);
            assert_eq!((p.trailing, p.trailing_erased), (0x100, true), "{what}");
            assert_eq!(p.len(), Some(w.len() - 0x100), "{what}");
            let tags: Vec<String> = p.chunks.iter().map(|c| c.tag_text()).collect();
            let want: Vec<&str> = if big {
                vec!["LPCS", "TEXT", "FONT", "AORD", "CDB"]
            } else {
                vec!["LPCS", "TEXT", "FONT", "AORD"]
            };
            assert_eq!(tags, want, "{what}");
            assert_eq!(p.chunks[0].id_text(), "V190302");
            assert_eq!(p.chunks[0].sum.verdict(), Some(true));
            assert_eq!(p.chunks[2].sum.verdict(), None, "{what}: a stored 0 is not present");
            assert_eq!(p.chunks[3].sum.verdict(), Some(false), "{what}");
            assert_eq!(
                p.chunks[2].list,
                SubList::Terminated,
                "{what}: FONT's terminator of length 0"
            );
            if big {
                assert_eq!(p.chunks[4].list, SubList::Opaque, "{what}: the big-endian CDB");
            }
            assert_eq!(p.languages(), ["ENGL", "GERM"], "{what}");
            assert_eq!(p.header.banner_fields()[..3], ["V z9.99", "01-01-01", "ZZ-0"], "{what}");
            assert_eq!(p.header.letter_text(), "t");
            let t = p.chunk(b"TEXT").unwrap();
            assert_eq!(&w[t.subs[1].body.clone()], b"hello");
            assert_eq!(t.subs[1].flags[0], 0x98);
        }
    }
}

#[test]
fn the_ppmv_magic_and_short_windows() {
    let w = window(&WindowSpec {
        ppmv: true,
        ..WindowSpec::ppm(vec![ChunkSpec::new(b"TEXT", b"X", vec![sub(1, b"ENGL", b"a")])])
    });
    let p = Ppm::parse(&w).unwrap();
    assert_eq!(p.header.magic, Magic::PpmV);
    assert!(p.complete());
    // every truncation reads without a panic and says where it stopped
    let full = window(&language_pack(true, false));
    for n in 0..full.len() {
        match Ppm::parse(&full[..n]) {
            Err(_) => assert!(n < 0x2C),
            Ok(p) => assert!(!p.complete() || n == full.len(), "cut at {n}: {:?}", p.end),
        }
    }
    assert!(matches!(
        Ppm::parse(&full[..full.len() - 1]).unwrap().end,
        End::Truncated(_)
    ));
}

fn entries() -> Vec<FmanEntry> {
    vec![
        FmanEntry::file(
            "/Gallery/",
            "User Content Package x",
            0x10001,
            b"V a1.00\\n01-01-01\\nZZ-0",
        ),
        FmanEntry::folder("/Gallery/", "Tones"),
        FmanEntry::file("/Gallery/Tones/", "tune.mid", 0x40002, b"MThd\0\0\0\x06odd"),
        FmanEntry::file(
            "/java/games/Game_en/",
            "Game_en.jar",
            0x10_0001,
            &[0x50, 0x4B, 3, 4, 0, 1, 2],
        ),
        FmanEntry::file("", "root.txt", 0x10001, b""),
    ]
}

#[test]
fn content_lists_read_back_in_both_orders() {
    for big in [true, false] {
        let spec = WindowSpec {
            big_endian: big,
            ..WindowSpec::ucp(&entries())
        };
        let mut spec = spec;
        spec.chunks = vec![fman_chunk(&entries(), big)];
        let w = window(&spec);
        let p = Ppm::parse(&w).unwrap();
        assert!(p.header.is_ucp());
        assert!(p.complete());
        let e = fman::entries(&p, &w);
        assert_eq!(e.len(), 5);
        assert_eq!(
            e.iter().map(fman::Entry::full_path).collect::<Vec<_>>(),
            [
                "/Gallery/User Content Package x",
                "/Gallery/Tones",
                "/Gallery/Tones/tune.mid",
                "/java/games/Game_en/Game_en.jar",
                "/root.txt"
            ]
        );
        assert_eq!(e[1].path, "/Gallery", "the trailing / is dropped");
        assert!(e[1].is_folder());
        assert_eq!(e[1].crc_ok(&w), None);
        for x in [&e[0], &e[2], &e[3], &e[4]] {
            assert_eq!(x.crc_ok(&w), Some(true), "{}", x.full_path());
        }
        assert_eq!(&w[e[2].data.clone()], b"MThd\0\0\0\x06odd");
        assert_eq!(e[2].typ, 0x40002);
        assert_eq!(e[2].attrs, [1, 0, 0, 0]);
        assert_eq!(e[2].name_units % 2, 0, "units are align2(len + 1)");
    }
}

#[test]
fn a_corrupted_file_fails_its_crc() {
    let w0 = window(&WindowSpec::ucp(&entries()));
    let p = Ppm::parse(&w0).unwrap();
    let e = fman::entries(&p, &w0);
    let mut w = w0.clone();
    w[e[2].data.start] ^= 0x20;
    assert_eq!(e[2].crc_ok(&w), Some(false));
}

prop_compose! {
    fn arb_sub()(id in 1u32..500, name in proptest::array::uniform4(b'A'..=b'Z'), body in proptest::collection::vec(any::<u8>(), 0..40)) -> SubSpec {
        SubSpec { id, name, flags: [0x80, 0, 0, 0], body }
    }
}

prop_compose! {
    fn arb_chunk()(tag in proptest::array::uniform4(b'A'..=b'Z'), subs in proptest::collection::vec(arb_sub(), 0..6)) -> ChunkSpec {
        ChunkSpec::new(&tag, b"ID0001", subs)
    }
}

proptest! {
    #[test]
    fn built_windows_parse_to_their_spec(chunks in proptest::collection::vec(arb_chunk(), 0..6), big in any::<bool>(), tail in 0usize..64) {
        let spec = WindowSpec { big_endian: big, tail, ..WindowSpec::ppm(chunks.clone()) };
        let w = window(&spec);
        let p = Ppm::parse(&w).unwrap();
        prop_assert!(p.complete());
        prop_assert_eq!(p.chunks.len(), chunks.len());
        for (got, want) in p.chunks.iter().zip(&chunks) {
            prop_assert_eq!(got.tag, want.tag);
            prop_assert_eq!(got.sum.verdict(), Some(true));
            prop_assert_eq!(got.subs.len(), want.subs.len());
            for (gs, ws) in got.subs.iter().zip(&want.subs) {
                prop_assert_eq!(gs.id, ws.id);
                prop_assert_eq!(&w[gs.body.clone()], &ws.body[..]);
            }
        }
    }

    #[test]
    fn hostile_bytes_never_panic(tail in proptest::collection::vec(any::<u8>(), 0..512), m in 0usize..3) {
        let magic: &[u8; 4] = [b"PPM\0", b"\0MPP", b"PPMV"][m];
        let mut v = magic.to_vec();
        v.extend_from_slice(&tail);
        if let Ok(p) = Ppm::parse(&v) {
            let _ = fman::entries(&p, &v);
            let _ = p.languages();
        }
    }
}
