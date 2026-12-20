// SPDX-License-Identifier: MPL-2.0

//! A Phoenix flash file's CPU space decrypted and verified: the profile chosen by its `C2`/`C3` tokens
//! (`ngfxe-fw-crypt`'s dispatch), the key ladder, and the verification ladder with `ngfxe-fw-mcu`'s image facts as the
//! oracles; no plaintext unless a key verifies. The chain `installer → .dpc → Phoenix → DCT4Crypt → MCU`
//! (`tests/tests/dct4_chain.rs`) as one operation, the factory's and `ngfxe-fw decrypt`'s, for a DCT-4 MCU image, a
//! TIKU MCU image and a WD2 core's ISA window. A WD2 core's region, and so its plaintext, is its CPU space through the
//! window's end; the rest of the core (the cellular software's tail and the EKA1 ROM) is plaintext in the container,
//! and Nokia's ROM digests, which prove the key, are read over the whole core: the decrypted region, then the
//! container's CPU space above it. `decrypt_region` is the ladders' one run: a phone's NOR as read off the chip
//! (`crate::nor`) takes it too.
//!
//! A DCT-4 build's data files (its packs) hold no key of their own: where the main image's header has the phone read
//! them enciphered, they are read with the image's ([`Decrypted::data_cipher`], [`DataCipher::decrypt`]). A WD2
//! variant's records in its core's window are deciphered with the core's ([`crate::wd2`]).
//!
//! The recovered key stays in this crate, inside these results: nothing returns, prints, logs or formats one.

use std::sync::Arc;

use ngfxe_bytes::{ReadAt, Source, Window};
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fw_core::{CipherId, Error, Limits, NodeId, Verdict};
use ngfxe_fw_crypt::{Candidates, Dispatch, Key, Region, Report};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::{span, verify};

use crate::Session;
use crate::phoenix::FlashFile;

/// `ngfxe-fw-mcu`'s image facts as the verification ladder's oracles: the end pointer, the MCU checksum, the banner
/// and a WD2 core's ROM digests are the image's facts (`verify`); a step they are not (the anchor, the netmonitor
/// table, a round trip, TIKU's window sum and entry, which the ladder decides itself) is `Unverifiable` here. The
/// digests are read over the decrypted image alone; [`decrypt_file`] reads them over the rest of the core too.
#[derive(Clone, Copy, Debug, Default)]
pub struct McuOracles;

impl ngfxe_fw_crypt::ImageOracles for McuOracles {
    fn verdict(&self, o: Oracle, plain: &[u8], base: u32) -> Verdict {
        match o {
            Oracle::EndPointer => verify::end_pointer(plain, base),
            Oracle::McuChecksum => verify::checksum(plain, base),
            Oracle::BannerGrammar => verify::banner(plain, base),
            Oracle::RomDigest => verify::rom_digest(plain, base, None),
            Oracle::Anchor4 | Oracle::NetmonTable | Oracle::RoundTrip | Oracle::WindowSum | Oracle::EntryArm => {
                Verdict::Unverifiable
            }
        }
    }
}

/// [`McuOracles`] over a container's CPU space (`cpu`, its offset 0 at the region's base): a WD2 core's ROM digests read
/// what lies past the decrypted region from it, plaintext there. Every other fact is [`McuOracles`]'.
struct CpuOracles<'a> {
    cpu: &'a dyn ReadAt,
}

impl ngfxe_fw_crypt::ImageOracles for CpuOracles<'_> {
    fn verdict(&self, o: Oracle, plain: &[u8], base: u32) -> Verdict {
        match o {
            Oracle::RomDigest => verify::rom_digest(plain, base, Some(self.cpu)),
            _ => ngfxe_fw_crypt::ImageOracles::verdict(&McuOracles, o, plain, base),
        }
    }
}

/// The key a decryption may try besides the image's own recovery: the user's. It is confirmed by the verification
/// ladder like any other, and never needed for a DCT4Crypt MCU (its key is recovered from its own bytes).
#[derive(Clone, Debug, Default)]
pub struct DecryptOpts {
    /// The user's key, tried last.
    pub user: Option<Key>,
}

/// A verified plaintext image.
#[derive(Clone, Debug)]
pub struct Decrypted {
    /// The plaintext, flat from the CPU space's base (holes read as `0xFF` after decryption).
    pub plain: Vec<u8>,
    /// The flash address of `plain[0]`.
    pub base: u32,
    /// The ladder's report (public: never the key).
    pub report: Report,
    /// The file's records.
    pub records: usize,
    /// What the file's payload is, as parsed.
    pub role: FlashContent,
    /// The key the image verified under, this crate's alone.
    pub(crate) key: Key,
}

