// SPDX-License-Identifier: MPL-2.0

//! The DSP programs an image carries: where each sits, its length, its `CodeId`, its vector table's signature.
//!
//! Every DCT-4-era MCU image holds the program(s) of its Lead3 DSP(s) as data, and each program begins the same way in
//! every family: a vector record of eight bytes (a first byte, `0x6A` in every image read; a 24-bit handler address;
//! four padding bytes) with, on the single-DSP dies, the byte count of the table before it. The programs' bytes are
//! stored most significant byte first, so a little-endian image (TIKU, WD2) holds them with the bytes of each halfword
//! exchanged, and this probe reads heads through that exchange \[C:fw\].
//!
//! | Platform | Slots | Where | Bounds | Evidence |
//! |---|---|---|---|---|
//! | DCT-4 (a UPP die) | `dsp` | from `0x01000104` | to the byte before the MCU entry (`ngfxe_fw_mcu::dsp::code`) | `[C:fw]`, rule `entry` |
//! | TIKU | `adsp`, `cdsp` | each at a 128 KiB boundary above the MCU software | by the two heads (below) | starts `[C:fw]`, ends `[D]`, rule `tiku-heads` (`tiku-heads-by-place` where the heads do not tell the slots apart) |
//! | WD2 | `dsp` | at the start of the cellular software's window | to the gap after its last page (below) | start `[C:fw]`, end `[D]`, rule `page-gap` |
//!
//! TIKU's two heads (read on the 6230's, 6230i's, 7600's and 6650's images; the starts agree with the boot code's own
//! on the two images measured): the A-DSP program starts with 256 bytes of `0xFF`, a word, the count `0x0008` at
//! `+0x104` and one vector record at `+0x106`. The C-DSP program's first page starts with the three-byte pattern `00 FF
//! FF` repeated; its boot vector is a record 128 KiB + `0xC0` in. The two starts split the DSP area: the lower program
//! ends at the higher one's start; the higher ends where the header's range at `+0x190` ends, rounded up to 128 KiB,
//! when that range names the C-DSP's start, else at the first 128 KiB boundary above it at which Thumb code resumes,
//! else at the image's end (the 6230's builds put MCU code after the programs from 04.28 on). Trailing `0xFF` is not
//! part of a program. The places and the rule are `ngfxe_fw_mcu::tiku::dsp::programs`'; the signature is read here.
//!
//! Two heads of one shape: the images of five product types (`RM-13`, `RM-33`, `RM-82`, `RM-111`, `RM-165`) hold two
//! programs that both start the second way, one above the other as the A-DSP and the C-DSP programs of the 6230i's
//! images are. There the lower one is recorded as `adsp` and the higher as `cdsp`, by place, not by anything the heads
//! say (`[D]`, rule `tiku-heads-by-place`).
//!
//! A late Series 30 head: the DSP region of four product types' images (`RM-4`, `RM-5`, `RH-59`, `RH-60`) starts with
//! three halfwords the classic head does not have; the count (there `0x00FF`) and the records follow. The signature
//! records the six bytes as its prefix \[C:fw\].
//!
//! WD2's end: nothing in a core names where its DSP program ends, and what follows it in the window is not code at once
//! (a gap of zeros, tables, the Symbian ROM's directory, and only then the cellular software's ARM code). The program
//! is laid in pages of 128 KiB whose ends are padded with zeros up to the next page, at flash `0x100` past each
//! multiple of 128 KiB \[C:fw: the 7610's, 3230's, 6600's and 3650's cores; a UPP image's DSP region holds no run of
//! zeros that long\]. So the end is the start of the first run of at least [`GAP`] zero bytes that does not end at a
//! page's end, or, where a run does reach a page's end, there, if the page that follows does not read as DSP content
//! (more than three bytes in ten are zero: text and tables; or it reads as ARM or Thumb code). A core whose window
//! shows no such gap gets no program: the census does not guess an end.
//!
//! `CodeId` is the SHA-256 of the program's bytes as the image holds them, per slot (`ngfxe_fw_core::CodeId`). The
//! Lead3 phase is not read: no field of a head names it.

