// SPDX-License-Identifier: MPL-2.0

//! The installer formats on synthetic packages from the testkit's builders, which share no code with the parsers: the
//! PE overlay rule and its anomalies, the three launcher families, the MS-CAB walker with its checksums and salvage,
//! and the InstallShield set with split files, link aliases, placeholders, URL pseudo-directories, UTF-16 names,
//! missing volumes and MD5 verdicts. Also, as regressions, the reference tools' failure modes: the first `MSCF` a
//! signature scan finds (an engine cabinet), signature-scan volume numbering, dropped aliases, the NUL-append hack, a
//! bad CFDATA block refusing a whole member, zero-size EOF sections, the IS 2011 one-character names. And the
//! InstallShield 5 layout's 10 KiB chunks; in `self_extractors`, NE executables and the self-extracting installers
//! (zip, Freeman, Wise).

#[path = "support/chunks.rs"]
mod chunks;
#[path = "support/members.rs"]
mod members;
#[path = "formats/self_extractors.rs"]
mod self_extractors;

use members::Members;
use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_installer::ids::{IS_PLAIN, IS_PLAINW, ISC, MSCF, PE, PFTW4};
use ngfxe_fmt_installer::isc::{CHUNK_V5, FileState, IsCabinet, IscSetFormat, IscVolumeFormat};
use ngfxe_fmt_installer::mscf::{CabContainer, Cabinet, MscfFormat};
use ngfxe_fmt_installer::ne::NeFormat;
use ngfxe_fmt_installer::pe::{Anomaly, PeFormat};
use ngfxe_fmt_installer::pftw::PftwFormat;
use ngfxe_fmt_installer::plain::{Charset, PlainFormat};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::{EntryKind, EntrySource};
use ngfxe_fw_core::format::{Candidate, Container, Format, ProbeFit, SetFormat};
use ngfxe_fw_core::{CheckKind, Error, FormatId, Outcome, Verdict};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw::{self, Listed};
use ngfxe_testkit::synth::isc::{IsFile, IsSet, IsSetSpec, Link, build};
use ngfxe_testkit::synth::launcher::{self, Record};
use ngfxe_testkit::synth::mscf::{self as smscf, CabFile, CabinetSpec, Compression};
use ngfxe_testkit::synth::pe::{self as spe, PeSpec};
use ngfxe_testkit::synth::{is_chunk, pftw};

fn probe(f: &dyn Format, b: &[u8]) -> Vec<Candidate> {
    fw::probe(f, &fw::head_only(b, None))
}

fn open(f: &dyn Format, b: &[u8]) -> Result<Box<dyn Container>, Error> {
    let c = probe(f, b).into_iter().next().ok_or(Error::NotFound)?;
    let d = DefaultCtx::default();
    f.open(&Memory::source(b.to_vec()), &c, &d.ctx())
}

fn all_formats() -> Vec<Box<dyn Format>> {
    ngfxe_fmt_installer::formats()
}

/// Every format that claims `b`, best first.
fn claims(b: &[u8]) -> Vec<FormatId> {
    fw::claims(&all_formats(), &fw::head_only(b, None))
}

/// A set with every shape the archive has: directories (a product-code one, a URL pseudo-directory), stored and
/// compressed files, a split file, 1- and 2-hop aliases, and the three kinds of placeholder.
fn rich_set(capacity: Option<usize>) -> (IsSetSpec, IsSet) {
    let mut r = Rng::seeded(7);
    let files = vec![
        IsFile::new("iKernel.dll", 3, Vec::new(), true), // engine stand-in in a URL directory
        IsFile::new("setup.inx", 0, r.text(3_000), false),
        IsFile::new("0510966.ini", 0, r.text(900), true),
        IsFile::new("rh-00en.val", 1, r.text(700), true),
        IsFile::new("mcu00pra01.000", 0, r.bytes(150_000), true), // splits with a small capacity
        IsFile::alias("0510967.ini", 0, 2),
        IsFile::alias("0510968.ini", 2, 5), // two hops to file 2
        IsFile {
            invalid: true,
            ..IsFile::new("iZ", 0, Vec::new(), true)
        },
        IsFile {
            zero_offset: true,
            ..IsFile::new("data1.hdr", 0, Vec::new(), false)
        },
        IsFile {
            no_name: true,
            ..IsFile::new("", 0, r.bytes(10), false)
        },
        IsFile::new("ppm00_01.00g", 2, r.bytes(40_000), true),
    ];
    let mut spec = IsSetSpec::new(
        &["", "validate", "XX-00\\0500000", "http://x.example/NetNirvana/"],
        files,
    );
    spec.volume_capacity = capacity;
    let set = build(&spec);
    (spec, set)
}

