// SPDX-License-Identifier: MPL-2.0

//! NE executables and the self-extracting installers they and PE images carry, on synthetic installers from the
//! testkit, each probed over its head and tail: the NE image end and overlay, the zip self-extractors' `@zip` windows
//! and WinZip settings, the Freeman installers of both builds (the package table, the members, the zero gap, a
//! download cut short, a damaged member) and the Wise installers' streams.

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_installer::freeman::{Flavour, FreemanContainer, FreemanFormat, Placement, detect};
use ngfxe_fmt_installer::ids::{FREEMAN, NE, NE_ZIP_SFX, WINZIP_SFX, WISE};
use ngfxe_fmt_installer::ne::{NeFormat, parse as ne_parse};
use ngfxe_fmt_installer::winzip::{NeZipSfxFormat, WinzipSfxFormat, settings};
use ngfxe_fmt_installer::wise::{WiseContainer, WiseFormat};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::{CheckKind, Error, FormatId, Outcome, Verdict};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw::{self, Listed};
use ngfxe_testkit::synth::dct3::{
    FreemanBuild, FreemanFile, FreemanSpec, fiasco, freeman, ne, ne_zip_sfx, winzip_overlay_pe, winzip_section_pe,
    winzip_settings, wise_pe, wise_pe_padded,
};
use ngfxe_testkit::synth::zip::{Entry, Method};

fn probe(f: &dyn Format, b: &[u8]) -> Vec<Candidate> {
    fw::probe(f, &fw::both_ends(b, None))
}

/// Every format of the family that claims `b`, best first.
fn claims(b: &[u8]) -> Vec<FormatId> {
    fw::claims(&ngfxe_fmt_installer::formats(), &fw::both_ends(b, None))
}

fn src(b: &[u8]) -> Source {
    Memory::source(b.to_vec())
}

fn open(f: &dyn Format, b: &[u8]) -> Box<dyn Container> {
    let c = probe(f, b).into_iter().next().expect("a candidate");
    f.open(&src(b), &c, &DefaultCtx::default().ctx()).unwrap()
}

fn entry(c: &dyn Container, i: usize) -> Result<Vec<u8>, Error> {
    fw::drain(c.open_entry(i, &DefaultCtx::default().ctx())?.0)
}

fn view(c: &dyn Container, i: usize) -> Vec<u8> {
    let v = c.open_view(i, None, &DefaultCtx::default().ctx()).unwrap();
    let Some(EntrySource::Bytes(s)) = v.source else {
        panic!("a byte window")
    };
    fw::read_all(&s).unwrap()
}

// ---- NE -------------------------------------------------------------------------------------------------------------

#[test]
fn the_ne_image_end_counts_segments_and_relocations() {
    for relocs in [0u16, 5] {
        let mut b = ne(0x800, relocs);
        b.extend_from_slice(b"tail bytes");
        let img = ne_parse(&b, b.len() as u64).unwrap();
        assert_eq!(img.image_end, 0x800, "relocs {relocs}");
        assert_eq!(img.overlay, 0x800..b.len() as u64);
        assert_eq!(claims(&b), vec![NE], "a bare NE is no installer");
        let c = open(&NeFormat, &b);
        assert_eq!(view(c.as_ref(), 0), b"tail bytes");
    }
    // an image that fills the file has no overlay view
    let b = ne(0x400, 0);
    let c = open(&NeFormat, &b);
    assert!(c.views().is_empty());
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "PE0002"));
}

// ---- zip self-extractors --------------------------------------------------------------------------------------------

fn zip_entries(r: &mut Rng) -> Vec<Entry> {
    vec![
        Entry {
            name: "abc_9.910".into(),
            data: fiasco(&r.bytes(0x5000), 0x20_0000, 0x2000),
            method: Method::Deflate,
        },
        Entry {
            name: "abc.pp".into(),
            data: b"A30000D0\n".to_vec(),
            method: Method::Stored,
        },
    ]
}

