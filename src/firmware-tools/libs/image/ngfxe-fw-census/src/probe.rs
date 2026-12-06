// SPDX-License-Identifier: MPL-2.0

//! The probes over a plaintext image, and [`probe_image`], which runs them.
//!
//! | Probe | Finds | By |
//! |---|---|---|
//! | [`identity`] | version, date, type designator(s), model names | the identity block's grammar (`ngfxe_fw_mcu::ident`); the image's product strings |
//! | [`header`] | entry, end pointer, the enciphered window's bounds, the handlers | the header's fixed offsets per image platform |
//! | [`regions`] | the linker's region table: where data is copied, and the empty regions at fixed addresses (RAM areas, flash windows, the hardware blocks) | its shape: rows of `(load, execution, length)` with a long run of zero lengths |
//! | [`mmu`] | TIKU's MMU section table | its shape: `(first MB, last MB, section descriptor)` rows, a zero descriptor last (`ngfxe_fw_mcu::tiku::mmu`) |
//! | [`bootmap`] | WD2's boot memory map(s) | their shape: `(base, size, attributes, 0)` rows of whole pages |
//! | [`cp15`] | the system-control operations the code holds; the control-register values it loads; a test of the main id register's part number | the `MRC`/`MCR p15` encodings |
//! | [`arch`] | Thumb `BL`/`BLX`, ARM `BX`/`BLX`/`CLZ` counts | their encodings |
//! | [`flash`] | the flash parts the driver's tables list; a TIKU image's, its start-up's table | rows at a constant stride that begin with a JEDEC manufacturer and device id; TIKU's start-up table to its end row (`ngfxe_fw_mcu::tiku::flash`) |
//! | [`mmio`] | the device addresses the code loads from literals, by 256-byte bucket | `LDR Rd, [PC, …]` in ARM and Thumb |
//! | [`dsp`] | where each DSP program sits, its length, its `CodeId`, its vector table's signature, the reset handler's walk | per image platform |
//! | [`names`] | hardware driver names, OS task names, self-test names, makers, MIDP/CLDC and user-agent tokens | the names' own grammar |
//! | [`parts`] | the recognisable parts by kind | the drivers' names |
//! | [`c54x`] | runs of C54x code in a big-endian image (is there DSP code in a DCT-3 package) | the density of five opcode words |
//! | [`loadmap`] | a boot loader's memory layout table (a BB5 application engine's) | rows of a twelve-byte name, an address and a word |
//! | [`socnames`] | the SoC and companion-chip names an image spells | whole words of a small vocabulary |
//!
//! An image is its plaintext bytes from its link base, and its platform, which fixes the byte order: the DCT-4 line is
//! big-endian ARM linked at `0x01000000`; TIKU and WD2 are little-endian linked at 0; a BB5 cellular engine's
//! software partition is little-endian, read from its own first byte; a DCT-3 image is big-endian, its first byte
//! at flash `0x00200000` \[C:fw\]. [`c54x`], [`loadmap`] and [`socnames`] are run by the caller on the parts they
//! apply to (a DCT-3 image, a loader partition), not by [`probe_image`].

pub mod arch;
pub mod bootmap;
pub mod c54x;
pub mod cp15;
pub mod dsp;
pub mod flash;
pub mod header;
pub mod identity;
pub mod loadmap;
pub mod mmio;
pub mod mmu;
pub mod names;
pub mod parts;
pub mod regions;
pub mod socnames;

use core::ops::Range;

use ngfxe_bytes::endian::{Order, Words};

use crate::record::{Dsp, Identity, Names, Platform, Silicon, Software};

/// The image offset the ARM `LDR Rd, [PC, #±imm12]` `w` at offset `at` loads from, its PC `at + 8`
/// (`ngfxe_isa_arm::arm_ldr_literal`); `None` outside 4 GiB.
fn arm_literal_at(w: u32, at: usize) -> Option<usize> {
    let pc = u32::try_from(at).ok()?.checked_add(8)?;
    usize::try_from(ngfxe_isa_arm::arm_ldr_literal(w, pc)?).ok()
}

/// A plaintext image handed to the probes.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    /// Its bytes, flat from [`Image::base`].
    pub bytes: &'a [u8],
    /// The address its first byte is linked at.
    pub base: u32,
    /// Its image platform.
    pub platform: Platform,
}