use ngfxe_digest::sha256_hex;
use ngfxe_fw_kb::census::Slot;
use ngfxe_fw_mcu::dsp::{self as mcu_dsp, VectorClass};
use ngfxe_fw_mcu::tiku::dsp as tiku_dsp;

use super::Image;
use crate::record::{DspProgram, DspWalk, HeaderFacts, Platform, VectorSig};

/// The size of a TIKU and a WD2 DSP program page: their programs start at multiples of it.
const PAGE: usize = 0x2_0000;
/// The block a page's first bytes are judged by (WD2's rule).
const BLOCK: usize = 0x1000;
/// The zero bytes that make a gap (WD2's rule).
pub const GAP: usize = 512;
/// The bytes a late Series 30 build has before its vector table's count.
const LATE_PREFIX: usize = 6;

/// Byte `i` of the image read most significant byte first: the other byte of its halfword.
fn swapped(b: &[u8], i: usize) -> Option<u8> {
    b.get(i ^ 1).copied()
}

/// `n` bytes from `at`, each through [`swapped`].
fn swapped_bytes(b: &[u8], at: usize, n: usize) -> Option<Vec<u8>> {
    (0..n).map(|k| swapped(b, at.checked_add(k)?)).collect()
}

/// The vector record at `at` (through the exchange when `swap`): `(first byte, handler, padding)`.
fn record(b: &[u8], at: usize, swap: bool) -> Option<(u8, u32, [u8; 4])> {
    let r: [u8; 8] = if swap {
        swapped_bytes(b, at, 8)?.try_into().ok()?
    } else {
        b.get(at..at.checked_add(8)?)?.try_into().ok()?
    };
    let v = mcu_dsp::vector_record(r);
    Some((v.first, v.target, v.filler))
}

/// The signature of a vector table of `records` records at `at`, its byte count `count`.
fn signature(b: &[u8], at: usize, records: usize, count: u16, swap: bool) -> Option<VectorSig> {
    let (first, reset, pad) = record(b, at, swap)?;
    let mut targets: Vec<u32> = (0..records)
        .filter_map(|k| record(b, at.checked_add(k.checked_mul(8)?)?, swap))
        .map(|(_, t, _)| t)
        .collect();
    targets.sort_unstable();
    targets.dedup();
    Some(VectorSig {
        prefix: 0,
        count,
        first,
        reset,
        filler: ngfxe_digest::Hex(&pad).to_string(),
        targets: u32::try_from(targets.len()).unwrap_or(u32::MAX),
    })
}

fn program(slot: Slot, b: &[u8], base: u32, at: usize, end: usize, rule: &str) -> Option<DspProgram> {
    let bytes = b.get(at..end).filter(|x| !x.is_empty())?;
    Some(DspProgram {
        slot,
        at: base.checked_add(u32::try_from(at).ok()?)?,
        len: u32::try_from(bytes.len()).ok()?,
        code_id: sha256_hex(bytes).to_string(),
        rule: rule.to_owned(),
        vec: None,
        walk: None,
    })
}

/// `end` moved back over trailing bytes of `pad` values, not below `start`.
fn trim(b: &[u8], start: usize, mut end: usize, pad: &[u8]) -> usize {
    while end > start
        && end
            .checked_sub(1)
            .and_then(|i| b.get(i))
            .is_some_and(|x| pad.contains(x))
    {
        end = end.saturating_sub(1);
    }
    end
}