#[test]
fn zip_self_extractors_offer_their_zip_with_the_settings() {
    let mut r = Rng::seeded(51);
    let entries = zip_entries(&mut r);
    /// What: the stub, its default folder, the installer, its format, whether the zip is in a section.
    type Case<'a> = (&'a str, &'a str, Vec<u8>, FormatId, bool);
    let (tool, other) = ("c:\\wintesla\\nse-91", "C:\\Program Files\\x");
    let cases: [Case<'_>; 3] = [
        ("NE", tool, ne_zip_sfx(&entries, tool), NE_ZIP_SFX, false),
        (
            "PE overlay",
            other,
            winzip_overlay_pe(&entries, other),
            WINZIP_SFX,
            false,
        ),
        ("PE section", tool, winzip_section_pe(&entries, tool), WINZIP_SFX, true),
    ];
    for (what, folder, b, id, section) in cases {
        assert_eq!(claims(&b).first(), Some(&id), "{what}");
        // a self-extractor inside a zip is probed without a tail (the VFS reads none ahead of a decoded member):
        // the zip where the image ends is plausible, and the open reads the end record itself
        let head_only = Probe {
            head: &b[..b.len().min(0x5A00 + 0x200)],
            ..fw::head_only(&b, None)
        };
        let mut plausible = Vec::new();
        for f in ngfxe_fmt_installer::formats() {
            f.probe(&head_only, &mut plausible);
        }
        let c = plausible
            .iter()
            .find(|c| c.format == id)
            .expect("claimed from the head");
        assert_eq!(c.fit, ProbeFit::Plausible, "{what}");
        let f: &dyn Format = if id == NE_ZIP_SFX {
            &NeZipSfxFormat
        } else {
            &WinzipSfxFormat
        };
        let c = open(f, &b);
        assert_eq!(c.views().len(), 1);
        assert_eq!(c.views()[0].name, "zip");
        let w = view(c.as_ref(), 0);
        // the view is the zip, from its first local header to its end record (and, in a section, zero padding);
        // the WinZip settings come right before it
        assert!(w.starts_with(b"PK\x03\x04"), "{what}");
        let at = b.len() - w.len();
        let set = winzip_settings(folder);
        let s = settings(&b[at - set.len()..]).expect("the WinZip settings");
        assert_eq!(s.folder.as_deref(), Some(folder));
        assert!(s.winzip, "{what}");
        assert_eq!(s.command.as_deref(), Some("-win32 -le -d* -overwrite"));
        let eocd = w.windows(4).rposition(|x| x == b"PK\x05\x06").expect("an end record");
        let padding = &w[eocd + 22..];
        assert_eq!(!padding.is_empty(), section, "{what}");
        assert!(padding.iter().all(|&x| x == 0));
        // the window runs to the end of the file; the zip's recorded offsets count the bytes before it
        let cd_size = u32::from_le_bytes(w[eocd + 12..eocd + 16].try_into().unwrap()) as usize;
        let recorded = u32::from_le_bytes(w[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        let natural = eocd - cd_size;
        assert_eq!(&w[natural..natural + 4], b"PK\x01\x02");
        assert_eq!(recorded, natural + (b.len() - w.len()), "{what}");
    }
}

#[test]
fn a_pe_whose_overlay_is_no_zip_is_no_self_extractor() {
    let mut r = Rng::seeded(52);
    let pe = ngfxe_testkit::synth::pe::build(&ngfxe_testkit::synth::pe::PeSpec::launcher(r.bytes(5000))).bytes;
    assert!(!claims(&pe).contains(&WINZIP_SFX));
    // an end record whose directory is not where it says: not claimed (no stray window for the zip reader)
    let mut fake = pe;
    fake.extend_from_slice(b"PK\x05\x06");
    fake.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    fake.extend_from_slice(&46u32.to_le_bytes());
    fake.extend_from_slice(&0u32.to_le_bytes());
    fake.extend_from_slice(&[0, 0]);
    assert!(!claims(&fake).contains(&WINZIP_SFX));
}

// ---- Freeman ----------------------------------------------------------------------------------------------------------

fn files(r: &mut Rng) -> Vec<FreemanFile> {
    vec![
        FreemanFile {
            name: "nse919.230".into(),
            path: "q:\\sw\\nse919.230".into(),
            data: fiasco(&r.bytes(0x6000), 0x20_0000, 0x2000),
        },
        FreemanFile {
            name: "nse919.23a".into(),
            path: "q:\\sw\\nse919.23a".into(),
            data: fiasco(&r.bytes(0x3000), 0x34_0000, 0x2000),
        },
        FreemanFile {
            name: "europe.pp".into(),
            path: "q:\\src\\europe.pp".into(),
            data: b"27210050".to_vec(),
        },
    ]
}

fn spec(build: FreemanBuild, files: Vec<FreemanFile>) -> FreemanSpec {
    FreemanSpec {
        build,
        title: "NSE-91 Product Support".into(),
        files,
        gap_after_header: 0,
        cut: 0,
    }
}

/// The concrete container, through the public layout reader (NE first, then PE, as the format does).
fn freeman_container(b: &[u8]) -> FreemanContainer {
    let head = &b[..b.len().min(64 * 1024)];
    let len = b.len() as u64;
    let stub = match ne_parse(head, len) {
        Ok(ne) => detect(head, len, ne.image_end, Flavour::Ne16),
        Err(_) => {
            let pe = ngfxe_fmt_installer::pe::parse(head, len).unwrap();
            detect(head, len, pe.image_end, Flavour::Pe32)
        }
    }
    .expect("a Freeman layout");
    FreemanContainer::open(&src(b), stub, &DefaultCtx::default().ctx()).unwrap()
}

/// Entry `i` of a Freeman installer held to its member's gzip trailer (`GzipCrc`).
fn gzip_crc(fc: &FreemanContainer, i: usize) -> Result<Verdict, Error> {
    let m = fc.member(i)?;
    let want = Listed::Gzip {
        crc32: m.crc32,
        isize: m.isize,
    };
    fw::Reader::new(fc).verify(i, want, &DefaultCtx::default().ctx())
}

#[test]
fn freeman_installers_list_their_package_by_the_table() {
    for build in [FreemanBuild::Ne16, FreemanBuild::Pe32] {
        let mut r = Rng::seeded(61);
        let fs = files(&mut r);
        for gap in [0usize, 17] {
            let mut s = spec(build, fs.clone());
            s.gap_after_header = gap;
            let b = freeman(&s);
            assert_eq!(claims(&b).first(), Some(&FREEMAN), "{build:?}");
            let fc = freeman_container(&b);
            let want = if build == FreemanBuild::Ne16 {
                Flavour::Ne16
            } else {
                Flavour::Pe32
            };
            assert_eq!(fc.stub().flavour, want);
            assert_eq!(fc.gap().map(|g| g.1), (gap > 0).then_some(gap as u64));
            assert_eq!(fc.table().title, b"NSE-91 Product Support");
            // the install program and the source entry are listed in the table, not stored
            assert_eq!(fc.placements().len(), 5);
            assert!(matches!(fc.placements()[0], Placement::NotStored));
            assert!(matches!(fc.placements()[4], Placement::NotStored));
            assert!(fc.placements()[1..4].iter().all(|p| matches!(p, Placement::Stored(_))));
            // and through the format: the entries by their table names, each member's bytes and CRC-32
            let c = open(&FreemanFormat, &b);
            let names: Vec<&str> = c.entries().iter().map(|e| e.name.display()).collect();
            assert_eq!(names, ["nse919.230", "nse919.23a", "europe.pp"]);
            for (i, f) in fs.iter().enumerate() {
                assert_eq!(entry(c.as_ref(), i).unwrap(), f.data, "{}", f.name);
                assert_eq!(gzip_crc(&fc, i).unwrap(), Verdict::Pass);
                assert_eq!(fc.entry_record(i).unwrap().size as usize, f.data.len());
            }
            assert_eq!(c.outcome(), Outcome::Supported);
            let gz: Vec<_> = c.checks().iter().filter(|k| k.kind == CheckKind::GzipCrc).collect();
            assert!(gz.len() == 2 && gz.iter().all(|k| k.verdict == Verdict::Pass));
            assert!(
                c.checks()
                    .iter()
                    .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Pass)
            );
            assert_eq!(c.diagnostics().iter().any(|d| d.code.to_string() == "PE0103"), gap > 0);
        }
    }
}

#[test]
fn a_freeman_download_cut_short_keeps_its_listing() {
    let mut r = Rng::seeded(62);
    let fs = files(&mut r);
    // 5 bytes: the last member's trailer; 60: into the member before it too
    for (cut, lost) in [(5usize, 1usize), (60, 2)] {
        let mut s = spec(FreemanBuild::Ne16, fs.clone());
        s.cut = cut;
        let b = freeman(&s);
        let c = open(&FreemanFormat, &b);
        assert!(matches!(c.outcome(), Outcome::Partial { .. }), "cut {cut}");
        // every file stays listed; the lost ones are unreadable, the others read
        assert_eq!(c.entries().len(), 3);
        for (i, f) in fs.iter().enumerate() {
            let got = entry(c.as_ref(), i);
            if i < 3 - lost {
                assert_eq!(got.unwrap(), f.data);
            } else {
                assert!(got.is_err(), "cut {cut}: entry {i} is lost");
                assert!(
                    c.entries()[i]
                        .checks
                        .iter()
                        .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
                );
            }
        }
        assert!(
            c.checks()
                .iter()
                .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
        );
        assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "PE0102"));
        let fc = freeman_container(&b);
        assert!(fc.truncated());
        assert_eq!(
            fc.placements().iter().filter(|p| matches!(p, Placement::Lost)).count(),
            lost
        );
    }
}

