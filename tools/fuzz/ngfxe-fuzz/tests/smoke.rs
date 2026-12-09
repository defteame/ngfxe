// SPDX-License-Identifier: MPL-2.0

//! The stable fuzz smoke (the `fast` tier, `CONTRIBUTING.md#the-gate`): every harness of `ngfxe_fuzz::TARGETS` fed
//! its seeds and then `NGFXE_FUZZ_SMOKE_N` inputs (default 2,000) generated from them — bit flips, interesting bytes
//! and words, insertions, deletions, truncations, duplications, splices of two seeds, separators, and plain random
//! bytes — from `NGFXE_TEST_SEED` (the test kit's `Rng`; a fixed default), so a run is reproducible. One trial per
//! harness, so that under nextest a crash that aborts the process (an allocation failure, a stack overflow) is named by
//! its harness. A panic fails the trial with the input's length, its first bytes and the file it was kept in
//! (`target/fuzz-smoke/`, outside the tracked tree; the inputs are synthetic).
//!
//! The same harnesses are libFuzzer's targets (`tools/fuzz/ngfxe-fuzz-targets/`), made from [`TARGETS`] by
//! `tests/fuzz_targets.rs`.
//!
//! **Allocations are watched as libFuzzer watches them.** A recording global allocator (`smoke/recorder.rs`, the
//! smoke's one module with `unsafe`) serves every request unchanged and keeps, per thread, the largest one and the most
//! held at once; a harness that asks for more than [`ALLOC_LIMIT`] in one request — libFuzzer's default
//! `-malloc_limit_mb`, 2,048 MiB — fails its trial, even where the operating system would have granted it lazily (Windows
//! commits zeroed memory without touching it; nothing else would notice), and so does one that holds more than
//! [`HELD_LIMIT`] in however many pieces. A finding the smoke has made is pinned in [`KNOWN_ALLOCATIONS`] with its
//! minimal input, which must still reproduce it: the day a fix lands, the trial says so and the entry goes. A fixed one
//! stays in [`FIXED_ALLOCATIONS`], its input held to the limit, or to less where the finding was smaller.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use libtest_mimic::{Arguments, Failed, Trial};
use ngfxe_fuzz::{TARGETS, Target};
use ngfxe_testkit::Rng;

#[path = "smoke/recorder.rs"]
mod recorder;

use recorder::asked_by;

/// The largest input the smoke builds: the largest seed, with a little room.
const MAX_INPUT: usize = 320 * 1024;

/// The largest single allocation a harness may request: libFuzzer's default `-malloc_limit_mb` (its `-rss_limit_mb`).
const ALLOC_LIMIT: usize = 2048 << 20;

/// The most a harness may hold at once: many times what any input needs, and a quarter of what the desktop's files helper
/// is given.
const HELD_LIMIT: usize = 256 << 20;

/// An LST1 header declaring one region of 0xFFFF_FFF0 bytes with its bytes present, and none of them: 52 bytes.
fn lst1_region_bomb() -> Vec<u8> {
    let mut d = b"LST1".to_vec();
    d.extend_from_slice(&1u32.to_le_bytes());
    let mut desc = [0u8; 44];
    desc[4..8].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    desc[8..12].copy_from_slice(&1u32.to_le_bytes());
    desc[20..24].copy_from_slice(&1u32.to_le_bytes());
    d.extend_from_slice(&desc);
    d
}

