// SPDX-License-Identifier: MPL-2.0

//! Hostile input never panics: valid synthetic installers are truncated and mutated at random, and every
//! format of the crate probes, opens, lists and reads the result under the fuzzing limits: family A and B launchers
//! down to the InstallShield set and every file read whole, lone cabinets, lone header volumes, InstallShield 5 sets,
//! and random bytes; and, in `self_extractors`, NE stubs and the self-extracting installers. Errors are fine; a panic,
//! a hang or an unbounded allocation is not.

#[path = "support/chunks.rs"]
mod chunks;
#[path = "hostile/self_extractors.rs"]
mod self_extractors;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_installer::isc::IsCabinet;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::format::Container;
use ngfxe_fw_core::{MemberId, OpCtx};
use ngfxe_testkit::Rng;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::isc::{IsFile, IsSet, IsSetSpec, build};
use ngfxe_testkit::synth::launcher;
use ngfxe_testkit::synth::mscf::{self as smscf, CabFile, CabinetSpec};
use proptest::prelude::*;

/// The largest entry the walk reads (hostile headers may declare more; the formats refuse or bound them).
const READ_MAX: u64 = 8 << 20;

fn small_set(seed: u64) -> IsSet {
    let mut r = Rng::seeded(seed);
    let files = vec![
        IsFile::new("a.ini", 0, r.text(600), true),
        IsFile::new("b.bin", 1, r.bytes(9_000), false),
        IsFile::new("c.fls", 1, r.text(40_000), true),
        IsFile::alias("d.ini", 0, 0),
    ];
    let mut spec = IsSetSpec::new(&["", "sub"], files);
    spec.volume_capacity = Some(20_000);
    build(&spec)
}

/// Everything the crate can do with `b`: probe with every format, open, list and read every entry (recursing into
/// overlays and cabinets), and assemble any InstallShield set found and read its files.
fn walk(b: &[u8], ctx: &OpCtx<'_>, depth: u32) {
    if depth > 3 {
        return;
    }
    let src: Source = Memory::source(b.to_vec());
    let p = fw::head_only(b, None);
    for f in ngfxe_fmt_installer::formats() {
        let mut cands = Vec::new();
        f.probe(&p, &mut cands);
        for c in cands {
            let Ok(container) = f.open(&src, &c, ctx) else {
                continue;
            };
            walk_container(container.as_ref(), ctx, depth);
        }
    }
    let _ = IsCabinet::open(b, Vec::new(), ctx);
}

fn walk_container(c: &dyn Container, ctx: &OpCtx<'_>, depth: u32) {
    let _ = (c.outcome(), c.checks().len(), c.diagnostics().len());
    for i in 0..c.views().len() {
        if let Ok(v) = c.open_view(i, None, ctx)
            && let Some(ngfxe_fw_core::entry::EntrySource::Bytes(s)) = v.source
            && let Ok(bytes) = fw::read_all(&s)
        {
            walk(&bytes, ctx, depth + 1);
        }
    }
    let r = chunks::reader(c);
    let mut media: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..c.entries().len() {
        if c.entries()[i].len.unwrap_or(0) > READ_MAX {
            continue;
        }
        if let Ok(bytes) = r.entry(i, ctx) {
            let name = c.entries()[i]
                .name
                .display()
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_lowercase();
            media.push((name, bytes));
        }
    }
    // an InstallShield set among the members
    if let Some(hdr) = media.iter().find(|m| m.0 == "data1.hdr") {
        let vols: Vec<(u32, Source, Option<MemberId>)> = (1..=8u32)
            .filter_map(|n| {
                media
                    .iter()
                    .find(|m| m.0 == format!("data{n}.cab"))
                    .map(|m| (n, Memory::source(m.1.clone()), None))
            })
            .collect();
        if let Ok(cab) = IsCabinet::open(&hdr.1, vols, ctx) {
            read_set(&cab);
        }
    }
    for (_, bytes) in media {
        walk(&bytes, ctx, depth + 1);
    }
}

/// Every file of `cab` no larger than [`READ_MAX`] read whole, as the VFS reads it.
fn read_set(cab: &IsCabinet) {
    for i in 0..cab.entries().len() {
        if cab.entry_descriptor(i).is_some_and(|f| f.expanded <= READ_MAX)
            && let Ok((es, _)) = cab.entry_source(i)
        {
            let _ = fw::drain_with(es, &chunks::inflate);
        }
    }
}

fn mutate(mut b: Vec<u8>, cut: usize, flips: &[(usize, u8)]) -> Vec<u8> {
    for &(at, x) in flips {
        if !b.is_empty() {
            let at = at % b.len();
            b[at] ^= x.max(1);
        }
    }
    let keep = if b.is_empty() { 0 } else { cut % (b.len() + 1) };
    b.truncate(keep.max(b.len() / 8));
    b
}