#[test]
fn a_damaged_freeman_member_fails_its_check_only() {
    let mut r = Rng::seeded(63);
    let mut b = freeman(&spec(FreemanBuild::Pe32, files(&mut r)));
    // the last member's CRC-32 (its trailer is the file's last 8 bytes)
    let n = b.len();
    b[n - 8] ^= 0x55;
    let fc = freeman_container(&b);
    assert_eq!(gzip_crc(&fc, 2).unwrap(), Verdict::Fail);
    assert_eq!(gzip_crc(&fc, 1).unwrap(), Verdict::Pass);
    assert_eq!(
        fc.outcome(),
        Outcome::Supported,
        "a bad member is a failed check, not a failed container"
    );
}

#[test]
fn a_freeman_stub_without_its_package_is_refused_to_open() {
    let mut r = Rng::seeded(64);
    let b = freeman(&spec(FreemanBuild::Ne16, files(&mut r)));
    let package_at = freeman_container(&b).stub().package_at() as usize;
    // the package's first member damaged: the stub is recognised, the container refused
    let mut bad = b.clone();
    bad[package_at] = 0;
    assert_eq!(claims(&bad).first(), Some(&FREEMAN));
    assert!(
        FreemanFormat
            .open(
                &src(&bad),
                &probe(&FreemanFormat, &bad)[0],
                &DefaultCtx::default().ctx()
            )
            .is_err()
    );
    // the file ending where the package would start: recognised as truncated, refused
    let short = &b[..package_at];
    let c = probe(&FreemanFormat, short);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].fit, ProbeFit::Truncated);
    assert!(
        FreemanFormat
            .open(&src(short), &c[0], &DefaultCtx::default().ctx())
            .is_err()
    );
    // cut inside the first member's header (its fixed fields run past the end): refused, never a panic (a
    // regression the hostile tests found: the stream's start lay past the file)
    for cut in [1, 5, 9] {
        let short = &b[..package_at + cut];
        let c = probe(&FreemanFormat, short);
        assert!(
            FreemanFormat
                .open(&src(short), &c[0], &DefaultCtx::default().ctx())
                .is_err(),
            "cut {cut}"
        );
    }
}