fn volumes(set: &IsSet) -> Vec<(u32, Source, Option<ngfxe_fw_core::MemberId>)> {
    set.volumes
        .iter()
        .enumerate()
        .map(|(n, v)| (n as u32 + 1, Memory::source(v.clone()), None))
        .collect()
}

/// Entry `i` of a set read as the VFS reads it, a chunked file inflated by this crate's codec.
fn read(cab: &IsCabinet, i: usize) -> Result<Vec<u8>, Error> {
    fw::drain_with(cab.entry_source(i)?.0, &chunks::inflate)
}

/// Entry `i` of a set held to the MD5 its listed descriptor carries (`IsMd5`; an alias's own field).
fn md5_verdict(cab: &IsCabinet, i: usize) -> Result<Verdict, Error> {
    let md5 = cab.listed_descriptor(i).and_then(|d| d.md5).ok_or(Error::NotFound)?;
    Ok(Listed::Md5(md5).verdict(&read(cab, i)?))
}

fn names(c: &dyn Container) -> Vec<String> {
    c.entries()
        .iter()
        .map(|e| e.name.display().replace('\\', "/"))
        .collect()
}

// ---- PE -------------------------------------------------------------------------------------------------------------

#[test]
fn the_pe_overlay_ignores_zero_size_sections_and_stops_at_the_certificate() {
    let mut spec = PeSpec::launcher(b"overlay bytes".to_vec());
    spec.zero_size_eof_sections = 2;
    spec.certificate = Some(vec![0x30; 64]);
    let pe = spe::build(&spec);
    let img = ngfxe_fmt_installer::pe::parse(&pe.bytes, pe.bytes.len() as u64).unwrap();
    assert_eq!(img.overlay.start as usize, pe.overlay_offset);
    assert_eq!((img.overlay.end - img.overlay.start) as usize, pe.overlay_len);
    assert!(
        img.anomalies
            .iter()
            .any(|a| matches!(a, Anomaly::ZeroSizeSectionAtEof { .. }))
    );
    assert!(img.anomalies.iter().any(|a| matches!(a, Anomaly::GarbledName { .. })));
    let c = open(&PeFormat, &pe.bytes).unwrap();
    assert_eq!(c.views().len(), 1);
    assert_eq!(c.checks()[0].kind, CheckKind::PeAnomaly);
    assert_eq!(
        c.checks()[0].verdict,
        Verdict::Fail,
        "a flag, which never lowers integrity"
    );
    let d = DefaultCtx::default();
    let v = c.open_view(0, None, &d.ctx()).unwrap();
    let EntrySource::Bytes(src) = v.source.unwrap() else {
        panic!("the overlay is a window")
    };
    assert_eq!(fw::read_all(&src).unwrap(), b"overlay bytes");
    // no overlay: no view
    let bare = spe::build(&PeSpec::launcher(Vec::new()));
    assert!(open(&PeFormat, &bare.bytes).unwrap().views().is_empty());
}

#[test]
fn ne_executables_open_to_their_overlay() {
    // the NE is supported: its image end and the `@overlay` view (the DCT-3 tests exercise it fully)
    let mut b = ngfxe_testkit::synth::dct3::ne(0x400, 0);
    b.extend_from_slice(b"overlay bytes");
    assert_eq!(claims(&b), vec![ngfxe_fmt_installer::ids::NE]);
    let c = open(&NeFormat, &b).unwrap();
    assert_eq!(c.views().len(), 1);
    assert!(probe(&PeFormat, &b).is_empty());
    // a bare NE signature without tables still refuses to open
    let mut bare = vec![0u8; 0x100];
    bare[..2].copy_from_slice(b"MZ");
    bare[0x3C] = 0xF0;
    bare[0xF0..0xF2].copy_from_slice(b"NE");
    assert!(matches!(open(&NeFormat, &bare), Err(Error::Format { .. })));
}