fn fuzz_ctx() -> DefaultCtx {
    DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn family_a_installers_mutated_never_panic(
        seed in 0u64..4,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
    ) {
        let pe = launcher::installer_a(&small_set(seed));
        let b = mutate(pe.bytes, cut, &flips);
        let d = fuzz_ctx();
        walk(&b, &d.ctx(), 0);
    }

    #[test]
    fn family_b_installers_mutated_never_panic(
        seed in 0u64..4,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
    ) {
        let pe = launcher::installer_b(&small_set(seed));
        let b = mutate(pe.bytes, cut, &flips);
        let d = fuzz_ctx();
        walk(&b, &d.ctx(), 0);
    }

    #[test]
    fn header_volumes_mutated_never_panic(
        seed in 0u64..4,
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 1..24),
        cut in any::<usize>(),
    ) {
        let set = small_set(seed);
        let hdr = mutate(set.header.clone(), cut, &flips);
        let d = fuzz_ctx();
        let vols: Vec<(u32, Source, Option<MemberId>)> = set
            .volumes
            .iter()
            .enumerate()
            .map(|(n, v)| (n as u32 + 1, Memory::source(v.clone()), None))
            .collect();
        if let Ok(cab) = IsCabinet::open(&hdr, vols, &d.ctx()) {
            read_set(&cab);
        }
    }

    #[test]
    fn data_volumes_mutated_never_panic(
        seed in 0u64..4,
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 1..24),
        which in 0usize..4,
    ) {
        let set = small_set(seed);
        let d = fuzz_ctx();
        let vols: Vec<(u32, Source, Option<MemberId>)> = set
            .volumes
            .iter()
            .enumerate()
            .map(|(n, v)| {
                let v = if n == which % set.volumes.len() { mutate(v.clone(), usize::MAX, &flips) } else { v.clone() };
                (n as u32 + 1, Memory::source(v), None)
            })
            .collect();
        if let Ok(cab) = IsCabinet::open(&set.header, vols, &d.ctx()) {
            read_set(&cab);
        }
    }

    #[test]
    fn cabinets_mutated_never_panic(
        seed in 0u64..4,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..16),
    ) {
        let mut r = Rng::seeded(seed);
        let cab = smscf::build(&CabinetSpec::mszip(vec![
            CabFile { name: "a".into(), data: r.text(30_000) },
            CabFile { name: "b".into(), data: r.bytes(50_000) },
        ]));
        let b = mutate(cab.bytes, cut, &flips);
        let d = fuzz_ctx();
        walk(&b, &d.ctx(), 0);
    }

    #[test]
    fn random_bytes_never_panic(b in prop::collection::vec(any::<u8>(), 0..4096), magic in 0usize..5) {
        // random bytes behind each magic the crate recognises
        let mut v = match magic {
            0 => b"MZ".to_vec(),
            1 => b"MSCF\0\0\0\0".to_vec(),
            2 => b"ISc(".to_vec(),
            3 => {
                let mut x = 5_500u32.to_le_bytes().to_vec();
                x.extend(ngfxe_testkit::synth::pftw::obfuscate(b"SCG\x01"));
                x
            }
            _ => Vec::new(),
        };
        v.extend(b);
        let d = fuzz_ctx();
        walk(&v, &d.ctx(), 0);
    }

    #[test]
    fn major_5_sets_mutated_never_panic(
        seed in 0u64..4,
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 1..16),
        in_header in any::<bool>(),
    ) {
        let mut r = Rng::seeded(seed);
        let files = vec![
            IsFile::new("a.nef", 0, r.text(25_000), true),
            IsFile::new("b.txt", 0, r.bytes(900), false),
        ];
        let mut spec = IsSetSpec::new(&[""], files);
        spec.version = 0x0100_5000;
        let set = build(&spec);
        let (hdr, vol) = if in_header {
            (mutate(set.header.clone(), usize::MAX, &flips), set.volumes[0].clone())
        } else {
            (set.header.clone(), mutate(set.volumes[0].clone(), usize::MAX, &flips))
        };
        let d = fuzz_ctx();
        let vols: Vec<(u32, Source, Option<MemberId>)> = vec![(1, Memory::source(vol), None)];
        if let Ok(cab) = IsCabinet::open(&hdr, vols, &d.ctx()) {
            for i in 0..cab.entries().len() {
                if cab.entry_descriptor(i).is_some_and(|f| f.expanded <= READ_MAX)
                    && let Ok((es, _)) = cab.entry_source(i)
                {
                    let _ = fw::drain_with(es, &chunks::inflate);
                }
            }
        }
    }
}
