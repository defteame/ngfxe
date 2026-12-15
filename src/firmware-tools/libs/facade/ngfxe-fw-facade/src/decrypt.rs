// SPDX-License-Identifier: MPL-2.0

//! A Phoenix flash file's CPU space decrypted and verified: the profile chosen by its `C2`/`C3` tokens
//! (`ngfxe-fw-crypt`'s dispatch), the key ladder, and the verification ladder with `ngfxe-fw-mcu`'s image facts as the
//! oracles; no plaintext unless a key verifies. The chain `installer → .dpc → Phoenix → DCT4Crypt → MCU`
//! (`tests/tests/dct4_chain.rs`) as one operation, the factory's and `ngfxe-fw decrypt`'s, for a DCT-4 MCU image, a
//! TIKU MCU image and a WD2 core's ISA window (a WD2 core's region is its CPU space through the window's end; the EKA1
//! ROM above it is plaintext). `decrypt_region` is the ladders' one run: a phone's NOR as read off the chip
//! (`crate::nor`) takes it too.
//!
//! A DCT-4 build's data files (its packs) hold no key of their own: where the main image's header has the phone read
//! them enciphered, they are read with the image's ([`Decrypted::data_cipher`], [`DataCipher::decrypt`]).
//!
//! The recovered key stays inside these results; nothing here prints, logs or formats one.

use std::sync::Arc;

use ngfxe_bytes::{Source, Window};
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fw_core::{CipherId, Error, Limits, NodeId, Verdict};
use ngfxe_fw_crypt::{Candidates, Dispatch, Key, Region, Report};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_mcu::{span, verify};

use crate::Session;
use crate::phoenix::FlashFile;

/// `ngfxe-fw-mcu`'s image facts as the verification ladder's oracles: the end pointer, the MCU checksum and the
/// banner are the image's facts (`verify`); a step they are not (the anchor, the netmonitor table, a round trip,
/// TIKU's window sum and entry, which the ladder decides itself) is `Unverifiable` here.
#[derive(Clone, Copy, Debug, Default)]
pub struct McuOracles;

impl ngfxe_fw_crypt::ImageOracles for McuOracles {
    fn verdict(&self, o: Oracle, plain: &[u8], base: u32) -> Verdict {
        match o {
            Oracle::EndPointer => verify::end_pointer(plain, base),
            Oracle::McuChecksum => verify::checksum(plain, base),
            Oracle::BannerGrammar => verify::banner(plain, base),
            Oracle::Anchor4 | Oracle::NetmonTable | Oracle::RoundTrip | Oracle::WindowSum | Oracle::EntryArm => {
                Verdict::Unverifiable
            }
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
    /// The key the image verified under (private).
    key: Key,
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
    let c2 = f.model.token_value(0xC2);
    let c3: Vec<&[u8]> = f.model.token_values(0xC3).collect();
    let (disp, _) = ngfxe_fw_crypt::dispatch(c2, &c3);
    let disp = disp.ok_or_else(|| Error::unsupported(None, "a container whose C2/C3 no cipher profile serves"))?;
    let (base, mut src) = f.flash_cpu()?;
    let role = if !disp.serves(RegionRole::Mcu) && disp.serves(RegionRole::IsaWindow) {
        RegionRole::IsaWindow
    } else {
        RegionRole::Mcu
    };
    if role == RegionRole::IsaWindow {
        let mut head = [0u8; 0x200];
        src.read_exact_at(0, &mut head)?;
        if let Some(w) = ngfxe_fw_crypt::tiku::Window::parse(&head) {
            let end = u64::from(w.end).min(src.len());
            src = Arc::new(Window::new(src, 0, end)?);
        }
    }
    let d = decrypt_region(&Region { src, base, role }, &disp, opts)?;
    Ok(Decrypted {
        plain: d.plain,
        base,
        report: d.report,
        records: f.model.records().len(),
        role: f.model.role,
        key: d.key,
    })
}

/// Decrypts and verifies `region` under `disp`'s profile, with the image facts as the oracles ([`McuOracles`]): the
/// plaintext, the ladder's report and the key, which stays inside the facade. The one run of the ladders every
/// decryption here takes: a Phoenix file's CPU space ([`decrypt_file`]) and a phone's NOR as read (`crate::nor`).
///
/// # Errors
/// The ladder's refusal (`Encrypted` with the key state, `Rejected` by the plaintext guard, `InvalidArg`, …).
pub(crate) fn decrypt_region(
    region: &Region,
    disp: &Dispatch,
    opts: &DecryptOpts,
) -> Result<ngfxe_fw_crypt::Decrypted, Error> {
    let cand = Candidates { user: opts.user };
    ngfxe_fw_crypt::decrypt(region, disp, &cand, &McuOracles).map_err(|r| r.error)
}

/// Decrypts and verifies the Phoenix file at `node` of `session` ([`decrypt_file`]), parsed under `limits`.
///
/// # Errors
/// What reading or parsing the node fails with; [`decrypt_file`]'s.
pub fn decrypt(session: &Session, node: NodeId, opts: &DecryptOpts, limits: &Limits) -> Result<Decrypted, Error> {
    let f = FlashFile::parse(crate::package::bytes(session, node)?, limits)?;
    decrypt_file(&f, opts)
}

/// Whether a verified report closed Nokia's stored checksum (the ladder's `McuChecksum` step passed, or a TIKU image's
/// `WindowSum`): the factory's condition for a decrypted image.
#[must_use]
pub fn checksum_closes(report: &Report) -> bool {
    report
        .steps
        .iter()
        .any(|s| matches!(s.oracle, Oracle::McuChecksum | Oracle::WindowSum) && s.verdict == Verdict::Pass)
}
