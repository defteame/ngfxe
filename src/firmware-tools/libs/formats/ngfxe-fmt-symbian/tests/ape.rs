// SPDX-License-Identifier: MPL-2.0

//! `symbian.ape-image` on synthetic images: stored and deflated, padded as a partition is; each sum's check; a header cut
//! short, of another compression, of a wrong sum.

use miniz_oxide::deflate::compress_to_vec;
use ngfxe_bytes::{Memory, NoDrive};
use ngfxe_digest::sum::adler32;
use ngfxe_fmt_symbian::ape::{APE_IMAGE, ApeHeader, ApeImageFormat, HEADER_LEN, MAGIC};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::entry::EntrySource;
use ngfxe_fw_core::format::{Format, ProbeFit};
use ngfxe_fw_core::integrity::{CheckKind, Verdict};
use ngfxe_testkit::{Rng, fw};

/// An image as a partition holds it: the header, the stored bytes, `0xFF` to a whole 16 KiB.
fn partition(image: &[u8], deflated: bool) -> Vec<u8> {
    let stored = if deflated {
        compress_to_vec(image, 6)
    } else {
        image.to_vec()
    };
    let mut h = Vec::new();
    for w in [
        MAGIC,
        0,
        adler32(image),
        image.len() as u32,
        u32::from(deflated),
        adler32(&stored),
        stored.len() as u32,
        0x1060_0000,
        0x1060_0004,
    ] {
        h.extend_from_slice(&w.to_le_bytes());
    }
    h.extend_from_slice(b"V05.22.07\0\0\0\0\0\0\0\0\0\0\0");
    assert_eq!(h.len(), HEADER_LEN);
    let sum = adler32(&h);
    h[4..8].copy_from_slice(&sum.to_le_bytes());
    h.extend_from_slice(&stored);
    h.resize(h.len().next_multiple_of(0x4000), 0xFF);
    h
}

/// The one entry's bytes, and the checks.
fn open(b: &[u8]) -> (Vec<u8>, Vec<(CheckKind, Verdict)>) {
    let d = DefaultCtx::default();
    let c = fw::probe(&ApeImageFormat, &fw::head_only(b, None)).remove(0);
    assert_eq!(c.format, APE_IMAGE);
    let c = ApeImageFormat.open(&Memory::source(b.to_vec()), &c, &d.ctx()).unwrap();
    assert_eq!(c.entries().len(), 1);
    let checks = c.checks().iter().map(|k| (k.kind, k.verdict)).collect();
    let (src, _) = c.open_entry(0, &d.ctx()).unwrap();
    let bytes = match src {
        EntrySource::Bytes(s) => {
            let mut v = vec![0; s.len() as usize];
            s.read_exact_at(0, &mut v).unwrap();
            v
        }
        EntrySource::Stream(mut s) => {
            let mut p = s.factory.build(&NoDrive).unwrap();
            let mut v = Vec::new();
            while p
                .produce(
                    &mut |b| {
                        v.extend_from_slice(b);
                        Ok(())
                    },
                    &NoDrive,
                )
                .unwrap()
                == ngfxe_fw_core::entry::Produced::More
            {}
            assert_eq!(v.len() as u64, s.len);
            v
        }
        _ => panic!("another source"),
    };
    (bytes, checks)
}

#[test]
fn an_image_reads_as_it_was_stored_or_inflated() {
    let mut r = Rng::seeded(7);
    let mut image = r.bytes(5000);
    image.resize(70_000, 0x5A);
    for deflated in [false, true] {
        let p = partition(&image, deflated);
        let h = ApeHeader::parse(&p).unwrap();
        assert_eq!(
            (h.load, h.entry, h.version.as_str()),
            (0x1060_0000, 0x1060_0004, "V05.22.07")
        );
        assert_eq!((h.header_good, h.deflated, h.size), (true, deflated, 70_000));
        let (bytes, checks) = open(&p);
        assert!(bytes == image, "deflated: {deflated}");
        assert_eq!(
            checks,
            [
                (CheckKind::ApeHeaderAdler, Verdict::Pass),
                (CheckKind::ApeDataAdler, Verdict::Pass)
            ]
        );
    }
}

#[test]
fn an_image_is_taken_out_of_its_partition_whole_or_its_first_bytes() {
    let mut r = Rng::seeded(8);
    let mut image = r.bytes(5000);
    image.resize(200_000, 0x5A);
    for deflated in [false, true] {
        let p = partition(&image, deflated);
        let h = ApeHeader::parse(&p).unwrap();
        assert!(*h.image(&p).unwrap() == image, "deflated: {deflated}");
        for most in [0, 1, 4999, 70_000, 200_000] {
            assert!(
                *h.first(&p, most).unwrap() == image[..most],
                "{most}, deflated: {deflated}"
            );
        }
        assert_eq!(h.first(&p, 1 << 30).unwrap().len(), image.len());
        // cut off in what is stored, and another image than the header's
        assert_eq!((h.image(&p[..HEADER_LEN + 40]), h.first(&[], 4)), (None, None));
        let mut other = h.clone();
        other.image_sum ^= 1;
        assert_eq!(other.image(&p), None);
        other = h.clone();
        other.size += 1;
        assert_eq!(other.image(&p), None);
    }
    // what is stored is no stream
    let mut p = partition(&image, true);
    let h = ApeHeader::parse(&p).unwrap();
    p[HEADER_LEN..][..64].fill(0xFF);
    assert_eq!((h.image(&p), h.first(&p, 100)), (None, None));
}

#[test]
fn each_sum_has_its_own_check() {
    let good = partition(&[7; 300], false);
    let mut p = good.clone();
    p[0x1C] ^= 1;
    assert_eq!(open(&p).1[0].1, Verdict::Fail);
    let mut p = good.clone();
    p[HEADER_LEN + 9] ^= 1;
    let (_, checks) = open(&p);
    assert_eq!((checks[0].1, checks[1].1), (Verdict::Pass, Verdict::Fail));
}

#[test]
fn what_is_no_header_is_not_claimed() {
    let good = partition(&[7; 300], true);
    assert!(ApeHeader::parse(&good[..HEADER_LEN - 1]).is_none());
    let mut other = good.clone();
    other[0x10] = 2;
    assert!(ApeHeader::parse(&other).is_none());
    let mut other = good.clone();
    other[0] ^= 1;
    assert!(fw::probe(&ApeImageFormat, &fw::head_only(&other, None)).is_empty());
    let cut = &good[..HEADER_LEN + 4];
    assert_eq!(
        fw::probe(&ApeImageFormat, &fw::head_only(cut, None))[0].fit,
        ProbeFit::Truncated
    );
}