impl Decrypted {
    /// What this image's build reads its data files with; `None` for an image of another cipher than DCT4Crypt, whose
    /// data files are never enciphered.
    #[must_use]
    pub fn data_cipher(&self) -> Option<DataCipher> {
        if self.report.cipher != CipherId::DCT4CRYPT {
            return None;
        }
        Some(DataCipher {
            header: McuHeader::parse(&self.plain)?,
            end: self.base.checked_add(span::mcu_span(&self.plain, self.base).bytes)?,
            key: self.key,
        })
    }
}

/// What a DCT-4 build reads its data files with: its main image's key, the range its header has the phone read in the
/// clear, and where the image ends. Only a verified image gives one; its `Debug` never shows the key.
#[derive(Clone, Debug)]
pub struct DataCipher {
    header: McuHeader,
    /// One past the image's last byte, as a flash address.
    end: u32,
    key: Key,
}

impl DataCipher {
    /// One past the main image's last byte, as a flash address.
    pub(crate) const fn image_end(&self) -> u32 {
        self.end
    }

    /// The CPU space of `f`, a data file of the build, in plaintext: its base address and its bytes. `None` where the
    /// build's header has the phone read that base in the clear ([`McuHeader::reads_clear`]): the file is plaintext as
    /// it stands.
    ///
    /// # Errors
    /// As [`FlashFile::flash_cpu`]'s; what reading the space fails with.
    pub fn decrypt(&self, f: &FlashFile) -> Result<Option<(u32, Vec<u8>)>, Error> {
        let (base, src) = f.flash_cpu()?;
        self.read(&src, base, base, src.len())
            .map(|plain| plain.map(|p| (base, p)))
    }

    /// `len` bytes in plaintext from flash address `at` of a data file whose CPU space `src` starts at `base`; `None`
    /// where the phone reads `base` in the clear.
    pub(crate) fn read(&self, src: &Source, base: u32, at: u32, len: u64) -> Result<Option<Vec<u8>>, Error> {
        if self.header.reads_clear(base) {
            return Ok(None);
        }
        let part: Source = Arc::new(Window::new(src.clone(), u64::from(at.saturating_sub(base)), len)?);
        ngfxe_fw_crypt::data::decrypt_data(&part, at, CipherId::DCT4CRYPT, self.key).map(Some)
    }
}

/// Decrypts and verifies a Phoenix file's CPU space (`f`): the profile its `C2`/`C3` choose, the ladders, no output
/// unless a key verifies.
///
/// # Errors
/// [`Error::Unsupported`] when no profile serves the file's `C2`/`C3`; the ladder's refusal otherwise (`Encrypted`
/// with the key state, `Rejected` by the plaintext guard, `Mismatch`, …).
pub fn decrypt_file(f: &FlashFile, opts: &DecryptOpts) -> Result<Decrypted, Error> {
    decrypt_with_cpu(f, opts).map(|(d, _)| d)
}

/// [`decrypt_file`], with the file's CPU space beside it: flattened over its bytes (holes and gaps `0xFF`), from
/// [`Decrypted::base`]. A WD2 core is laid from both ([`crate::wd2::lay`]): the window's plaintext, the space above it.
///
/// # Errors
/// As [`decrypt_file`].
pub(crate) fn decrypt_with_cpu(f: &FlashFile, opts: &DecryptOpts) -> Result<(Decrypted, Source), Error> {
    let c2 = f.model.token_value(0xC2);
    let c3: Vec<&[u8]> = f.model.token_values(0xC3).collect();
    let (disp, _) = ngfxe_fw_crypt::dispatch(c2, &c3);
    let disp = disp.ok_or_else(|| Error::unsupported(None, "a container whose C2/C3 no cipher profile serves"))?;
    let (base, cpu) = f.flash_cpu()?;
    let role = if !disp.serves(RegionRole::Mcu) && disp.serves(RegionRole::IsaWindow) {
        RegionRole::IsaWindow
    } else {
        RegionRole::Mcu
    };
    let mut src = cpu.clone();
    if role == RegionRole::IsaWindow {
        let mut head = [0u8; 0x200];
        src.read_exact_at(0, &mut head)?;
        if let Some(w) = ngfxe_fw_crypt::tiku::Window::parse(&head) {
            let end = u64::from(w.end).min(src.len());
            src = Arc::new(Window::new(src, 0, end)?);
        }
    }
    let oracles = CpuOracles { cpu: cpu.as_ref() };
    let d = decrypt_region(&Region { src, base, role }, &disp, opts, &oracles)?;
    let decrypted = Decrypted {
        plain: d.plain,
        base,
        report: d.report,
        records: f.model.records().len(),
        role: f.model.role,
        key: d.key,
    };
    Ok((decrypted, cpu))
}