/// A one-page SQLite database whose only table-leaf cell declares a payload of about 2^62 bytes: 512 bytes.
fn ia_meta_payload_bomb() -> Vec<u8> {
    let mut d = vec![0u8; 512];
    d[..16].copy_from_slice(b"SQLite format 3\0");
    d[16..18].copy_from_slice(&512u16.to_be_bytes());
    d[18] = 1;
    d[19] = 1;
    d[28..32].copy_from_slice(&1u32.to_be_bytes());
    // page 1's b-tree header after the database header: a table leaf with one cell, its pointer, the cell
    d[100] = 0x0D;
    d[103..105].copy_from_slice(&1u16.to_be_bytes());
    d[105..107].copy_from_slice(&256u16.to_be_bytes());
    d[108..110].copy_from_slice(&256u16.to_be_bytes());
    d[256..265].copy_from_slice(&[0xBF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    d[265] = 0x01;
    d
}

/// An XLP3 profile's header counting 2^32 - 1 entries, and none of them: 8 bytes.
fn xlp3_count_bomb() -> Vec<u8> {
    let mut d = b"XLP3".to_vec();
    d.extend_from_slice(&u32::MAX.to_le_bytes());
    d
}

/// A TIFF of one pixel claiming 3 << 30 samples, and none of them, behind the skin harness's picture selector: 87 bytes.
fn tiff_samples_bomb() -> Vec<u8> {
    let mut d = vec![5u8];
    d.extend_from_slice(b"II*\0");
    d.extend_from_slice(&8u32.to_le_bytes());
    // (tag, type, count, value): the width, the height, no compression, RGB, the strip's offset, the samples a pixel,
    // the strip's size
    let entries: [(u16, u16, u32, u32); 7] = [
        (256, 4, 1, 1),
        (257, 4, 1, 1),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 0),
        (277, 4, 1, 3 << 30),
        (279, 4, 1, 0),
    ];
    d.extend_from_slice(&7u16.to_le_bytes());
    for (tag, kind, count, value) in entries {
        d.extend_from_slice(&tag.to_le_bytes());
        d.extend_from_slice(&kind.to_le_bytes());
        d.extend_from_slice(&count.to_le_bytes());
        d.extend_from_slice(&value.to_le_bytes());
    }
    d.extend_from_slice(&0u32.to_le_bytes());
    d
}

/// A finding of this smoke, pinned: the harness, what it is, a minimal input that must still produce it, and, once
/// fixed, the most that input may ask for in one request ([`ALLOC_LIMIT`], or less for a finding below it) and may hold at
/// once ([`HELD_LIMIT`], or less).
struct Known {
    harness: &'static str,
    finding: &'static str,
    input: fn() -> Vec<u8>,
    most: usize,
    held: usize,
}

/// The pinned allocation findings.
const KNOWN_ALLOCATIONS: &[Known] = &[];

/// The allocation findings fixed since: each input must stay within the limit.
const FIXED_ALLOCATIONS: &[Known] = &[
    Known {
        harness: "lst1",
        finding: "ngfxe_cpu_arm::lst1::Lst1Reader::open allocated a region's declared size (a u32 of the input) \
                  before reading the region's bytes: 52 bytes of input asked for 4 GiB (fixed: the bytes are taken a \
                  chunk at a time)",
        input: lst1_region_bomb,
        most: ALLOC_LIMIT,
        held: HELD_LIMIT,
    },
    Known {
        harness: "archive",
        finding: "ngfxe_fmt_archive::ia_meta's cell reader reserved a cell's declared payload length (a varint of \
                  the input) before reading it: 1,698 bytes asked for about 2^62, and AddressSanitizer aborted (found \
                  by libFuzzer; fixed: a payload longer than the file is refused first)",
        input: ia_meta_payload_bomb,
        most: ALLOC_LIMIT,
        held: HELD_LIMIT,
    },
    Known {
        harness: "xlat_profile",
        finding: "the profile reader reserved room for its header's count before reading: 8 bytes asked for 96 MiB \
                  (fixed: bounded by the bytes left)",
        input: xlp3_count_bomb,
        most: 1 << 20,
        held: HELD_LIMIT,
    },
    Known {
        harness: "skin",
        finding: "ngfxe_skin::picture::tiff made room for a picture's samples as its tags count them before reading \
                  one: a 159-byte TIFF the smoke made asked for 2,941,390,848 bytes, this one-pixel TIFF of 3 << 30 \
                  samples 3 GiB (fixed: a count of samples the file cannot hold, an uncompressed TIFF's, is refused \
                  first)",
        input: tiff_samples_bomb,
        most: ALLOC_LIMIT,
        held: HELD_LIMIT,
    },
    Known {
        harness: "fat",
        finding: "ngfxe_fmt_fat kept every folder's whole chain of clusters, one by one: 8,000 folders that name one \
                  chain held over 2 GiB from under 300 KB of input, in small pieces (fixed: a folder's chain is followed \
                  when the folder is read, its neighbours joined, and no more clusters in all than the volume has)",
        input: ngfxe_fuzz::seeds::folders_of_one_chain,
        most: ALLOC_LIMIT,
        held: 16 << 20,
    },
    Known {
        harness: "pm",
        finding: "ngfxe_fmt_pm's scan read a page each time the page table names it, with its findings as texts: an image \
                  of 128 KiB whose table names one page 500 times held over 450 MiB (fixed: a page is read once)",
        input: ngfxe_fuzz::seeds::one_page_named_often,
        most: ALLOC_LIMIT,
        held: 16 << 20,
    },
];

fn iterations() -> usize {
    std::env::var("NGFXE_FUZZ_SMOKE_N")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(2_000)
}

/// The run's seed: `NGFXE_TEST_SEED` read as every other test reads it (the kit's rule: decimal or `0x` hex).
fn base_seed() -> u64 {
    Rng::seed_from_env(0x6E67_6678_6675_7A7A)
}

/// FNV-1a of a name: each harness its own stream from the one seed.
fn fnv(s: &[u8]) -> u64 {
    ngfxe_digest::fnv::fnv1a64_of(s)
}

const BYTES: [u8; 8] = [0x00, 0xFF, 0x7F, 0x80, 0x01, 0xFE, 0x20, 0x30];
const WORDS: [u32; 8] = [0, 1, 0x7F, 0x80, 0xFFFF, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF];
const SEPARATORS: [u8; 8] = [0, b'\n', b',', b':', b'=', b' ', b'"', b'!'];

fn below(r: &mut Rng, n: usize) -> usize {
    if n == 0 { 0 } else { r.below(n as u64) as usize }
}

/// One mutation of `v` (other seeds are there to splice with).
fn mutate(r: &mut Rng, v: &mut Vec<u8>, seeds: &[Vec<u8>]) {
    let len = v.len();
    match r.below(11) {
        0 if len > 0 => {
            let i = below(r, len);
            v[i] ^= 1 << r.below(8);
        }
        1 if len > 0 => {
            let i = below(r, len);
            v[i] = BYTES[below(r, BYTES.len())];
        }
        2 if len >= 4 => {
            let i = below(r, len - 3);
            let w = WORDS[below(r, WORDS.len())];
            let b = if r.below(2) == 0 {
                w.to_le_bytes()
            } else {
                w.to_be_bytes()
            };
            v[i..i + 4].copy_from_slice(&b);
        }
        3 => {
            let i = below(r, len + 1);
            let n = 1 + below(r, 16);
            let fill = r.bytes(n);
            v.splice(i..i, fill);
        }
        4 if len > 0 => {
            let i = below(r, len);
            let n = 1 + below(r, (len - i).min(64));
            v.drain(i..i + n);
        }
        5 => {
            let keep = below(r, len + 1);
            v.truncate(keep);
        }
        6 if len > 0 => {
            let i = below(r, len);
            let n = 1 + below(r, (len - i).min(256));
            let chunk = v[i..i + n].to_vec();
            let at = below(r, len + 1);
            v.splice(at..at, chunk);
        }
        7 if !seeds.is_empty() => {
            let other = &seeds[below(r, seeds.len())];
            let cut = below(r, len + 1);
            let from = below(r, other.len() + 1);
            v.truncate(cut);
            v.extend_from_slice(&other[from..]);
        }
        8 => {
            let i = below(r, len + 1);
            v.insert(i, SEPARATORS[below(r, SEPARATORS.len())]);
        }
        9 if len > 0 => {
            let i = below(r, len);
            v[i] = b'0' + r.below(10) as u8;
        }
        _ if len > 0 => {
            let i = below(r, len);
            v[i] = r.u8();
        }
        _ => v.push(r.u8()),
    }
    v.truncate(MAX_INPUT);
}

/// The `i`-th input: random bytes one time in ten, else a seed mutated one to eight times.
fn input(r: &mut Rng, seeds: &[Vec<u8>]) -> Vec<u8> {
    if seeds.is_empty() || r.below(10) == 0 {
        let n = below(r, 512);
        return r.bytes(n);
    }
    let mut v = seeds[below(r, seeds.len())].clone();
    for _ in 0..1 + r.below(8) {
        mutate(r, &mut v, seeds);
    }
    v
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(a non-string panic)".to_owned())
}

/// Keeps a failing input where the report says (outside the tracked tree).
fn keep(name: &str, data: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/fuzz-smoke");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join(format!("{name}-{:016x}.bin", fnv(data)));
    let _ = std::fs::write(&f, data);
    f
}

fn head(data: &[u8]) -> String {
    data.iter().take(48).map(|b| format!("{b:02x}")).collect()
}

fn known(t: &Target) -> Option<&'static Known> {
    KNOWN_ALLOCATIONS.iter().find(|k| k.harness == t.name)
}