// ---- family A -------------------------------------------------------------------------------------------------------

#[test]
fn a_family_a_installer_opens_to_its_disk1_media_and_the_set_reads_with_md5() {
    let (spec, set) = rich_set(None);
    let pe = launcher::installer_a(&set);
    assert_eq!(claims(&pe.bytes)[0], PE);
    let overlay = &pe.bytes[pe.overlay_offset..];
    assert_eq!(claims(overlay)[0], PFTW4, "the structural rule, not the first MSCF");
    assert_eq!(probe(&PftwFormat, overlay)[0].fit, ProbeFit::Exact);
    let c = open(&PftwFormat, overlay).unwrap();
    assert_eq!(c.outcome(), Outcome::Supported);
    let checks: Vec<_> = c.checks().iter().map(|k| (k.kind, k.verdict)).collect();
    assert!(checks.contains(&(CheckKind::ScgCabSize, Verdict::Pass)));
    assert!(checks.contains(&(CheckKind::CfData, Verdict::Pass)));
    let n = names(c.as_ref());
    assert!(n.contains(&"/Disk1/data1.hdr".to_owned()), "{n:?}");
    let r = chunks::reader(c.as_ref());
    let d = DefaultCtx::default();
    let media: Vec<(String, Vec<u8>)> = r
        .all(&d.ctx())
        .into_iter()
        .map(|(n, b)| (n.rsplit('\\').next().unwrap().to_owned(), b.unwrap()))
        .collect();
    let hdr = &media.iter().find(|m| m.0 == "data1.hdr").unwrap().1;
    assert_eq!(hdr, &set.header);
    // the set, through the set format and a directory resolver
    let m = Members::new(media.clone(), Vec::new());
    let cand = {
        let views: Vec<ngfxe_fw_core::format::DirEntryView> = media
            .iter()
            .enumerate()
            .map(|(i, (n, b))| ngfxe_fw_core::format::DirEntryView {
                name: ngfxe_fw_core::entry::Name::utf8(n),
                kind: EntryKind::File,
                len: b.len() as u64,
                index: i as u32,
            })
            .collect();
        let dv = ngfxe_fw_core::format::DirView {
            node: ngfxe_fw_core::NodeId(1),
            entries: &views,
        };
        let mut out = Vec::new();
        IscSetFormat.probe_set(&dv, &mut out);
        out.remove(0)
    };
    assert_eq!(cand.format, ISC);
    let set_c = IscSetFormat.open_set(&m, &cand, &d.ctx()).unwrap();
    check_rich_set(&spec, set_c.as_ref());
}

/// The listing and bytes of [`rich_set`], through any container over it.
fn check_rich_set(spec: &IsSetSpec, c: &dyn Container) {
    let n = names(c);
    assert_eq!(
        n,
        vec![
            "iKernel.dll",
            "setup.inx",
            "0510966.ini",
            "validate/rh-00en.val",
            "mcu00pra01.000",
            "0510967.ini",
            "XX-00/0500000/0510968.ini",
            "XX-00/0500000/ppm00_01.00g"
        ],
        "URL directory dropped, placeholders unlisted, aliases listed"
    );
    let e = c.entries();
    assert_eq!(e[5].kind, EntryKind::Alias);
    assert_eq!(e[5].alias_of, Some(2));
    assert_eq!(e[6].alias_of, Some(2), "two hops to the chain head");
    let r = chunks::reader(c);
    let d = DefaultCtx::default();
    let want = |i: usize| spec.files[i].data.clone();
    for (k, file) in [
        (0usize, 0usize),
        (1, 1),
        (2, 2),
        (3, 3),
        (4, 4),
        (5, 2),
        (6, 2),
        (7, 10),
    ] {
        assert_eq!(r.entry(k, &d.ctx()).unwrap(), want(file), "entry {k}");
    }
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "IS0003"));
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "IS0004"));
}