impl<'a> Image<'a> {
    /// The image of `bytes` on `platform`, at the platform's link base.
    #[must_use]
    pub fn new(bytes: &'a [u8], platform: Platform) -> Image<'a> {
        let base = match platform {
            Platform::Dct4 => ngfxe_fw_mcu::DCT4_LINK_BASE,
            Platform::Dct3 => ngfxe_fw_mcu::dct3::FLASH_BASE,
            _ => 0,
        };
        Image { bytes, base, platform }
    }

    /// Whether its halfwords and words are big-endian.
    #[must_use]
    pub fn big_endian(&self) -> bool {
        matches!(self.platform, Platform::Dct4 | Platform::Dct3)
    }

    /// Its bytes as a [`Words`] view, in its byte order.
    #[must_use]
    pub fn words(&self) -> Words<'a> {
        let order = if self.big_endian() { Order::Big } else { Order::Little };
        Words::new(self.bytes, order)
    }
}

/// `ranges` clipped to `len`, sorted, with `holes` cut out: the byte ranges of an image that hold MCU code.
#[must_use]
pub fn cut(len: usize, ranges: &[Range<usize>], holes: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in ranges {
        let clipped = r.start.min(len)..r.end.min(len);
        let mut parts = vec![clipped];
        for h in holes {
            let mut next = Vec::new();
            for p in parts {
                if h.end <= p.start || h.start >= p.end {
                    next.push(p);
                    continue;
                }
                if h.start > p.start {
                    next.push(p.start..h.start);
                }
                if h.end < p.end {
                    next.push(h.end..p.end);
                }
            }
            parts = next;
        }
        out.extend(parts.into_iter().filter(|p| p.start < p.end));
    }
    out.sort_by_key(|r| r.start);
    out
}

/// Everything the probes read from one image.
#[derive(Clone, Debug, Default)]
pub struct Probed {
    /// Which firmware it is.
    pub identity: Option<Identity>,
    /// The silicon evidence.
    pub silicon: Silicon,
    /// The DSP side.
    pub dsp: Dsp,
    /// The short identifiers.
    pub names: Names,
    /// The software platform (the Symbian ROM's facts are the caller's to add: a ROM is listed, not probed).
    pub software: Software,
}

/// Where a WD2 core's cellular software ends at the latest: the boot code's memory maps start their next flash area
/// at 4 MiB (\[C:fw\]: 103 of the library's 123 cores carry such a row; the cellular software's task and self-test
/// names lie below it on the five cores read whole; `[D]` for the rest).
pub const WD2_CELLULAR_END: usize = 0x40_0000;

