// SPDX-License-Identifier: MPL-2.0

//! A Phoenix flash file's CPU space decrypted and verified: the profile chosen by its `C2`/`C3` tokens
//! (`ngfxe-fw-crypt`'s dispatch), the key ladder, and the verification ladder with `ngfxe-fw-mcu`'s image facts as the
//! oracles; no plaintext unless a key verifies. The chain `installer → .dpc → Phoenix → DCT4Crypt → MCU`
//! (`tests/tests/dct4_chain.rs`) as one operation, the factory's and `ngfxe-fw decrypt`'s, for a DCT-4 MCU image, a
//! TIKU MCU image and a WD2 core's ISA window (a WD2 core's region is its CPU space through the window's end; the EKA1
//! ROM above it is plaintext). [`decrypt_region`] is the ladders' one run: a phone's NOR as read off the chip
//! (`crate::nor`) takes it too.
//!
//! The recovered key stays in the crypt crate's result; nothing here prints, logs or formats one.

use std::sync::Arc;

use ngfxe_bytes::Window;
use ngfxe_fmt_phoenix::FlashContent;
use ngfxe_fw_core::{Error, Limits, NodeId, Verdict};
use ngfxe_fw_crypt::{Candidates, Dispatch, Key, Region, Report};
use ngfxe_fw_kb::ciphers::{Oracle, RegionRole};
use ngfxe_fw_mcu::verify;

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
    let (plain, report) = decrypt_region(&Region { src, base, role }, &disp, opts)?;
    Ok(Decrypted {
        plain,
        base,
        report,
        records: f.model.records().len(),
        role: f.model.role,
    })
}

/// Decrypts and verifies `region` under `disp`'s profile, with the image facts as the oracles ([`McuOracles`]): the
/// plaintext and the ladder's report, never the key. The one run of the ladders every decryption here takes: a Phoenix
/// file's CPU space ([`decrypt_file`]) and a phone's NOR as read (`crate::nor`).
///
/// # Errors
/// The ladder's refusal (`Encrypted` with the key state, `Rejected` by the plaintext guard, `InvalidArg`, …).
pub fn decrypt_region(region: &Region, disp: &Dispatch, opts: &DecryptOpts) -> Result<(Vec<u8>, Report), Error> {
    let cand = Candidates { user: opts.user };
    match ngfxe_fw_crypt::decrypt(region, disp, &cand, &McuOracles) {
        Ok(d) => Ok((d.plain, d.report)),
        Err(r) => Err(r.error),
    }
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
