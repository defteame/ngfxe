// SPDX-License-Identifier: MPL-2.0

//! The in-process probes of ngfxe's metrics. Each reads one image of the corpus — its root is `NGFXE_CORPUS` (or an
//! alias), else the repository's sibling `ngfxe-corpus` — checks it against the corpus's `SHA256SUMS`, and measures one
//! number with the function the tools and the emulator share. Nothing of the image is kept or printed but the number
//! and the file's digest.
//!
//! [`falsifier_provenance`] measures the falsifiers' wrong answers the wrong way on purpose, on the same image: the
//! metrics call them *measured* historical mistakes, and the gate holds them to it.

use std::path::{Path, PathBuf};

use ngfxe_bytes::endian::be_u32;
use ngfxe_digest::{Hex, sha256};
use ngfxe_fw_mcu::DCT4_LINK_BASE;
use ngfxe_fw_mcu::checksum::mcu_checksum;
use ngfxe_fw_mcu::entry::{EntryRule, entry_decode};
use ngfxe_testkit::corpus::{Root, resolve_in};
use ngfxe_testkit::sums::{self, SumError};

/// A measurement ngfxe takes in process.
#[derive(Clone, Copy)]
pub(crate) struct Probe {
    /// The function and the facts it applies, for the `measured` line.
    pub(crate) what: &'static str,
    /// The image, relative to the corpus root.
    pub(crate) input: &'static str,
    pub(crate) run: fn(&[u8]) -> Result<i128, String>,
}

/// The decrypted 04.08 MCU image the metrics measure.
const IMAGE_0408: &str = "2-firmware/decrypted/dec_0408.bin";
/// \[C\] The firmware's access-control table in 04.08 (06.34 holds the same 22 records at `0x016EA26C`: the address is
/// per build).
const MMIO_TABLE_0408: u32 = 0x016C_C318;
/// A record: `{u32 base, u32 size, u8 flags = 3, u8 pad[3]}`, big-endian, so the third word reads `0x03000000`.
const MMIO_RECORD: usize = 12;
const MMIO_FLAGS_WORD: u32 = 0x0300_0000;
/// The probe gives up after this many rows.
const MMIO_MAX_ROWS: usize = 256;

pub(crate) const ENTRY_TARGET_0408: Probe = Probe {
    what: "ngfxe_fw_mcu::entry::entry_decode (EntryRule::DCT4, the image at 0x01000000)",
    input: IMAGE_0408,
    run: entry_target,
};

pub(crate) const MCU_CHECKSUM_0408: Probe = Probe {
    what: "ngfxe_fw_mcu::checksum::mcu_checksum (the closed-interval sum)",
    input: IMAGE_0408,
    run: checksum_closed,
};

pub(crate) const MMIO_BLOCKS_0408: Probe = Probe {
    what: "the rows of the MMIO access-control table at flash 0x016CC318 (12-byte big-endian records)",
    input: IMAGE_0408,
    run: mmio_blocks_0408,
};

fn entry_target(image: &[u8]) -> Result<i128, String> {
    entry_decode(image, DCT4_LINK_BASE, EntryRule::DCT4)
        .map(i128::from)
        .map_err(|e| e.to_string())
}

fn checksum_closed(image: &[u8]) -> Result<i128, String> {
    mcu_checksum(image, DCT4_LINK_BASE)
        .map(|c| i128::from(c.computed))
        .map_err(|e| e.to_string())
}

/// The table's rows: until the all-zero terminator or the first record whose flags word is not `want`.
fn mmio_rows(image: &[u8], table: u32, want: u32) -> Result<usize, String> {
    let too_small = || format!("the image is too small to hold the table at 0x{table:08X}");
    let mut off = usize::try_from(table.checked_sub(DCT4_LINK_BASE).ok_or_else(too_small)?).map_err(|_| too_small())?;
    if off + MMIO_RECORD > image.len() {
        return Err(too_small());
    }
    let mut rows = 0;
    while rows < MMIO_MAX_ROWS && off + MMIO_RECORD <= image.len() {
        let (Some(base), Some(size), Some(third)) =
            (be_u32(image, off), be_u32(image, off + 4), be_u32(image, off + 8))
        else {
            break;
        };
        if base == 0 && size == 0 {
            break;
        }
        if third != want {
            break;
        }
        rows += 1;
        off += MMIO_RECORD;
    }
    Ok(rows)
}