/// Runs every probe over `img`.
///
/// The MCU code the instruction-level probes scan is the image less its DSP programs (their bytes are another
/// instruction set's): the DCT-4 line from its entry to the MCU software's end; TIKU from `0x200`; of a WD2 core its
/// first 4 MiB ([`WD2_CELLULAR_END`]: the boot code and the cellular software, the enciphered window and what follows
/// it). The names are read over the whole image. The rest of a core is the Symbian ROM: megabytes of code and of data,
/// in which a word-pattern census would count chance matches (its files are listed by the caller).
#[must_use]
pub fn probe_image(img: &Image<'_>) -> Probed {
    let hdr = header::read(img);
    let dsp_programs = dsp::programs(img, &hdr);
    let holes: Vec<Range<usize>> = dsp_programs
        .iter()
        .map(|p| {
            let at = p.at.saturating_sub(img.base) as usize;
            at..at.saturating_add(p.len as usize)
        })
        .collect();
    let len = img.bytes.len();
    let whole = match img.platform {
        Platform::Dct4 => {
            let from = hdr
                .entry
                .and_then(|e| e.checked_sub(img.base))
                .map_or(0x100, |e| e as usize);
            let to = hdr
                .end
                .and_then(|e| e.checked_sub(img.base))
                .map_or(len, |e| (e as usize).saturating_add(1));
            from..to.max(from)
        }
        Platform::Tiku => 0x200..len,
        Platform::Wd2 => 0..len.min(WD2_CELLULAR_END),
        _ => 0..len,
    };
    let code = cut(len, core::slice::from_ref(&whole), &holes);
    let w = img.words();
    let found = names::scan(img.bytes);
    // the linker's table is the MCU software's: a WD2 core's Symbian ROM holds tables of the same shape that are not
    let linked_end = if img.platform == Platform::Wd2 {
        whole.end.min(len)
    } else {
        len
    };
    let linked = Words::new(img.bytes.get(..linked_end).unwrap_or(img.bytes), w.order);
    let mut silicon = Silicon {
        regions: regions::find(&linked, img.base),
        cp15: Some(cp15::count(&w, &code)),
        arch: Some(arch::count(&w, &code)),
        // a TIKU image by its start-up's table; another, or one whose table is not found, by the scan
        flash: (img.platform == Platform::Tiku)
            .then(|| flash::tiku(img.bytes))
            .flatten()
            .or_else(|| flash::find(&w, &code)),
        mmio: mmio::count(&w, &code, mmio::windows(img.platform)),
        ..Silicon::default()
    };
    if img.platform == Platform::Tiku {
        silicon.mmu = mmu::find(img.bytes);
    }
    if img.platform == Platform::Wd2 {
        silicon.boot_maps = bootmap::find(&w, 0x100..len.min(0x1_0000));
    }
    silicon.header = Some(hdr);
    // the identity block is the MCU software's: a WD2 core's Symbian ROM is not searched for one
    let identity = identity::read(
        &Image {
            bytes: img.bytes.get(..linked_end).unwrap_or(img.bytes),
            ..*img
        },
        &found,
    );
    let mut interfaces = Vec::new();
    for (name, task, driver) in [("MDI", "MDI_", "hw_mdi"), ("MADI", "MADI_", "hw_madi")] {
        if found.tasks.iter().any(|t| t.starts_with(task)) || found.hw.iter().any(|h| h.starts_with(driver)) {
            interfaces.push(name.to_owned());
        }
    }
    let software = Software {
        midp: found.midp.clone(),
        cldc: found.cldc.clone(),
        ua: found.ua.clone(),
        symbian: None,
        core_block: None,
    };
    let names = Names {
        parts: parts::classify(&found.hw),
        hw: found.hw,
        tasks: found.tasks,
        selftests: found.selftests,
        rom_drivers: Vec::new(),
        makers: found.makers,
    };
    Probed {
        identity,
        silicon,
        dsp: Dsp {
            interfaces,
            programs: dsp_programs,
        },
        names,
        software,
    }
}

#[cfg(test)]
mod tests {
    use super::{Image, cut, probe_image};
    use crate::record::Platform;

    #[test]
    fn a_tiku_images_code_after_its_dsp_programs_is_probed() {
        const PAGE: usize = 0x2_0000;
        // the DSP programs at pages 4 and 5 (their heads in the DSP's byte order), the MCU's second code region at
        // page 7, the header naming no C-DSP range
        let mut b = vec![0x11u8; 8 * PAGE];
        b[4 * PAGE..4 * PAGE + 0x100].fill(0xFF);
        for (k, x) in [0x00u8, 0x08, 0x6A, 0x12, 0x34, 0x56].iter().enumerate() {
            b[(4 * PAGE + 0x104 + k) ^ 1] = *x;
        }
        for k in 0..48usize {
            b[(5 * PAGE + k) ^ 1] = if k % 3 == 0 { 0x00 } else { 0xFF };
        }
        for k in 0..0x200usize {
            let o = 7 * PAGE + 4 * k;
            b[o..o + 4].copy_from_slice(&[0x00, 0xF0, 0x02, 0xF8]); // BL
        }
        let p = probe_image(&Image::new(&b, Platform::Tiku));
        let spans: Vec<(u32, u32)> = p.dsp.programs.iter().map(|x| (x.at, x.at + x.len)).collect();
        assert_eq!(spans, [(0x8_0000, 0xA_0000), (0xA_0000, 0xE_0000)]);
        assert_eq!(p.silicon.arch.map(|a| a.thumb_bl), Some(0x200));
    }

    #[test]
    fn holes_are_cut_out_of_the_code_ranges() {
        assert_eq!(cut(100, &[0..100], &[10..20, 50..60]), vec![0..10, 20..50, 60..100]);
        assert_eq!(cut(100, &[10..200], &[0..15]), vec![15..100]);
        assert_eq!(cut(100, &[10..20], &[0..30]), Vec::<core::ops::Range<usize>>::new());
        assert_eq!(cut(100, &[10..20], &[]), vec![10..20]);
    }
}
