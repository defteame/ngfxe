// SPDX-License-Identifier: MPL-2.0

//! The data package formats on synthetic inputs from the testkit's builders (which share no code with the parsers):
//! `.dpc` archives with every measured dictionary, solid-stream windows, the exact total (no spurious byte, no short
//! success), damaged directories and streams; the manifests through the registry's probes. The prior tools' defects as
//! regressions: the prior extractor's refusal of non-default properties, liblzma's unbounded `FORMAT_ALONE` decode
//! and lzma-rust2's lost tail.

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_dp::dpc::{DpcContainer, DpcFormat, parse_directory};
use ngfxe_fmt_dp::ids::{DPC, PRODUCT_CODE_INI, PRODUCT_TYPE_INI};
use ngfxe_fmt_dp::manifest::{ProductCodeIniFormat, ProductTypeIniFormat};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Candidate, Container, Format};
use ngfxe_fw_core::{CheckKind, Error, Limits, Verdict};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::dpc::{Member, build};

fn probe(f: &dyn Format, b: &[u8], name: Option<&str>) -> Vec<Candidate> {
    fw::probe(f, &fw::head_only(b, name))
}

/// The whole solid stream, as the VFS materialises a shared stream.
fn stream(c: &DpcContainer) -> Result<Vec<u8>, Error> {
    let d = DefaultCtx::default();
    fw::drain(c.shared_stream(0, &d.ctx())?)
}

fn members(seed: u64) -> Vec<Member> {
    let mut r = Rng::seeded(seed);
    vec![
        Member {
            name: "0510966.ini".into(),
            data: r.text(900),
        },
        Member {
            name: "c&c_nodm.bin".into(),
            data: Vec::new(),
        },
        Member {
            name: "rm-3704.400".into(),
            data: r.bytes(2_500_000),
        },
        Member {
            name: "rm-3704.40c".into(),
            data: r.text(300_000),
        },
    ]
}

#[test]
fn every_measured_dictionary_decodes_to_exact_member_windows() {
    let m = members(1);
    for dict in [8u32 << 20, 16 << 20, 32 << 20, 64 << 20] {
        let d = build(&m, dict);
        let c = probe(&DpcFormat, &d.bytes, Some("flashfiles.dpc"));
        assert_eq!(c[0].format, DPC);
        assert_eq!(c[0].confidence, 90);
        let ctx = DefaultCtx::default();
        let src: Source = Memory::source(d.bytes.clone());
        let dpc = DpcContainer::open(&src, &ctx.ctx()).unwrap();
        assert_eq!(
            dpc.directory().props.dict_size,
            dict,
            "the properties come from the header"
        );
        assert_eq!(dpc.directory().total, d.total);
        assert!(
            dpc.checks()
                .iter()
                .any(|k| k.kind == CheckKind::DpcDirectory && k.verdict == Verdict::Pass)
        );
        let all = stream(&dpc).unwrap();
        assert_eq!(all.len() as u64, d.total, "exactly the directory's total");
        for (i, want) in m.iter().enumerate() {
            let (es, _) = dpc.open_entry(i, &ctx.ctx()).unwrap();
            let EntrySource::Shared { stream: 0, offset, len } = es else {
                panic!("a member is a window of the one stream");
            };
            assert_eq!(
                &all[offset as usize..(offset + len) as usize],
                want.data.as_slice(),
                "{}",
                want.name
            );
        }
    }
}

#[test]
fn trailing_bytes_are_not_output_and_a_short_stream_is_an_error() {
    let m = members(2);
    let d = build(&m, 8 << 20);
    let ctx = DefaultCtx::default();
    // bytes after the stream (liblzma's FORMAT_ALONE decodes past the end: one spurious byte on 33 archives)
    let mut padded = d.bytes.clone();
    padded.extend_from_slice(&[0x00, 0x11, 0x22, 0x33]);
    let c = DpcContainer::open(&Memory::source(padded), &ctx.ctx()).unwrap();
    assert_eq!(stream(&c).unwrap().len() as u64, d.total);
    // a stream cut short: an error, never a short success (lzma-rust2 with an unknown size loses the tail)
    let cut = d.bytes[..d.bytes.len() - 2_000].to_vec();
    let c = DpcContainer::open(&Memory::source(cut), &ctx.ctx()).unwrap();
    assert!(stream(&c).is_err());
}

#[test]
fn damaged_directories_are_refused_with_the_field() {
    let d = build(&members(3), 8 << 20);
    let l = Limits::desktop();
    let at = 9 + 4 + "0510966.ini".len();
    let mut reserved = d.bytes.clone();
    reserved[at] = 1;
    assert!(matches!(
        parse_directory(&reserved, d.bytes.len() as u64, &l),
        Err(Error::Format { .. })
    ));
    let mut name = d.bytes.clone();
    name[9 + 4] = 0x07;
    assert!(parse_directory(&name, d.bytes.len() as u64, &l).is_err());
    let mut count = d.bytes.clone();
    count[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(parse_directory(&count, d.bytes.len() as u64, &l).is_err());
    // a head that ends inside the directory asks for more
    assert_eq!(parse_directory(&d.bytes[..20], d.bytes.len() as u64, &l).unwrap(), None);
    // a 7z-format .dpc is archive.7z's, not this format's
    assert!(probe(&DpcFormat, b"7z\xBC\xAF\x27\x1C\x00\x04rest of a 7z archive", None).is_empty());
    // a declared total far above the expansion limit is refused at open
    let mut huge = d.bytes.clone();
    let size_at = 9 + 4 + "0510966.ini".len() + 4;
    huge[size_at..size_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let ctx = DefaultCtx::with_limits(Limits {
        expansion_error: 10,
        ..Limits::desktop()
    });
    assert!(matches!(
        DpcContainer::open(&Memory::source(huge), &ctx.ctx()),
        Err(Error::Limit { .. })
    ));
}

#[test]
fn manifests_are_recognised_and_open() {
    let t = b"[ProductInfo]\r\nProductType=RM-37\r\n[Flashing]\r\nImageFile=NONE\r\nPPMFile=?\r\nContentFile=?\r\n";
    let c = b"[ProductInfo]\r\nProductType=RM-37\r\nPpmId=rm-3704.40c\r\nDescription=Euro-C\r\n[Flashing]\r\nImageFile=rm-3704.400\r\n";
    assert_eq!(
        probe(&ProductTypeIniFormat, t, Some("rm_37.ini"))[0].format,
        PRODUCT_TYPE_INI
    );
    assert!(probe(&ProductCodeIniFormat, t, Some("rm_37.ini")).is_empty());
    let got = probe(&ProductCodeIniFormat, c, Some("0516165.ini"));
    assert_eq!((got[0].format, got[0].confidence), (PRODUCT_CODE_INI, 85));
    assert!(probe(&ProductTypeIniFormat, c, Some("0516165.ini")).is_empty());
    let ctx = DefaultCtx::default();
    let m = ProductCodeIniFormat
        .open(&Memory::source(c.to_vec()), &got[0], &ctx.ctx())
        .unwrap();
    assert!(m.outcome().is_supported());
    let code = ngfxe_fmt_dp::manifest::ProductCodeIni::from_ini(&ngfxe_fmt_dp::ini::Ini::parse(c)).unwrap();
    assert_eq!(
        (code.product_type.as_deref(), code.ppm_id.as_deref()),
        (Some("RM-37"), Some("rm-3704.40c"))
    );
    // binary data is not an INI
    assert!(probe(&ProductTypeIniFormat, b"MZ\x90\x00\x03\x00\x00\x00", None).is_empty());
}