fn run_one(t: &Target, data: &[u8], what: &str) -> Result<(), Failed> {
    let mut outcome = Ok(());
    let asked = asked_by(|| outcome = catch_unwind(AssertUnwindSafe(|| (t.run)(data))));
    let largest = asked.largest;
    if let Err(p) = outcome {
        return Err(format!(
            "{} panicked on {what} ({} bytes, {}…): {}; the input is in {}",
            t.name,
            data.len(),
            head(data),
            panic_text(p.as_ref()),
            keep(t.name, data).display()
        )
        .into());
    }
    if largest > ALLOC_LIMIT && known(t).is_none() {
        return Err(format!(
            "{} asked for {largest} bytes in one allocation on {what} ({} bytes, {}…), over libFuzzer's {} MiB; the \
             input is in {}",
            t.name,
            data.len(),
            head(data),
            ALLOC_LIMIT >> 20,
            keep(t.name, data).display()
        )
        .into());
    }
    if asked.held > HELD_LIMIT && known(t).is_none() {
        return Err(format!(
            "{} held {} bytes at once on {what} ({} bytes, {}…), over {} MiB; the input is in {}",
            t.name,
            asked.held,
            data.len(),
            head(data),
            HELD_LIMIT >> 20,
            keep(t.name, data).display()
        )
        .into());
    }
    Ok(())
}

