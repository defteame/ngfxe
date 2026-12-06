// SPDX-License-Identifier: MPL-2.0

//! What a partition's data starts with ([`Image::of`]: a `TRomHeader`, ROFS, ROFx, a FAT, a PPM or
//! CNT image), the OS images and file systems outside every partition ([`Loose`]), and the raw
//! DEFLATE test and head of a compressed partition.

use super::*;

/// Whether `b` starts a `TRomHeader`, and whether it is EKA2's: an ARM branch first (the reset vector of
/// `iJump`), a non-zero page-aligned `iRomBase` at `+0x8C`, a non-zero `iRomSize`, and the root directory list
/// (`+0x94`) and the primary file (`+0xA0`) inside the ROM; EKA2 by `iRomHeaderSize` 0x200 at `+0xC0`.
///
/// The rule is `ngfxe_fmt_symbian::rom::RomHeader::parse`'s, kept here as a copy because no format crate depends on
/// another: this one only sniffs a partition's head (it reads up to `+0xC4`, the parser up to `+0xD4` for the
/// fields it keeps). Both crates' tests classify the test kit's `synth::symbian` ROMs, EKA1 and EKA2.
fn rom_header(b: &[u8]) -> Option<bool> {
    let branch = le_u32(b, 0)? >> 24 == 0xEA;
    let base = le_u32(b, 0x8C)?;
    let size = le_u32(b, 0x90)?;
    let inside = |a: u32| a >= base && u64::from(a) < u64::from(base).saturating_add(u64::from(size));
    let ok =
        branch && base != 0 && base & 0xFFF == 0 && size != 0 && inside(le_u32(b, 0x94)?) && inside(le_u32(b, 0xA0)?);
    ok.then(|| le_u32(b, 0xC0) == Some(0x200))
}

impl Image {
    /// Classifies the first bytes `b` of an image.
    ///
    /// Looser than the Symbian crate's handlers on purpose, a census sniff and not a parse: a ROFS or ROFx by its
    /// magic alone (`RofsHeader::parse` also checks the header's size), and an extension ROM by EKA2's rule alone,
    /// the root list at `iRomBase + 0x80` (`ExtRomHeader::parse` takes EKA1's layout too).
    #[must_use]
    pub fn of(b: &[u8]) -> Image {
        if b.iter().all(|&c| c == FILL) || b.is_empty() {
            return Image::Empty;
        }
        match b.get(..4) {
            Some(b"ROFS") => return Image::Rofs,
            Some(b"ROFx") => return Image::Rofx,
            Some([0, b'M', b'P', b'P']) => return Image::PpmLe,
            Some([0xF0, 0xF0, 0x01, 0x00]) => return Image::CntLe,
            _ => {}
        }
        if let Some(eka2) = rom_header(b) {
            return if eka2 { Image::RomEka2 } else { Image::RomEka1 };
        }
        if let (Some(base), Some(root)) = (le_u32(b, 4), le_u32(b, 0x0C))
            && base != 0
            && base & 0xFFF == 0
            && root == base.wrapping_add(0x80)
        {
            return Image::ExtRomEka2;
        }
        if matches!(b.first(), Some(0xEB | 0xE9)) && b.get(510..512) == Some(&[0x55, 0xAA]) {
            return Image::Fat;
        }
        Image::Other
    }
}

/// Whether `k` is an OS image or a file system.
pub(super) fn is_os(k: Image) -> bool {
    matches!(
        k,
        Image::RomEka1 | Image::RomEka2 | Image::ExtRomEka2 | Image::Rofs | Image::Rofx | Image::Fat
    )
}

/// The OS images and file systems where a run of written data starts outside every partition (a partition spans
/// its address to its view's end, else to its TOC size).
pub(super) fn loose_images(p: &Phoenix, data: &[u8], partitions: &[Partition]) -> Vec<Loose> {
    let mut out: Vec<Loose> = Vec::new();
    for (asic, v) in bb5_views(p) {
        let dev = dev_of(p, asic);
        let owned: Vec<Range<u64>> = partitions
            .iter()
            .filter(|q| q.dev.asic == asic)
            .map(|q| {
                let end = q.view.as_ref().map_or_else(
                    || q.address.saturating_add(u64::from(q.size.unwrap_or(0x400))),
                    |w| w.at.saturating_add(w.len),
                );
                q.address..end.max(q.address.saturating_add(1))
            })
            .collect();
        let space_end = v.base.saturating_add(v.len);
        let mut found: Vec<(u64, Image)> = Vec::new();
        let mut prev_end = None;
        for r in &v.runs {
            let at = r.range.start.saturating_add(v.base);
            // a run that continues the previous one starts nothing
            if prev_end == Some(r.range.start) {
                prev_end = Some(r.range.end);
                continue;
            }
            prev_end = Some(r.range.end);
            if owned.iter().any(|o| o.contains(&at)) {
                continue;
            }
            let k = Image::of(&v.read(data, at, 0x200));
            if is_os(k) {
                found.push((at, k));
            }
        }
        let mut starts: Vec<u64> = owned.iter().map(|o| o.start).chain(found.iter().map(|f| f.0)).collect();
        starts.sort_unstable();
        for (at, image) in found {
            let end = starts
                .iter()
                .copied()
                .find(|&x| x > at)
                .unwrap_or(space_end)
                .min(space_end);
            out.push(Loose {
                dev,
                address: at,
                len: end.saturating_sub(at),
                image,
            });
        }
    }
    out
}

/// Whether the bytes at `at` start a raw DEFLATE stream that inflates (a quick test on 64 KiB).
pub(super) fn looks_deflated(b: &[u8]) -> bool {
    let Ok(mut inf) = Inflater::new(&CodecLimits::default()) else {
        return false;
    };
    let mut out = 0u64;
    inf.feed(b, true, &mut |piece| {
        out = out.saturating_add(piece.len() as u64);
        Ok(())
    })
    .is_ok_and(|_| out > 0)
}

/// The first `n` bytes `raw` inflates to (fewer when the stream ends or breaks first).
pub(super) fn inflate_head(raw: &[u8], n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if let Ok(mut inf) = Inflater::new(&CodecLimits::default()) {
        let _ = inf.feed(raw, false, &mut |piece| {
            let take = n.saturating_sub(out.len()).min(piece.len());
            out.extend_from_slice(piece.get(..take).unwrap_or_default());
            Ok(())
        });
    }
    out
}