#[test]
fn the_set_itself_resolves_states_splits_and_md5s() {
    let (spec, set) = rich_set(Some(60_000));
    assert!(set.volumes.len() >= 3, "a split file over three volumes");
    assert!(set.placement[4].1, "file 4 is split");
    let d = DefaultCtx::default();
    let cab = IsCabinet::open(&set.header, volumes(&set), &d.ctx()).unwrap();
    assert_eq!(cab.header().major, 7);
    assert_eq!(cab.state(7), Some(&FileState::Placeholder));
    assert_eq!(cab.state(8), Some(&FileState::Placeholder));
    assert_eq!(cab.state(9), Some(&FileState::Placeholder));
    assert_eq!(
        cab.state(6),
        Some(&FileState::Alias {
            entry: 6,
            head: 2,
            hops: 2
        })
    );
    for i in 0..cab.entries().len() {
        assert_eq!(md5_verdict(&cab, i).unwrap(), Verdict::Pass, "entry {i}");
    }
    assert_eq!(read(&cab, 4).unwrap(), spec.files[4].data);
    // the same set through the container, split file included
    let set_c = IscSetFormat
        .open_set(
            &Members::new(
                std::iter::once(("data1.hdr".to_owned(), set.header.clone()))
                    .chain(
                        set.volumes
                            .iter()
                            .enumerate()
                            .map(|(n, v)| (format!("DATA{}.CAB", n + 1), v.clone())),
                    )
                    .collect(),
                Vec::new(),
            ),
            &Candidate::new(ISC, 90, ProbeFit::Exact),
            &d.ctx(),
        )
        .unwrap();
    check_rich_set(&spec, set_c.as_ref());
}

#[test]
fn a_wrong_md5_fails_the_check_and_the_bytes_still_read() {
    let mut r = Rng::seeded(9);
    let files = vec![
        IsFile {
            bad_md5: true,
            ..IsFile::new("a.bin", 0, r.bytes(5_000), true)
        },
        IsFile::new("b.bin", 0, r.bytes(5_000), false),
    ];
    let set = build(&IsSetSpec::new(&[""], files));
    let d = DefaultCtx::default();
    let cab = IsCabinet::open(&set.header, volumes(&set), &d.ctx()).unwrap();
    assert_eq!(md5_verdict(&cab, 0).unwrap(), Verdict::Fail);
    assert_eq!(md5_verdict(&cab, 1).unwrap(), Verdict::Pass);
}

#[test]
fn volumes_come_from_sibling_disk_directories_and_a_missing_one_costs_only_its_files() {
    let mut r = Rng::seeded(10);
    let files = vec![
        IsFile::new("small.ini", 0, r.text(1000), true),
        IsFile::new("big.fls", 0, r.bytes(90_000), false),
        IsFile::new("late.ini", 0, r.text(500), true),
    ];
    let mut spec = IsSetSpec::new(&[""], files);
    spec.volume_capacity = Some(40_000);
    let set = build(&spec);
    assert_eq!(set.volumes.len(), 3);
    let d = DefaultCtx::default();
    // data1.hdr and data1.cab in Disk1, the rest in sibling DiskN directories (the WinZip multi-disk shape)
    let same = vec![
        ("data1.hdr".to_owned(), set.header.clone()),
        ("data1.cab".to_owned(), set.volumes[0].clone()),
    ];
    let sib: Vec<_> = (1..set.volumes.len())
        .map(|n| (format!("data{}.cab", n + 1), set.volumes[n].clone()))
        .collect();
    let c = IscSetFormat
        .open_set(
            &Members::new(same.clone(), sib),
            &Candidate::new(ISC, 90, ProbeFit::Exact),
            &d.ctx(),
        )
        .unwrap();
    assert_eq!(c.outcome(), Outcome::Supported);
    let r = chunks::reader(c.as_ref());
    assert_eq!(r.entry(1, &d.ctx()).unwrap(), spec.files[1].data);
    assert_eq!(r.entry(2, &d.ctx()).unwrap(), spec.files[2].data);
    // without the sibling volumes: the split file and the late file are listed and unreadable, the first reads
    let c = IscSetFormat
        .open_set(
            &Members::new(same, Vec::new()),
            &Candidate::new(ISC, 90, ProbeFit::Exact),
            &d.ctx(),
        )
        .unwrap();
    assert_eq!(c.entries().len(), 3);
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "IS0005"));
    let r = chunks::reader(c.as_ref());
    assert_eq!(r.entry(0, &d.ctx()).unwrap(), spec.files[0].data);
    assert!(r.entry(1, &d.ctx()).is_err());
    assert_eq!(c.entries()[1].checks[0].kind, CheckKind::ChainToEof);
}

