// SPDX-License-Identifier: MPL-2.0

//! A record written again on a die (`pm::write_again`), re-read by the PMM reader (`ngfxe-fmt-pm`, which shares no code
//! with the writer): one live copy holding the new payload, the old one retired as written again, and no finding the
//! store did not have before.

use std::collections::BTreeMap;

use ngfxe_fmt_pm::geometry::Form;
use ngfxe_fmt_pm::store::{Fate, dead};
use ngfxe_fmt_pm::{Geometry, Space, scan};
use ngfxe_fw_facade::pm::{self, Again, Order};
use ngfxe_fw_write::pmm::{self as writer, Options, PmAreas};
use ngfxe_testkit::reference::mcu_checksum;
use ngfxe_testkit::synth::little;
use ngfxe_testkit::synth::mcu::{McuSpec, image};
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec};
use ngfxe_testkit::synth::pmm::{RecSpec, TablesSpec, lay_tables};

const BASE: u32 = 0x0100_0000;

/// A die of 16 MiB: a synthetic MCU (one device's tables: ids 3 and 7 in category 0, 2 in category 1) with a store of
/// three records laid.
fn die() -> Vec<u8> {
    let mut img = image(&McuSpec {
        len: 0x2_0000,
        ..McuSpec::typical(11)
    });
    let _ = lay_tables(&mut img, 0x8000, &TablesSpec::one_device(80));
    let sum = mcu_checksum(&img);
    img[0x26..0x28].copy_from_slice(&sum.to_be_bytes());
    let mut areas: PmAreas<'_> = BTreeMap::new();
    for (a, s, b) in [(3u32, 0u32, &b"abc"[..]), (3, 1, b""), (2, 0, &[0x22; 10])] {
        areas.entry(a).or_default().insert(s, b);
    }
    let w = writer::import_pm(&img, &areas, &Options::default()).unwrap();
    let mut die = vec![0xFF; 0x0100_0000];
    die[..img.len()].copy_from_slice(&img);
    let at = (w.base - BASE) as usize;
    die[at..at + w.flat.len()].copy_from_slice(&w.flat);
    die
}

/// What the reader reads: the live records `(id, sub, payload)`, the findings' codes, the records no longer in use.
type Reading = (Vec<(u16, u16, Vec<u8>)>, Vec<String>, Vec<(u16, u16, Fate)>);

/// The die as the reader reads it.
fn read(die: &[u8]) -> Reading {
    read_as(Form::BIG, BASE, die)
}

/// The die of `form`, its flash linked at `base`, as the reader reads it.
fn read_as(form: Form, base: u32, die: &[u8]) -> Reading {
    let geom = Geometry::locate_as(form, &die[..0x2_0000]).unwrap();
    let space = Space::of(form.order, base, die);
    let s = scan(&space, &geom, 0);
    let mut live: Vec<(u16, u16, Vec<u8>)> = s
        .records
        .iter()
        .map(|r| (r.id, r.sub, r.payload(&space).unwrap().to_vec()))
        .collect();
    live.sort();
    let codes = s.problems.iter().map(|p| p.code.as_str().to_owned()).collect();
    let gone = dead(&space, &geom, 0).iter().map(|r| (r.id, r.sub, r.fate())).collect();
    (live, codes, gone)
}

/// Written again, the record reads live once with its new payload, its old copy is written again (superseded), and the
/// reader finds nothing it did not find before; a new record reads live too.
#[test]
fn the_reader_reads_a_record_written_again() {
    let mut d = die();
    let (live0, codes0, gone0) = read(&d);
    assert!(gone0.is_empty());
    assert!(live0.contains(&(3, 0, b"abc".to_vec())));
    let got = pm::write_again(&mut d, Order::Big, (3, 0), b"wxyz1").unwrap();
    assert!(
        matches!(
            got,
            Again::Written {
                page: 0,
                old: Some(_),
                ..
            }
        ),
        "{got:?}"
    );
    assert!(matches!(
        pm::write_again(&mut d, Order::Big, (2, 1), &[7; 4]).unwrap(),
        Again::Written { old: None, .. }
    ));
    let (live, codes, gone) = read(&d);
    assert_eq!(
        live,
        [
            (2, 0, vec![0x22; 10]),
            (2, 1, vec![7; 4]),
            (3, 0, b"wxyz1".to_vec()),
            (3, 1, Vec::new())
        ]
    );
    assert_eq!(codes, codes0, "no new finding");
    assert_eq!(gone, [(3, 0, Fate::Superseded)]);
    assert!(matches!(
        pm::write_again(&mut d, Order::Big, (3, 0), b"wxyz1").unwrap(),
        Again::Same { .. }
    ));
}

/// The same on a little-endian phone's die (the 6230's shape), whose geometry is found in its own order: the reader's
/// little-endian form reads the new copy, a new record too, and every other record as it was. Asked for the other order,
/// the writer finds no tables and leaves the die as it was.
#[test]
fn the_reader_reads_a_little_endian_die_s_record_written_again() {
    let mut d = little::image(
        &PhoneSpec {
            files: vec![FileSpec::new("Gallery/Images/a.jpg", 0x21, b"a picture")],
            records: vec![RecSpec::live(158, 0x0701, b"abc")],
            ..PhoneSpec::default()
        },
        &[],
    );
    let read = |d: &[u8]| read_as(Form::LITTLE, 0, d);
    let (live0, codes0, gone0) = read(&d);
    assert!(live0.contains(&(158, 0x0701, b"abc".to_vec())));
    assert!(gone0.is_empty());
    let before = d.clone();
    assert!(pm::write_again(&mut d, Order::Big, (158, 0x0701), b"wxyz1").is_err());
    assert!(d == before, "a refusal writes nothing");
    for (sub, payload) in [(0x0701, &b"wxyz1"[..]), (0x0702, &[7; 4])] {
        assert!(matches!(
            pm::write_again(&mut d, Order::Little, (158, sub), payload).unwrap(),
            Again::Written { .. }
        ));
    }
    let (live, codes, gone) = read(&d);
    let mut want: Vec<_> = live0
        .into_iter()
        .filter(|(id, sub, _)| (*id, *sub) != (158, 0x0701))
        .chain([(158, 0x0701, b"wxyz1".to_vec()), (158, 0x0702, vec![7; 4])])
        .collect();
    want.sort();
    assert_eq!(live, want);
    assert_eq!(codes, codes0, "no new finding");
    assert_eq!(gone, [(158, 0x0701, Fate::Superseded)]);
}