fn dct4(img: &Image<'_>) -> Vec<DspProgram> {
    let Ok((start, end)) = mcu_dsp::code::program_span(img.bytes) else {
        return Vec::new();
    };
    let at = start.saturating_sub(img.base) as usize;
    let Some(mut p) = program(
        Slot::Dsp,
        img.bytes,
        img.base,
        at,
        end.saturating_sub(img.base) as usize,
        "entry",
    ) else {
        return Vec::new();
    };
    // the classic head is the count and the records; a late Series 30 build has three halfwords before the count
    let first_at = |skip: usize| img.bytes.get(at.saturating_add(skip).saturating_add(2)).copied();
    let prefix = if first_at(0) != Some(0x6A) && first_at(LATE_PREFIX) == Some(0x6A) {
        LATE_PREFIX
    } else {
        0
    };
    let table = at.saturating_add(prefix);
    let count = img.words().u16(table).unwrap_or(0);
    p.vec = signature(img.bytes, table.saturating_add(2), mcu_dsp::N_VECTORS, count, false).map(|v| VectorSig {
        prefix: u8::try_from(prefix).unwrap_or(u8::MAX),
        ..v
    });
    p.walk = Some(match mcu_dsp::dsp_image(img.bytes) {
        Ok(d) => DspWalk {
            ok: true,
            sections: u32::try_from(d.boot.sections.len()).unwrap_or(u32::MAX),
            section_bytes: u32::try_from(d.boot.copied_bytes()).unwrap_or(u32::MAX),
            main: d.boot.main,
            live_vectors: u32::try_from(d.vectors.iter().filter(|v| v.class == VectorClass::Live).count())
                .unwrap_or(u32::MAX),
            error: None,
        },
        Err(e) => DspWalk {
            ok: false,
            error: Some(e.to_string()),
            ..DspWalk::default()
        },
    });
    vec![p]
}

fn tiku(img: &Image<'_>) -> Vec<DspProgram> {
    let b = img.bytes;
    let mut out = Vec::new();
    for p in tiku_dsp::programs(b) {
        let rule = match p.rule {
            tiku_dsp::Rule::Heads => "tiku-heads",
            tiku_dsp::Rule::HeadsByPlace => "tiku-heads-by-place",
        };
        let (at, end) = (p.start as usize, p.end as usize);
        let slot = match p.slot {
            tiku_dsp::Slot::Adsp => Slot::Adsp,
            tiku_dsp::Slot::Cdsp => Slot::Cdsp,
        };
        let Some(mut prog) = program(slot, b, img.base, at, end, rule) else {
            continue;
        };
        // the A-DSP's head holds its count and one record at +0x104; a program of the C-DSP's shape (an A-DSP's found
        // by place too) has its boot vector one page and 0xC0 in: each where its hand-over's vector record lies
        let shape = if p.slot == tiku_dsp::Slot::Adsp && p.rule == tiku_dsp::Rule::Heads {
            tiku_dsp::Slot::Adsp
        } else {
            tiku_dsp::Slot::Cdsp
        };
        let vector = at.saturating_add(shape.handover_offsets().0 as usize);
        prog.vec = match shape {
            tiku_dsp::Slot::Adsp => signature(b, vector, 1, 0x0008, true),
            tiku_dsp::Slot::Cdsp if swapped(b, vector) == Some(0x6A) => signature(b, vector, 1, 0, true),
            tiku_dsp::Slot::Cdsp => None,
        };
        out.push(prog);
    }
    out
}

fn foreign(img: &Image<'_>, at: usize) -> bool {
    let w = img.words();
    let Some(block) = img.bytes.get(at..at.saturating_add(BLOCK)) else {
        return true;
    };
    let zeros = block.iter().filter(|x| **x == 0).count();
    let mut always = 0usize;
    for k in (0..BLOCK).step_by(4) {
        if w.u32(at.saturating_add(k))
            .is_some_and(|x| x >> 28 == 0xE && x != u32::MAX)
        {
            always = always.saturating_add(1);
        }
    }
    let mut pairs = 0usize;
    let mut prev = 0u16;
    for k in (0..BLOCK).step_by(2) {
        let h = w.u16(at.saturating_add(k)).unwrap_or(0);
        if prev & 0xF800 == 0xF000 && h & 0xF800 == 0xF800 {
            pairs = pairs.saturating_add(1);
        }
        prev = h;
    }
    zeros.saturating_mul(10) > BLOCK.saturating_mul(3)
        || always.saturating_mul(2) > BLOCK / 4
        || pairs.saturating_mul(50) > BLOCK / 2
}

/// The first run of at least [`GAP`] zero bytes that starts in `[from, to)`: its start and its end (which may lie
/// past `to`, at most at `limit`).
fn zero_run(b: &[u8], from: usize, to: usize, limit: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < to {
        if b.get(i) != Some(&0) {
            i = i.saturating_add(1);
            continue;
        }
        let mut j = i;
        while j < limit && b.get(j) == Some(&0) {
            j = j.saturating_add(1);
        }
        if j.saturating_sub(i) >= GAP {
            return Some((i, j));
        }
        i = j;
    }
    None
}