#[test]
fn alias_chains_resolve_over_eleven_hops_and_cycles_are_refused() {
    let mut r = Rng::seeded(11);
    let mut files = vec![IsFile::new("head.mms", 0, r.text(2000), true)];
    for k in 1..=11 {
        files.push(IsFile::alias(&format!("op{k}.mms"), 0, k - 1));
    }
    // a two-file cycle, and an alias of a placeholder
    let cyc = files.len();
    files.push(IsFile::alias("cyc_a", 0, cyc + 1));
    files.push(IsFile::alias("cyc_b", 0, cyc));
    let ph = files.len();
    files.push(IsFile {
        invalid: true,
        ..IsFile::new("ph", 0, Vec::new(), true)
    });
    files.push(IsFile::alias("of_ph", 0, ph));
    let spec = IsSetSpec::new(&[""], files);
    let set = build(&spec);
    let d = DefaultCtx::default();
    let cab = IsCabinet::open(&set.header, volumes(&set), &d.ctx()).unwrap();
    assert_eq!(
        cab.state(11),
        Some(&FileState::Alias {
            entry: 11,
            head: 0,
            hops: 11
        })
    );
    assert_eq!(cab.state(cyc as u32), Some(&FileState::BrokenAlias));
    assert_eq!(cab.state(cyc as u32 + 1), Some(&FileState::BrokenAlias));
    assert_eq!(cab.state(ph as u32 + 1), Some(&FileState::AliasOfPlaceholder));
    assert_eq!(cab.entries().len(), 12);
    assert!(cab.diagnostics().iter().any(|d| d.code.to_string() == "IS0002"));
    assert_eq!(read(&cab, 11).unwrap(), spec.files[0].data);
}

#[test]
fn utf16_names_of_is_2011_and_the_major_5_layout() {
    let mut r = Rng::seeded(12);
    let files = vec![
        IsFile::new("prodüct_€.ini", 1, r.text(800), true),
        IsFile::new("日本語.txt", 0, r.text(300), false),
    ];
    let mut spec = IsSetSpec::new(&["", "RM-00\\0500000"], files.clone());
    spec.version = 0x0400_06A4;
    let set = build(&spec);
    let d = DefaultCtx::default();
    let cab = IsCabinet::open(&set.header, volumes(&set), &d.ctx()).unwrap();
    assert_eq!(cab.header().major, 17);
    let n: Vec<String> = cab.entries().iter().map(|e| e.name.display().to_owned()).collect();
    assert_eq!(
        n,
        vec!["RM-00\\0500000\\prodüct_€.ini", "日本語.txt"],
        "not one-character names"
    );
    for i in 0..2 {
        assert_eq!(md5_verdict(&cab, i).unwrap(), Verdict::Pass);
    }
    // major 5: variable descriptors through the file table, volumes by index range
    let mut spec5 = IsSetSpec::new(&[""], files);
    spec5.version = 0x0100_5000;
    let set5 = build(&spec5);
    let cab5 = IsCabinet::open(&set5.header, volumes(&set5), &d.ctx()).unwrap();
    assert_eq!(cab5.header().major, 5);
    assert_eq!(cab5.entries().len(), 2);
    for i in 0..2 {
        assert_eq!(md5_verdict(&cab5, i).unwrap(), Verdict::Pass);
    }
}

#[test]
fn chunks_decode_without_the_nul_hack_and_stored_chunks_too() {
    let mut r = Rng::seeded(13);
    for coding in [is_chunk::ChunkCoding::Stored, is_chunk::ChunkCoding::Miniz(9)] {
        let files = vec![IsFile::new("x.bin", 0, r.text(200_000), true)];
        let mut spec = IsSetSpec::new(&[""], files);
        spec.coding = coding;
        let set = build(&spec);
        let d = DefaultCtx::default();
        let cab = IsCabinet::open(&set.header, volumes(&set), &d.ctx()).unwrap();
        assert_eq!(md5_verdict(&cab, 0).unwrap(), Verdict::Pass, "{coding:?}");
    }
}

#[test]
fn a_lone_volume_is_partial() {
    let (_, set) = rich_set(None);
    let c = open(&IscVolumeFormat, &set.header).unwrap();
    assert!(c.entries().is_empty());
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    let c = open(&IscVolumeFormat, &set.volumes[0]).unwrap();
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    assert!(matches!(
        IsCabinet::open(&set.volumes[0], Vec::new(), &DefaultCtx::default().ctx()),
        Err(Error::Format { .. })
    ));
}