fn smoke(t: &'static Target) -> Result<(), Failed> {
    let seeds = (t.seeds)();
    if seeds.is_empty() {
        return Err(format!("{}: no seed", t.name).into());
    }
    if let Some(k) = known(t) {
        let bomb = (k.input)();
        let asked = asked_by(|| {
            let _ = catch_unwind(AssertUnwindSafe(|| (t.run)(&bomb)));
        });
        if asked.largest <= ALLOC_LIMIT && asked.held <= HELD_LIMIT {
            return Err(format!(
                "{}: the pinned finding no longer reproduces ({asked:?}) -- the fix has landed: remove it from \
                 KNOWN_ALLOCATIONS: {}",
                t.name, k.finding
            )
            .into());
        }
    }
    for k in FIXED_ALLOCATIONS.iter().filter(|k| k.harness == t.name) {
        let bomb = (k.input)();
        let asked = asked_by(|| {
            let _ = catch_unwind(AssertUnwindSafe(|| (t.run)(&bomb)));
        });
        if asked.largest > k.most || asked.held > k.held {
            return Err(format!(
                "{}: a fixed finding is back ({asked:?}, over its {} in one request and {} at once): {}",
                t.name, k.most, k.held, k.finding
            )
            .into());
        }
    }
    for (i, s) in seeds.iter().enumerate() {
        run_one(t, s, &format!("seed {i}"))?;
    }
    let seed = base_seed() ^ fnv(t.name.as_bytes());
    let mut r = Rng::seeded(seed);
    for i in 0..iterations() {
        let data = input(&mut r, &seeds);
        run_one(t, &data, &format!("input {i} of seed {seed:#x}"))?;
    }
    Ok(())
}

fn main() {
    let args = Arguments::from_args();
    let trials: Vec<Trial> = TARGETS.iter().map(|t| Trial::test(t.name, move || smoke(t))).collect();
    libtest_mimic::run(&args, trials).exit();
}