/// Where the DSP program that starts at `ws` ends, by the page-gap rule; `None` when the window shows no gap.
fn wd2_end(img: &Image<'_>, ws: usize, we: usize) -> Option<usize> {
    let b = img.bytes;
    let mut at = ws;
    loop {
        // the end of the page `at` lies in: 0x100 past the next multiple of 128 KiB
        let page_end = (at.saturating_sub(0x100) / PAGE)
            .saturating_add(1)
            .saturating_mul(PAGE)
            .saturating_add(0x100)
            .min(we);
        match zero_run(b, at, page_end, we) {
            // a gap inside the page: the program ends where it starts
            Some((start, end)) if end < page_end => return Some(start),
            // zeros up to the page's end (or across it): padding, unless what follows is not DSP content
            Some((start, _)) => {
                if page_end >= we || foreign(img, page_end) {
                    return Some(start);
                }
            }
            None => {
                if page_end >= we {
                    return None;
                }
                if foreign(img, page_end) {
                    return Some(trim(b, ws, page_end, &[0x00]));
                }
            }
        }
        at = page_end;
    }
}

fn wd2(img: &Image<'_>, hdr: &HeaderFacts) -> Vec<DspProgram> {
    let b = img.bytes;
    let Some([ws, we]) = hdr.window else {
        return Vec::new();
    };
    let (ws, we) = (ws as usize, (we as usize).min(b.len()));
    // the head: a count of whole records less two bytes (the MCU copies that much), then records that repeat one
    // padding
    let count = swapped_bytes(b, ws, 2).map_or(0, |c| {
        u16::from_be_bytes([c.first().copied().unwrap_or(0), c.get(1).copied().unwrap_or(0)])
    });
    let recs: Vec<[u8; 4]> = (0..4usize)
        .filter_map(|k| record(b, ws.saturating_add(2).saturating_add(k.saturating_mul(8)), true))
        .map(|(_, _, pad)| pad)
        .collect();
    let headed = (6..=0x3FE).contains(&count)
        && count.wrapping_add(2).is_multiple_of(8)
        && recs.len() == 4
        && recs.iter().filter(|p| Some(*p) == recs.first()).count() >= 3;
    if !headed {
        return Vec::new();
    }
    let Some(end) = wd2_end(img, ws, we) else {
        return Vec::new();
    };
    let Some(mut p) = program(Slot::Dsp, b, img.base, ws, end, "page-gap") else {
        return Vec::new();
    };
    let records = usize::from(count).saturating_add(2) / 8;
    p.vec = signature(b, ws.saturating_add(2), records.clamp(1, 64), count, true);
    vec![p]
}