// ---- InstallShield 5 ------------------------------------------------------------------------------------------------

#[test]
fn major_5_sets_read_their_10_kib_chunks() {
    let mut r = Rng::seeded(81);
    let big = r.text(3 * CHUNK_V5 as usize + 777);
    let small = r.text(500);
    let files = vec![
        IsFile::new("abc.nef", 0, big.clone(), true),
        IsFile::new("readme.txt", 0, small.clone(), true),
    ];
    let mut spec = IsSetSpec::new(&[""], files);
    spec.version = 0x0100_5000;
    let set = build(&spec);
    let cab = IsCabinet::open(&set.header, volumes(&set), &DefaultCtx::default().ctx()).unwrap();
    assert_eq!(cab.header().major, 5);
    for (i, want) in [&big, &small].into_iter().enumerate() {
        let (es, _) = cab.entry_source(i).unwrap();
        assert!(
            matches!(es, EntrySource::Stream(_)),
            "10 KiB chunks read as a progressive stream"
        );
        let got = fw::drain(es).unwrap();
        assert_eq!(&got, want);
        let md5 = cab.listed_descriptor(i).unwrap().md5.unwrap();
        assert_eq!(Listed::Md5(md5).verdict(&got), Verdict::Pass, "IsMd5");
    }
}

// ---- families B and B′ -------------------------------------------------------------------------------------------

#[test]
fn a_family_b_installer_reads_its_records_and_ignores_the_engine_cabinet() {
    let (spec, set) = rich_set(None);
    // an LZX-like engine cabinet as the first record: the MSCF a signature scan would find first
    let engine = smscf::build(&CabinetSpec::mszip(vec![CabFile {
        name: "IKernel.dll".into(),
        data: b"MZ engine".to_vec(),
    }]));
    // a setup program carrying a stray `ISc(` volume signature before data1.cab: the reference tools' extractor
    // numbered volumes by signature scan and shifted every one (271 archive installers)
    let mut stray = b"MZ setup ".to_vec();
    stray.extend_from_slice(b"ISc(\x00\x70\x00\x01\x00\x00\x00\x00\x00\x02\x00\x00\x00\x00\x00\x00");
    stray.extend_from_slice(&[0u8; 64]);
    let mut records = vec![
        Record::disk1("setup.exe", stray),
        Record::disk1("engine32.cab", engine.bytes),
    ];
    records.extend(launcher::media(&set).into_iter().map(|(n, d)| Record::disk1(&n, d)));
    let overlay = launcher::plain(&records);
    let pe = spe::build(&PeSpec::launcher(overlay.clone()));
    assert_eq!(claims(&pe.bytes)[0], PE);
    assert_eq!(claims(&overlay), vec![IS_PLAIN], "no MSCF, no family A");
    let c = open(&PlainFormat(Charset::Ansi), &overlay).unwrap();
    assert_eq!(c.checks()[0].kind, CheckKind::ChainToEof);
    assert_eq!(c.checks()[0].verdict, Verdict::Pass);
    let r = chunks::reader(c.as_ref());
    let d = DefaultCtx::default();
    let media: Vec<(String, Vec<u8>)> = r
        .all(&d.ctx())
        .into_iter()
        .map(|(n, b)| (n.rsplit('\\').next().unwrap().to_owned(), b.unwrap()))
        .collect();
    // volumes bound by record name: the stray signature changes nothing
    let set_c = IscSetFormat
        .open_set(
            &Members::new(media, Vec::new()),
            &Candidate::new(ISC, 90, ProbeFit::Exact),
            &d.ctx(),
        )
        .unwrap();
    check_rich_set(&spec, set_c.as_ref());
    // B′
    let w = launcher::plainw(&records);
    assert_eq!(claims(&w), vec![IS_PLAINW]);
    let c = open(&PlainFormat(Charset::Wide), &w).unwrap();
    assert_eq!(names(c.as_ref())[..2], ["Disk1/setup.exe", "Disk1/engine32.cab"]);
    assert_eq!(c.checks()[0].verdict, Verdict::Pass);
}