fn mmio_blocks_0408(image: &[u8]) -> Result<i128, String> {
    mmio_rows(image, MMIO_TABLE_0408, MMIO_FLAGS_WORD).map(|n| n as i128)
}

/// The corpus root (a data root), by the kit's rules (`ngfxe_testkit::corpus`): `NGFXE_CORPUS` (a root set but
/// missing is an error), else the sibling `ngfxe-corpus` of the checkout at `root` when
/// it exists.
pub(crate) fn corpus_root(root: &Path) -> anyhow::Result<Option<PathBuf>> {
    Ok(resolve_in(Root::Corpus, root)?.map(|(dir, _)| dir))
}

/// `NGFXE_REQUIRE_CORPUS` (or its alias) is set: a missing input fails instead of skipping.
pub(crate) fn require_corpus() -> bool {
    ngfxe_testkit::trial::require_inputs()
}

/// Reads a probe's image: its bytes and a description, or why not. A file the corpus's `SHA256SUMS` lists is held to
/// it (the test kit's reader); one it does not list, or a corpus without the manifest, is measured unverified; a line
/// of the manifest that does not parse is an error.
fn image(corpus: &Path, rel: &str) -> Result<(Vec<u8>, String), String> {
    let path = corpus.join(rel);
    let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let sums = match sums::load(&corpus.join("SHA256SUMS")) {
        Ok(s) => Some(s),
        Err(SumError::Io(..)) => None,
        Err(e) => return Err(format!("{}: {e}", corpus.display())),
    };
    let got = sha256(&bytes);
    let digest = Hex(&got).to_string();
    if let Some(want) = sums.as_ref().and_then(|s| s.get(rel))
        && *want != got
    {
        return Err(format!(
            "{} is not the corpus's file: sha256 {digest}, SHA256SUMS says {}",
            path.display(),
            Hex(want)
        ));
    }
    Ok((bytes, format!("{} (sha256 {}…)", path.display(), &digest[..16])))
}

/// Takes the probe's measurement: the value and how it was taken, or how and why there is none.
pub(crate) fn measure(p: &Probe, root: &Path) -> Result<(i128, String), (String, String)> {
    let how = format!("probe {}", p.what);
    let corpus = match corpus_root(root) {
        Err(e) => return Err((how, format!("{e:#}"))),
        Ok(None) => {
            return Err((
                how,
                "no corpus: set NGFXE_CORPUS (or place ngfxe-corpus beside the repository)".to_owned(),
            ));
        }
        Ok(Some(c)) => c,
    };
    let (bytes, input) = image(&corpus, p.input).map_err(|e| (how.clone(), e))?;
    let how = format!("{how} over {input}");
    match (p.run)(&bytes) {
        Ok(v) => Ok((v, how)),
        Err(e) => Err((how, e)),
    }
}