/// Decrypts and verifies `region` under `disp`'s profile, with the image facts `oracles` answers ([`McuOracles`]): the
/// plaintext, the ladder's report and the key, which stays inside the facade. The one run of the ladders every
/// decryption here takes: a Phoenix file's CPU space ([`decrypt_file`]) and a phone's NOR as read (`crate::nor`).
///
/// # Errors
/// The ladder's refusal (`Encrypted` with the key state, `Rejected` by the plaintext guard, `InvalidArg`, …).
pub(crate) fn decrypt_region(
    region: &Region,
    disp: &Dispatch,
    opts: &DecryptOpts,
    oracles: &dyn ngfxe_fw_crypt::ImageOracles,
) -> Result<ngfxe_fw_crypt::Decrypted, Error> {
    let cand = Candidates { user: opts.user };
    ngfxe_fw_crypt::decrypt(region, disp, &cand, oracles).map_err(|r| r.error)
}

/// Decrypts and verifies the Phoenix file at `node` of `session` ([`decrypt_file`]), parsed under `limits`.
///
/// # Errors
/// What reading or parsing the node fails with; [`decrypt_file`]'s.
pub fn decrypt(session: &Session, node: NodeId, opts: &DecryptOpts, limits: &Limits) -> Result<Decrypted, Error> {
    let f = FlashFile::parse(crate::package::bytes(session, node)?, limits)?;
    decrypt_file(&f, opts)
}