#[test]
fn a_truncated_or_zero_filled_chain_is_reported() {
    let records = vec![
        Record::disk1("setup.ini", b"[Startup]".to_vec()),
        Record::disk1("data2.cab", vec![0x5A; 5000]),
    ];
    let full = launcher::plain(&records);
    let cut = &full[..full.len() - 100];
    let c = open(&PlainFormat(Charset::Ansi), cut).unwrap();
    // the record cut short is listed with the bytes present, its damage marked
    assert_eq!(c.entries().len(), 2);
    assert_eq!(c.entries()[1].len, Some(4900));
    assert!(
        c.entries()[1]
            .checks
            .iter()
            .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
    );
    assert_eq!(
        chunks::reader(c.as_ref())
            .entry(1, &DefaultCtx::default().ctx())
            .unwrap(),
        vec![0x5A; 4900]
    );
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    assert_eq!(c.checks()[0].verdict, Verdict::Fail);
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "IS0101"));
    let mut padded = full.clone();
    padded.extend_from_slice(&[0u8; 4096]);
    let c = open(&PlainFormat(Charset::Ansi), &padded).unwrap();
    assert_eq!(c.entries().len(), 2);
    assert_eq!(c.checks()[0].verdict, Verdict::Fail);
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "IS0102"));
}

// ---- MS-CAB ------------------------------------------------------------------------------------------------------

fn cab_files(seed: u64) -> Vec<CabFile> {
    let mut r = Rng::seeded(seed);
    vec![
        CabFile {
            name: "\\Disk1\\setup.ini".into(),
            data: r.text(900),
        },
        CabFile {
            name: "\\Disk1\\data2.cab".into(),
            data: r.text(150_000),
        },
        CabFile {
            name: "\\Disk1\\data1.hdr".into(),
            data: r.bytes(7_000),
        },
    ]
}

/// Every member's name and bytes (or the error reading it).
type Listing = Vec<(String, Result<Vec<u8>, Error>)>;

fn read_cab(bytes: &[u8]) -> (Box<dyn Container>, Listing) {
    let c = open(&MscfFormat, bytes).unwrap();
    let got = {
        let r = chunks::reader(c.as_ref());
        r.all(&DefaultCtx::default().ctx())
    };
    (c, got)
}

#[test]
fn cabinets_decode_stored_and_mszip_folders_with_the_window_carried() {
    let files = cab_files(20);
    for compression in [
        Compression::Stored,
        Compression::Mszip(ngfxe_testkit::synth::mszip::BlockCoding::Fixed),
        Compression::Mszip(ngfxe_testkit::synth::mszip::BlockCoding::Alternate),
    ] {
        let cab = smscf::build(&CabinetSpec {
            compression,
            ..CabinetSpec::mszip(files.clone())
        });
        assert_eq!(claims(&cab.bytes)[0], MSCF);
        let (c, got) = read_cab(&cab.bytes);
        assert_eq!(c.outcome(), Outcome::Supported);
        for (f, (n, b)) in files.iter().zip(got) {
            assert_eq!(n, f.name);
            assert_eq!(b.unwrap(), f.data, "{compression:?}");
        }
    }
}

#[test]
fn a_bad_cfdata_block_is_a_warning_on_the_members_it_feeds_and_they_still_read() {
    let files = cab_files(21);
    let mut cab = smscf::build(&CabinetSpec {
        compression: Compression::Stored,
        ..CabinetSpec::mszip(files.clone())
    });
    cab.corrupt_payload(3);
    let (c, got) = read_cab(&cab.bytes);
    assert!(
        c.checks()
            .iter()
            .any(|k| k.kind == CheckKind::CfData && k.verdict == Verdict::Fail)
    );
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "CAB0104"));
    // block 3 of 32 KiB blocks lies in data2.cab: that member carries the failed check, the others none
    assert!(c.entries()[1].checks.iter().any(|k| k.kind == CheckKind::CfData));
    assert!(c.entries()[0].checks.is_empty());
    assert!(got[1].1.is_ok(), "the member is emitted, not refused");
    assert_eq!(got[0].1.as_ref().unwrap(), &files[0].data);
}