/// The falsifiers' wrong answers, measured the wrong way on the image they cite: what, and whether it reproduced.
pub(crate) fn falsifier_provenance(corpus: &Path) -> Vec<(String, bool)> {
    let bytes = match image(corpus, IMAGE_0408) {
        Ok((b, _)) => b,
        Err(e) => return vec![(format!("the falsifiers' image: {e}"), false)],
    };
    let mut out = Vec::new();
    let sext24 = |w: u32| ((((w & 0x00FF_FFFF) << 8) as i32) >> 8) as u32;
    let branch = EntryRule::DCT4.branch_at;
    let off = (branch - DCT4_LINK_BASE) as usize;
    match bytes.get(off..off + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()) {
        Some(w) => {
            let be = u32::from_be_bytes(w);
            let le = u32::from_le_bytes(w);
            // entry-target-rh20-0408: the prefetch offset dropped, and the word read little-endian
            let no_pipeline = branch.wrapping_add(sext24(be) << 2);
            out.push((
                format!(
                    "entry target without the pipeline offset = 0x{no_pipeline:08X} (the falsifier says 0x0108FFF8)"
                ),
                no_pipeline == 0x0108_FFF8,
            ));
            let little = EntryRule::DCT4.pc_at_branch.wrapping_add(sext24(le) << 2);
            out.push((
                format!("entry target of the word read little-endian = 0x{little:08X} (the falsifier says 0x01FC0CB0)"),
                little == 0x01FC_0CB0,
            ));
        }
        None => out.push(("the entry word: the image is too short".to_owned(), false)),
    }
    // mcu-checksum-rh20-0408: the exclusive bound drops the interval's last halfword
    match mcu_checksum(&bytes, DCT4_LINK_BASE) {
        Ok(c) => {
            let last = c.range.1 as usize;
            let tail = bytes
                .get(last - 1..=last)
                .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
            let exclusive = c.computed.wrapping_sub(tail);
            out.push((
                format!("checksum over the exclusive bound = 0x{exclusive:04X} (the falsifier says 0x4F99)"),
                exclusive == 0x4F99,
            ));
        }
        Err(e) => out.push((format!("the checksum: {e}"), false)),
    }
    // mmio-block-count-0408: the flags word filtered as a little-endian 3 finds nothing
    match mmio_rows(&bytes, MMIO_TABLE_0408, 3) {
        Ok(n) => out.push((
            format!("MMIO rows with the flags word read as a little-endian 3 = {n} (the falsifier says 0)"),
            n == 0,
        )),
        Err(e) => out.push((format!("the MMIO table: {e}"), false)),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic image: an always-condition B at 0x100 to `0x01090000`, and a table of `rows` records then the
    /// terminator at the 04.08 table's offset.
    fn synthetic(rows: usize) -> Vec<u8> {
        let off = (MMIO_TABLE_0408 - DCT4_LINK_BASE) as usize;
        let mut img = vec![0u8; off + (rows + 1) * MMIO_RECORD];
        let word: u32 = 0xEA00_0000 | ((0x0109_0000 - 0x0100_0108) >> 2);
        img[0x100..0x104].copy_from_slice(&word.to_be_bytes());
        for r in 0..rows {
            let at = off + r * MMIO_RECORD;
            img[at..at + 4].copy_from_slice(&(0x0200_0000 + r as u32 * 0x1000).to_be_bytes());
            img[at + 4..at + 8].copy_from_slice(&0x1000_u32.to_be_bytes());
            img[at + 8..at + 12].copy_from_slice(&MMIO_FLAGS_WORD.to_be_bytes());
        }
        img
    }

    #[test]
    fn the_probes_on_a_synthetic_image() {
        let img = synthetic(22);
        assert_eq!(entry_target(&img), Ok(0x0109_0000));
        assert_eq!(mmio_blocks_0408(&img), Ok(22));
        assert_eq!(mmio_rows(&img, MMIO_TABLE_0408, 3), Ok(0));
        assert!(mmio_blocks_0408(&img[..0x1000]).is_err());
        assert!(entry_target(&[0u8; 0x80]).is_err());
    }

    /// An image the corpus's SHA256SUMS lists is held to it; one it does not list, or a corpus without one, is read
    /// unverified; a manifest line that does not parse refuses the read.
    #[test]
    fn an_image_is_held_to_the_corpus_sums_where_they_list_it() {
        let t = ngfxe_testkit::scratch::TempDir::new("metrics-image").unwrap();
        let c = t.path();
        std::fs::create_dir_all(c.join("d")).unwrap();
        std::fs::write(c.join("d/a.bin"), b"abc").unwrap();
        assert!(image(c, "d/a.bin").is_ok(), "no SHA256SUMS: unverified");
        let manifest = c.join("SHA256SUMS");
        let listed = |d: &[u8; 32]| format!("{}\n", sums::line("d/a.bin", d));
        std::fs::write(&manifest, listed(&sha256(b"abc"))).unwrap();
        let (bytes, how) = image(c, "d/a.bin").unwrap();
        assert_eq!(bytes, b"abc");
        assert!(how.contains(&sums::sha16(b"abc")), "{how}");
        std::fs::write(&manifest, listed(&sha256(b"xyz"))).unwrap();
        assert!(image(c, "d/a.bin").unwrap_err().contains("is not the corpus's file"));
        assert!(image(c, "d/unlisted.bin").is_err(), "a file that is not there");
        std::fs::write(c.join("d/b.bin"), b"x").unwrap();
        assert!(image(c, "d/b.bin").is_ok(), "not listed: unverified");
        std::fs::write(&manifest, format!("{}not a line\n", listed(&sha256(b"abc")))).unwrap();
        let e = image(c, "d/a.bin").unwrap_err();
        assert!(e.ends_with("SHA256SUMS line 2: not a sha256 line"), "{e}");
    }
}
