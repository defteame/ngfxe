// SPDX-License-Identifier: MPL-2.0

//! The counts as the compiler reads them (`-Cprofile-use`): LLVM's indexed profile, version 7, the newest that is the
//! records and their summary alone (`llvm/include/llvm/ProfileData/InstrProfData.inc` and `InstrProfWriter.cpp`). Made
//! here, so that a build needs none of LLVM's programs, and the same counts make the same bytes everywhere.

use std::collections::BTreeMap;

/// A function's counts under its name: for each form of its code that was counted, the form's hash and a count for each
/// counter the compiler puts into it. Two builds of one function (a panic that unwinds, one that does not) are two.
pub(super) type Records = BTreeMap<String, Vec<(u64, Vec<u64>)>>;

const MAGIC: u64 = u64::from_le_bytes([0xff, b'l', b'p', b'r', b'o', b'f', b'i', 0x81]);
/// Version 7, and the bit that says that the counters are the optimiser's own and not a language's.
const VERSION: u64 = 7 | 1 << 56;
/// The shares of all counts, in millionths, the summary says the least count of: what is hot and what is cold is read
/// from them (`ProfileSummaryBuilder::DefaultCutoffs`).
const SHARES: [u64; 16] = [
    10_000, 100_000, 200_000, 300_000, 400_000, 500_000, 600_000, 700_000, 800_000, 900_000, 950_000, 990_000, 999_000,
    999_900, 999_990, 999_999,
];

/// `records` as the file.
pub(super) fn indexed(records: &Records) -> Vec<u8> {
    let mut out = Vec::new();
    let summary = summary(records);
    // magic, version, a word no longer used, the names' hash (0: MD5), where the table stands
    let head = 5 * 8 + 8 * summary.len();
    words(&mut out, &[MAGIC, VERSION, 0, 0, 0]);
    words(&mut out, &summary);
    debug_assert_eq!(out.len(), head);
    let size = if records.len() <= 2 {
        1
    } else {
        (records.len() * 4 / 3 + 1).next_power_of_two()
    };
    let mut buckets: Vec<Vec<(u64, &str)>> = vec![Vec::new(); size];
    for name in records.keys() {
        let md5 = ngfxe_digest::md5(name.as_bytes());
        let hash = u64::from_le_bytes(std::array::from_fn(|i| md5[i]));
        buckets[(hash % size as u64) as usize].push((hash, name));
    }
    let mut places = Vec::with_capacity(size);
    for b in &buckets {
        places.push(if b.is_empty() { 0 } else { out.len() as u64 });
        if b.is_empty() {
            continue;
        }
        out.extend((b.len() as u16).to_le_bytes());
        for (hash, name) in b {
            let mut data = Vec::new();
            for (form, counts) in &records[*name] {
                words(&mut data, &[*form, counts.len() as u64]);
                words(&mut data, counts);
                // no values seen: the size of this head, no kinds
                data.extend(8u32.to_le_bytes());
                data.extend(0u32.to_le_bytes());
            }
            words(&mut out, &[*hash, name.len() as u64, data.len() as u64]);
            out.extend(name.as_bytes());
            out.extend(data);
        }
    }
    out.resize(out.len().next_multiple_of(8), 0);
    let table = out.len() as u64;
    words(&mut out, &[size as u64, records.len() as u64]);
    words(&mut out, &places);
    out[4 * 8..5 * 8].copy_from_slice(&table.to_le_bytes());
    out
}

fn words(out: &mut Vec<u8>, w: &[u64]) {
    for x in w {
        out.extend(x.to_le_bytes());
    }
}

/// The summary: how many fields and shares it has, the fields, and for each share the least count in it and how many
/// counts are.
fn summary(records: &Records) -> Vec<u64> {
    let (mut functions, mut blocks, mut most_first, mut most, mut most_inner) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut total = 0u128;
    let mut times = BTreeMap::<u64, u64>::new();
    for (_, counts) in records.values().flatten() {
        functions += 1;
        for (i, &c) in counts.iter().enumerate() {
            blocks += 1;
            total += u128::from(c);
            most = most.max(c);
            *times.entry(c).or_default() += 1;
            let of = if i == 0 { &mut most_first } else { &mut most_inner };
            *of = (*of).max(c);
        }
    }
    let mut out = vec![6, SHARES.len() as u64, functions, blocks, most_first, most, most_inner];
    out.push(u64::try_from(total).unwrap_or(u64::MAX));
    let mut down = times.iter().rev();
    let (mut sum, mut seen, mut least) = (0u128, 0u64, 0u64);
    for share in SHARES {
        let want = total * u128::from(share) / 1_000_000;
        while sum < want {
            let Some((&count, &n)) = down.next() else { break };
            (least, seen) = (count, seen + n);
            sum += u128::from(count) * u128::from(n);
        }
        out.extend([share, least, seen]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Records, indexed};
    use ngfxe_testkit::scratch::TempDir;

    /// What the compiler says to a crate of the function `one`, laid out by `records`.
    fn said(records: &Records) -> String {
        let scratch = TempDir::new("counts-indexed").unwrap();
        let at = |f: &str| scratch.path().join(f);
        std::fs::write(
            at("lib.rs"),
            "#[unsafe(no_mangle)]\npub fn one(x: u32) -> u32 {\n    if x > 7 { x / 3 } else { 1 }\n}\n",
        )
        .unwrap();
        std::fs::write(at("a.profdata"), indexed(records)).unwrap();
        let out = std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--crate-type", "lib", "--edition", "2024", "-O", "--emit", "obj", "-o"])
            .args([at("lib.o"), at("lib.rs")])
            .arg(format!("-Cprofile-use={}", at("a.profdata").display()))
            .arg(super::super::READING)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    /// The compiler reads the file: it finds the function's record, whose form is another, and misses it where the file
    /// has none of the name.
    #[test]
    fn the_compiler_reads_the_file_and_finds_a_function_by_its_name() {
        let of = |name: &str| Records::from([(name.to_owned(), vec![(7, vec![5, 3])]), ("else".to_owned(), vec![])]);
        let found = said(&of("one"));
        assert!(found.contains("(hash mismatch) one "), "{found}");
        assert_eq!(super::super::unfit(&found), Some("one"));
        let missed = said(&of("two"));
        assert!(!missed.contains("(hash mismatch)"), "{missed}");
        assert_eq!(super::super::unfit(&missed), Some("one"));
    }
}