#[test]
fn a_bad_ck_or_a_cut_cabinet_salvages_the_members_before_it() {
    // five 32 KiB blocks: data2.cab ends inside block 3, data1.hdr runs into the last block
    let mut r = Rng::seeded(22);
    let files = vec![
        CabFile {
            name: r"\Disk1\setup.ini".into(),
            data: r.text(900),
        },
        CabFile {
            name: r"\Disk1\data2.cab".into(),
            data: r.text(100_000),
        },
        CabFile {
            name: r"\Disk1\data1.hdr".into(),
            data: r.bytes(40_000),
        },
    ];
    let mut cab = smscf::build(&CabinetSpec::mszip(files.clone()));
    let last = cab.blocks.len() - 1;
    cab.break_signature(last);
    let (c, got) = read_cab(&cab.bytes);
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "CAB0105"));
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
    assert_eq!(got[0].1.as_ref().unwrap(), &files[0].data);
    assert_eq!(got[1].1.as_ref().unwrap(), &files[1].data);
    // data1.hdr runs into the bad block: listed with its decoded part (the four good 32 KiB blocks), marked
    let decoded = 4 * 32768 - (900 + 100_000);
    assert_eq!(got.len(), 3);
    assert_eq!(got[2].1.as_ref().unwrap().as_slice(), &files[2].data[..decoded]);
    assert!(
        c.entries()[2]
            .checks
            .iter()
            .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
    );
    assert!(c.entries()[..2].iter().all(|e| e.checks.is_empty()));
    // a download cut inside the last block: the same salvage, reported as truncation
    let mut cut = smscf::build(&CabinetSpec::mszip(files.clone()));
    let at = cut.blocks[last].offset + 20;
    cut.truncate(at);
    assert_eq!(probe(&MscfFormat, &cut.bytes)[0].fit, ProbeFit::Truncated);
    let (c, got) = read_cab(&cut.bytes);
    assert!(c.diagnostics().iter().any(|d| d.code.to_string() == "CAB0101"));
    assert!(
        c.checks()
            .iter()
            .any(|k| k.kind == CheckKind::ChainToEof && k.verdict == Verdict::Fail)
    );
    assert_eq!(got.len(), 3);
    assert_eq!(got[2].1.as_ref().unwrap().as_slice(), &files[2].data[..decoded]);
    // the family-A wrapper reports the same cut through ScgCabSize (the truncated RH-20 DP 4.1's shape)
    let pe = spe::build(&PeSpec::launcher(pftw::overlay(
        &smscf::build(&CabinetSpec::mszip(files)).bytes,
    )));
    let overlay = &pe.bytes[pe.overlay_offset..pe.bytes.len() - 5000];
    assert_eq!(probe(&PftwFormat, overlay)[0].fit, ProbeFit::Truncated);
    let c = open(&PftwFormat, overlay).unwrap();
    assert!(
        c.checks()
            .iter()
            .any(|k| k.kind == CheckKind::ScgCabSize && k.verdict == Verdict::Fail)
    );
    assert!(matches!(c.outcome(), Outcome::Partial { .. }));
}

#[test]
fn a_cabinet_parses_standalone_and_at_an_offset() {
    let files = cab_files(23);
    let cab = smscf::build(&CabinetSpec::mszip(files.clone()));
    let mut shifted = vec![0xEEu8; 777];
    shifted.extend_from_slice(&cab.bytes);
    let d = DefaultCtx::default();
    let parsed = Cabinet::open(&Memory::source(shifted), 777, &d.ctx()).unwrap();
    assert_eq!(parsed.base(), 777);
    assert_eq!(parsed.files.len(), 3);
    assert_eq!(parsed.header.set_id, 12345);
    let c = CabContainer::new(parsed);
    let r = chunks::reader(&c);
    assert_eq!(r.entry(2, &d.ctx()).unwrap(), files[2].data);
}

// ---- digests of the fixtures (a changed builder or parser moves them) ------------------------------------------

#[test]
fn the_rich_set_md5s_match_their_data() {
    let (spec, set) = rich_set(Some(60_000));
    let d = DefaultCtx::default();
    let cab = IsCabinet::open(&set.header, volumes(&set), &d.ctx()).unwrap();
    for i in 0..cab.entries().len() {
        let fd = cab.entry_descriptor(i).unwrap();
        let file = &spec.files[fd.index as usize];
        let want = ngfxe_digest::md5(&file.data);
        assert_eq!(fd.md5, Some(want));
        assert_eq!(file.link, Link::None, "an entry's descriptor is a chain head");
    }
}