// ---- Wise ---------------------------------------------------------------------------------------------------------------

#[test]
fn wise_installers_list_their_streams() {
    let mut r = Rng::seeded(71);
    let flash = fiasco(&r.bytes(0x2800), 0x20_0000, 0x2000);
    let files = vec![r.text(90_000), r.bytes(4_000), flash.clone()];
    let b = wise_pe(&files);
    assert_eq!(claims(&b).first(), Some(&WISE));
    let c = open(&WiseFormat, &b);
    let names: Vec<&str> = c.entries().iter().map(|e| e.name.display()).collect();
    assert_eq!(names, ["stream-000", "stream-001", "stream-002"]);
    for (i, f) in files.iter().enumerate() {
        assert_eq!(&entry(c.as_ref(), i).unwrap(), f);
    }
    assert!(c.checks().iter().all(|k| k.verdict == Verdict::Pass));
    assert!(
        matches!(c.outcome(), Outcome::Partial { .. }),
        "the file names are not decoded"
    );
    let overlay = ngfxe_fmt_installer::pe::parse(&b, b.len() as u64)
        .unwrap()
        .overlay
        .start;
    let wc = WiseContainer::open(&src(&b), overlay, &DefaultCtx::default().ctx()).unwrap();
    assert_eq!(wc.head().title, "Synthetic Installation");
    let lens: Vec<u64> = wc.streams().iter().map(|s| s.len).collect();
    assert_eq!(lens, [90_000, 4_000, flash.len() as u64]);
    // a flipped stream CRC fails that stream's check and nothing else
    let mut bad = b.clone();
    let n = bad.len();
    bad[n - 1] ^= 1;
    let c = open(&WiseFormat, &bad);
    let fails: Vec<_> = c.checks().iter().filter(|k| k.verdict == Verdict::Fail).collect();
    assert_eq!(fails.len(), 1);
    assert_eq!(fails[0].kind, CheckKind::WiseCrc);
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "PE1001"));
    // bytes after the last stream that do not decode: the chain stops there, the streams before it stay listed
    let mut junk = b;
    junk.extend_from_slice(&[0xFF; 7]);
    let c = WiseContainer::open(&src(&junk), overlay, &DefaultCtx::default().ctx()).unwrap();
    assert_eq!(c.streams().len(), 3);
    assert!(
        c.checks()
            .iter()
            .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
    );
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "PE0201"));
}

#[test]
fn a_zero_byte_before_a_stream_crc_is_the_padded_form() {
    let mut r = Rng::seeded(72);
    let files = vec![r.text(3_000), r.bytes(217), r.text(5_000), r.bytes(99)];
    let b = wise_pe_padded(&files, &[1, 3]);
    let overlay = ngfxe_fmt_installer::pe::parse(&b, b.len() as u64)
        .unwrap()
        .overlay
        .start;
    let wc = WiseContainer::open(&src(&b), overlay, &DefaultCtx::default().ctx()).unwrap();
    let padded: Vec<bool> = wc.streams().iter().map(|s| s.padded).collect();
    assert_eq!(padded, [false, true, false, true]);
    assert!(wc.streams().iter().all(|s| s.ok));
    assert!(
        wc.checks().iter().all(|k| k.verdict == Verdict::Pass),
        "every CRC and the chain to EOF"
    );
    for (i, f) in files.iter().enumerate() {
        assert_eq!(&entry(&wc, i).unwrap(), f);
    }
}