/// Whether a verified report closed Nokia's own check (the ladder's `McuChecksum` step passed, a TIKU image's
/// `WindowSum` or a WD2 core's `RomDigest`): the factory's condition for a decrypted image, and the census's for a
/// `supported` one.
#[must_use]
pub fn checksum_closes(report: &Report) -> bool {
    report.steps.iter().any(|s| {
        matches!(s.oracle, Oracle::McuChecksum | Oracle::WindowSum | Oracle::RomDigest) && s.verdict == Verdict::Pass
    })
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use core::ops::Range;

    use ngfxe_fmt_phoenix::FlashContent;
    use ngfxe_fw_core::{CheckKind, Error, Gap, KeyMethod, KeyState, Limits, Outcome, Verdict};
    use ngfxe_fw_crypt::Report;
    use ngfxe_fw_crypt::lqc::Engine;
    use ngfxe_fw_crypt::tiku::SPEC;
    use ngfxe_fw_kb::ciphers::Oracle;
    use ngfxe_testkit::Rng;
    use ngfxe_testkit::synth::phoenix::{Token, container, records_from_image};
    use ngfxe_testkit::synth::tiku::wd2_core;

    use super::{DecryptOpts, checksum_closes, decrypt_file};
    use crate::phoenix::FlashFile;

    /// The core's length.
    const LEN: usize = 0x4_0000;
    /// Its window's end (the window starts at `0xA000`), where the decrypted region ends.
    const END: usize = 0x2_8000;
    /// Never written: the per-unit area, and 8 KiB above the window, inside the core's digest range.
    const HOLES: [Range<u32>; 2] = [0x12C..0x164, 0x3_8000..0x3_A000];
    /// A boot memory map's rows `(base, size, kind)`: three flash rows out of flash order (virtual `0x50020000` reads
    /// flash `0x30000`), SDRAM and four devices.
    const ROWS: [(u32, u32, u32); 8] = [
        (0x0000_0000, 0x0002_0000, 1),
        (0x0C00_0000, 0x0020_0000, 3),
        (0x0003_0000, 0x0001_0000, 1),
        (0x0A00_0000, 0x0100_0000, 2),
        (0x0002_0000, 0x0001_0000, 1),
        (0x0400_0000, 0x0080_0000, 3),
        (0x0800_0000, 0x0000_1000, 3),
        (0x0C12_0000, 0x0000_1000, 3),
    ];

    fn seed() -> u64 {
        Rng::seed_from_env(0x5EED_7610)
    }

    fn put(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// A map's count, its id (1), its rows and the zero word after them at `at`; the offset past them.
    fn put_map(b: &mut [u8], at: usize, rows: &[(u32, u32, u32)]) -> usize {
        put(b, at, rows.len() as u32);
        put(b, at + 4, 1);
        let mut o = at + 8;
        for &(base, size, kind) in rows {
            for v in [base, size, 0x3200_0020 | kind, 0] {
                put(b, o, v);
                o += 4;
            }
        }
        put(b, o, 0);
        o + 4
    }

    /// What the CPU reads of virtual `0x50009000..=0x5003FFFF` under [`ROWS`], written out by hand.
    fn reading(c: &[u8]) -> Vec<u8> {
        [0x9000..0x2_0000, 0x3_0000..0x4_0000, 0x2_0000..0x3_0000]
            .into_iter()
            .flat_map(|r| c[r].to_vec())
            .collect()
    }

    /// A plaintext WD2 core made in code (the testkit's: `B` vectors, the window `[0xA000, END)` named at `+0x174`, a
    /// firmware's share of zero halfwords in it), with two boot memory maps from `0x42C` (the first too short for the
    /// core's range), the holes reading `FF`, and the digest table: entry 0 all ones (no extension), entry 1 over
    /// `0x50009000..=0x5003FFFF` with the MD5 of [`reading`], or all ones when `table` is false.
    fn plain_core(seed: u64, table: bool) -> Vec<u8> {
        let mut c = wd2_core(LEN, END as u32, seed);
        let mut short = ROWS;
        short[4].1 = 0x8000;
        let past = put_map(&mut c, 0x42C, &short);
        put_map(&mut c, past, &ROWS);
        for h in HOLES {
            c[h.start as usize..h.end as usize].fill(0xFF);
        }
        c[0x8F00..0x8F30].fill(0xFF);
        if table {
            let md5 = ngfxe_digest::md5(&reading(&c));
            put(&mut c, 0x8F18, 0x5000_9000);
            put(&mut c, 0x8F1C, 0x5003_FFFF);
            c[0x8F20..0x8F30].copy_from_slice(&md5);
        }
        c
    }

    /// `plain` enciphered over its window under `key` by the crate's own cipher, as a Phoenix `A2` WD2 file: its
    /// records skip the holes.
    fn wd2_file(plain: &[u8], key: u16) -> FlashFile {
        let mut cipher = plain.to_vec();
        Engine::new(&SPEC).encrypt(&mut cipher[0xA000..END], 0xA000, key);
        let tokens = [Token::asciiz(0xC2, "WD2 BT2"), Token::asciiz(0xC3, "WD2 ALGORITHM")];
        let records = records_from_image(0, &cipher, 0x2000, &HOLES);
        FlashFile::parse(container(0xA2, &tokens, &records), &Limits::default()).unwrap()
    }

    fn step(r: &Report, o: Oracle) -> Option<Verdict> {
        r.steps.iter().find(|s| s.oracle == o).map(|s| s.verdict)
    }

    #[test]
    fn nokias_rom_digest_proves_a_wd2_core() {
        let mut r = Rng::seeded(seed());
        let plain = plain_core(r.u64(), true);
        let d = decrypt_file(&wd2_file(&plain, r.u16()), &DecryptOpts::default()).unwrap();
        assert_eq!(d.role, FlashContent::McuWd2);
        assert_eq!(d.report.key, KeyState::Recovered(KeyMethod::Statistical));
        assert_eq!(d.report.outcome, Outcome::Supported);
        assert_eq!(step(&d.report, Oracle::RomDigest), Some(Verdict::Pass));
        assert_eq!(
            step(&d.report, Oracle::EntryArm),
            Some(Verdict::NotApplicable),
            "B vectors"
        );
        assert_eq!(step(&d.report, Oracle::RoundTrip), Some(Verdict::Pass));
        assert!(
            d.report
                .checks
                .iter()
                .any(|c| c.kind == CheckKind::Wd2RomDigest && c.verdict == Verdict::Pass)
        );
        assert!(checksum_closes(&d.report));
        assert_eq!(
            d.plain,
            plain[..END],
            "the plaintext is the core through the window's end, as before"
        );
    }

    #[test]
    fn a_core_whose_digest_differs_is_refused() {
        let mut r = Rng::seeded(seed() ^ 1);
        let mut plain = plain_core(r.u64(), true);
        // a byte of the ROM above the window, changed after the digest was taken
        plain[0x3_0000] ^= 1;
        let e = decrypt_file(&wd2_file(&plain, r.u16()), &DecryptOpts::default()).unwrap_err();
        assert!(
            matches!(
                e,
                Error::Encrypted {
                    key: KeyState::NotRecovered { .. },
                    ..
                }
            ),
            "{e}"
        );
    }

    #[test]
    fn a_core_without_a_digest_table_stays_partial() {
        let mut r = Rng::seeded(seed() ^ 2);
        let plain = plain_core(r.u64(), false);
        let d = decrypt_file(&wd2_file(&plain, r.u16()), &DecryptOpts::default()).unwrap();
        assert_eq!(
            d.report.outcome,
            Outcome::Partial {
                missing: vec![Gap {
                    what: "DecryptOracle".into()
                }]
            }
        );
        assert_eq!(step(&d.report, Oracle::RomDigest), Some(Verdict::NotApplicable));
        assert!(!checksum_closes(&d.report));
        assert_eq!(d.plain, plain[..END]);
    }
}