/// The DSP programs of `img`, lowest first.
#[must_use]
pub fn programs(img: &Image<'_>, hdr: &HeaderFacts) -> Vec<DspProgram> {
    match img.platform {
        Platform::Dct4 => dct4(img),
        Platform::Tiku => tiku(img),
        Platform::Wd2 => wd2(img, hdr),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{PAGE, programs};
    use crate::probe::{Image, header};
    use crate::record::Platform;

    /// Bytes that read as neither ARM nor Thumb code: the top nibble of every word and halfword is `0x1`.
    fn dsp_like(n: usize, seed: u8) -> Vec<u8> {
        (0..n)
            .map(|i| {
                if i % 2 == 1 {
                    0x10 | (seed & 0x0F)
                } else {
                    (i as u8).wrapping_mul(7).wrapping_add(seed)
                }
            })
            .collect()
    }

    /// `v` written most significant byte first through the halfword exchange, at the even offset `at`.
    fn put_swapped(b: &mut [u8], at: usize, v: &[u8]) {
        for (k, x) in v.iter().enumerate() {
            b[(at + k) ^ 1] = *x;
        }
    }

    #[test]
    fn a_dct4_image_has_one_program_ended_by_its_entry() {
        let mut b = vec![0u8; 0x2000];
        b[0x100..0x104].copy_from_slice(&(0xEA00_0000u32 | ((0x1000 - 0x108) / 4)).to_be_bytes());
        b[0x104..0x106].copy_from_slice(&0x00FEu16.to_be_bytes());
        for k in 0..32usize {
            let o = 0x106 + 8 * k;
            b[o..o + 8].copy_from_slice(&[0x6A, 0x82, 0x00, (k % 5) as u8, 0x20, 0x20, 0x20, 0x20]);
        }
        let img = Image::new(&b, Platform::Dct4);
        let p = programs(&img, &header::read(&img));
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].slot.name(), p[0].at, p[0].len, p[0].rule.as_str()),
            ("dsp", 0x0100_0104, 0xEFC, "entry")
        );
        let v = p[0].vec.as_ref().unwrap();
        assert_eq!(
            (v.prefix, v.count, v.first, v.reset, v.filler.as_str(), v.targets),
            (0, 0x00FE, 0x6A, 0x82_0000, "20202020", 5)
        );
        assert!(
            !p[0].walk.as_ref().unwrap().ok,
            "a synthetic handler does not walk; the identity stands without it"
        );
        // the same program under other MCU code has the same identity
        let mut other = b.clone();
        other[0x1000..].fill(0xEE);
        let q = programs(
            &Image::new(&other, Platform::Dct4),
            &header::read(&Image::new(&other, Platform::Dct4)),
        );
        assert_eq!(p[0].code_id, q[0].code_id);
        assert_eq!(p[0].code_id.len(), 64);
    }

    #[test]
    fn a_tiku_image_has_two_programs_split_at_their_heads() {
        let mut b = dsp_like(8 * PAGE, 3);
        b[..4 * PAGE].fill(0xAA); // the MCU software
        // the A-DSP program at page 4, the C-DSP program at page 6, 100 bytes of padding at the end
        b[4 * PAGE..4 * PAGE + 0x100].fill(0xFF);
        put_swapped(
            &mut b,
            4 * PAGE + 0x104,
            &[0x00, 0x08, 0x6A, 0x12, 0x34, 0x56, 0x20, 0x20, 0x20, 0x20],
        );
        put_swapped(&mut b, 6 * PAGE, &[0x00, 0xFF, 0xFF].repeat(16));
        put_swapped(
            &mut b,
            7 * PAGE + 0xC0,
            &[0x6A, 0x65, 0x43, 0x21, 0xA1, 0xA2, 0xA3, 0xA4],
        );
        let n = b.len();
        b[n - 100..].fill(0xFF);
        let img = Image::new(&b, Platform::Tiku);
        let p = programs(&img, &header::read(&img));
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].slot.name(), p[0].at as usize, p[0].len as usize),
            ("adsp", 4 * PAGE, 2 * PAGE)
        );
        assert_eq!(
            (p[1].slot.name(), p[1].at as usize, p[1].len as usize),
            ("cdsp", 6 * PAGE, 2 * PAGE - 100)
        );
        let (a, c) = (p[0].vec.as_ref().unwrap(), p[1].vec.as_ref().unwrap());
        assert_eq!(
            (a.count, a.first, a.reset, a.filler.as_str()),
            (8, 0x6A, 0x12_3456, "20202020")
        );
        assert_eq!(
            (c.count, c.first, c.reset, c.filler.as_str()),
            (0, 0x6A, 0x65_4321, "a1a2a3a4")
        );
        assert_ne!(p[0].code_id, p[1].code_id);

        // the header's range ends the C-DSP program where MCU code follows it
        b[0x190..0x194].copy_from_slice(&((6 * PAGE) as u32).to_le_bytes());
        b[0x194..0x198].copy_from_slice(&((7 * PAGE - 8) as u32).to_le_bytes());
        let img = Image::new(&b, Platform::Tiku);
        let p = programs(&img, &header::read(&img));
        assert_eq!((p[1].at as usize, p[1].len as usize), (6 * PAGE, PAGE));

        // no range named, and Thumb code resuming at a page above the C-DSP program: the program ends there
        b[0x190..0x198].fill(0);
        for k in 0..0x200usize {
            let o = 7 * PAGE + 4 * k;
            b[o..o + 4].copy_from_slice(&[0x00, 0xF0, 0x02, 0xF8]); // BL
        }
        let img = Image::new(&b, Platform::Tiku);
        let p = programs(&img, &header::read(&img));
        assert_eq!((p[1].at as usize, p[1].len as usize), (6 * PAGE, PAGE));

        // the other order: the C-DSP program below the A-DSP program
        let mut b = dsp_like(8 * PAGE, 5);
        put_swapped(&mut b, 4 * PAGE, &[0x00, 0xFF, 0xFF].repeat(16));
        b[6 * PAGE..6 * PAGE + 0x100].fill(0xFF);
        put_swapped(
            &mut b,
            6 * PAGE + 0x104,
            &[0x00, 0x08, 0x6A, 0x12, 0x34, 0x56, 0x20, 0x20, 0x20, 0x20],
        );
        let img = Image::new(&b, Platform::Tiku);
        let p = programs(&img, &header::read(&img));
        assert_eq!(
            p.iter()
                .map(|x| (x.slot.name(), x.at as usize, x.len as usize))
                .collect::<Vec<_>>(),
            [("cdsp", 4 * PAGE, 2 * PAGE), ("adsp", 6 * PAGE, 2 * PAGE)]
        );
    }

    #[test]
    fn two_tiku_heads_of_one_shape_are_the_two_slots_by_place() {
        let mut b = dsp_like(8 * PAGE, 3);
        b[..4 * PAGE].fill(0xAA); // the MCU software
        put_swapped(&mut b, 4 * PAGE, &[0x00, 0xFF, 0xFF].repeat(16));
        put_swapped(&mut b, 6 * PAGE, &[0x00, 0xFF, 0xFF].repeat(16));
        put_swapped(
            &mut b,
            7 * PAGE + 0xC0,
            &[0x6A, 0x65, 0x43, 0x21, 0xA1, 0xA2, 0xA3, 0xA4],
        );
        let img = Image::new(&b, Platform::Tiku);
        let p = programs(&img, &header::read(&img));
        assert_eq!(
            p.iter()
                .map(|x| (x.slot.name(), x.at as usize, x.len as usize, x.rule.as_str()))
                .collect::<Vec<_>>(),
            [
                ("adsp", 4 * PAGE, 2 * PAGE, "tiku-heads-by-place"),
                ("cdsp", 6 * PAGE, 2 * PAGE, "tiku-heads-by-place")
            ]
        );
        // the lower program's boot vector is not where a C-DSP program's is: no signature is made up for it
        assert!(p[0].vec.is_none());
        assert_eq!(p[1].vec.as_ref().map(|v| v.reset), Some(0x65_4321));
        assert_ne!(p[0].code_id, p[1].code_id);

        // one head of the second shape alone is the C-DSP program, by its shape
        let mut b = dsp_like(8 * PAGE, 3);
        put_swapped(&mut b, 6 * PAGE, &[0x00, 0xFF, 0xFF].repeat(16));
        let img = Image::new(&b, Platform::Tiku);
        let p = programs(&img, &header::read(&img));
        assert_eq!(
            p.iter().map(|x| (x.slot.name(), x.rule.as_str())).collect::<Vec<_>>(),
            [("cdsp", "tiku-heads")]
        );
    }

    #[test]
    fn a_late_series_30_head_is_read_past_its_three_halfwords() {
        let mut b = vec![0u8; 0x2000];
        b[0x100..0x104].copy_from_slice(&(0xEA00_0000u32 | ((0x1000 - 0x108) / 4)).to_be_bytes());
        b[0x104..0x10A].copy_from_slice(&[0x01, 0x02, 0x03, 0x04, 0x05, 0x06]);
        b[0x10A..0x10C].copy_from_slice(&0x00FFu16.to_be_bytes());
        for k in 0..31usize {
            let o = 0x10C + 8 * k;
            b[o..o + 8].copy_from_slice(&[0x6A, 0x81, 0x00, (k % 3) as u8, 0x20, 0x20, 0x20, 0x20]);
        }
        let img = Image::new(&b, Platform::Dct4);
        let p = programs(&img, &header::read(&img));
        // the program is still the whole region: the prefix is part of what the image carries
        assert_eq!((p[0].at, p[0].len), (0x0100_0104, 0xEFC));
        let v = p[0].vec.as_ref().unwrap();
        assert_eq!(
            (v.prefix, v.count, v.first, v.reset, v.filler.as_str()),
            (6, 0x00FF, 0x6A, 0x81_0000, "20202020")
        );
    }

    #[test]
    fn a_wd2_core_has_one_program_ended_at_the_gap_after_its_last_page() {
        let mut b = dsp_like(0xA0000, 9);
        b[0x174..0x178].copy_from_slice(&0xA000u32.to_le_bytes());
        b[0x178..0x17C].copy_from_slice(&0x9_F000u32.to_le_bytes());
        let mut head = vec![0x00, 0xFE];
        for k in 0..32u8 {
            head.extend_from_slice(&[0x6A, 0x82, 0x01, k % 7, 0x20, 0x20, 0x20, 0x20]);
        }
        put_swapped(&mut b, 0xA000, &head);
        // two pages padded with zeros to their ends (0x20100, 0x40100); the third ends in a gap at 0x59134; tables,
        // then ARM code, follow the gap
        b[0x1E290..0x2_0100].fill(0);
        b[0x3FE80..0x4_0100].fill(0);
        b[0x5_9134..0x5_E005].fill(0);
        for o in (0x7_0000..0xA_0000).step_by(4) {
            b[o..o + 4].copy_from_slice(&0xE1A0_0000u32.to_le_bytes());
        }
        let img = Image::new(&b, Platform::Wd2);
        let p = programs(&img, &header::read(&img));
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].slot.name(), p[0].at, p[0].len, p[0].rule.as_str()),
            ("dsp", 0xA000, 0x5_9134 - 0xA000, "page-gap")
        );
        let v = p[0].vec.as_ref().unwrap();
        assert_eq!(
            (v.count, v.first, v.reset, v.filler.as_str(), v.targets),
            (0x00FE, 0x6A, 0x82_0100, "20202020", 7)
        );

        // what lies past the gap does not move the identity: the same program under another ROM
        let mut other = b.clone();
        other[0x5_E005..0x7_0000].fill(0x33);
        let img = Image::new(&other, Platform::Wd2);
        assert_eq!(programs(&img, &header::read(&img))[0].code_id, p[0].code_id);

        // a gap that runs across the page's end: the page after it is zeros, not DSP content
        let mut across = b.clone();
        across[0x5_9134..0x6_E004].fill(0);
        let img = Image::new(&across, Platform::Wd2);
        assert_eq!(programs(&img, &header::read(&img))[0].len as usize, 0x5_9134 - 0xA000);

        // a last page filled to its end, the ROM's text after it: ended at the page's end
        let mut full = b.clone();
        let fill = dsp_like(0x6_0100 - 0x5_9134, 4);
        full[0x5_9134..0x6_0100].copy_from_slice(&fill);
        for o in (0x6_0100..0x7_0000).step_by(2) {
            full[o..o + 2].copy_from_slice(&[0x41, 0x00]);
        }
        let img = Image::new(&full, Platform::Wd2);
        assert_eq!(programs(&img, &header::read(&img))[0].len as usize, 0x6_0100 - 0xA000);

        // no head, or no gap before the window's end: no program is claimed
        let mut headless = b.clone();
        headless[0xA000..0xA100].fill(0x11);
        let img = Image::new(&headless, Platform::Wd2);
        assert!(programs(&img, &header::read(&img)).is_empty());
        let mut endless = dsp_like(0xA0000, 1);
        endless[0x174..0x178].copy_from_slice(&0xA000u32.to_le_bytes());
        endless[0x178..0x17C].copy_from_slice(&0x9_F000u32.to_le_bytes());
        put_swapped(&mut endless, 0xA000, &head);
        let img = Image::new(&endless, Platform::Wd2);
        assert!(programs(&img, &header::read(&img)).is_empty());
    }
}
