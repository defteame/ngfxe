// SPDX-License-Identifier: MPL-2.0

//! Family A launcher overlays (`installer.pftw4`): the InstallShield 6/7 one-exe launcher (PackageForTheWeb 2/4
//! `stub32i.exe`) of 1,194 archive packages, 2001–2008.
//!
//! ```text
//! overlay+0      u32le  L          (5,510 … 5,635 measured)
//! overlay+4      L bytes          the settings blob, obfuscated: plain[i] = !swap_nibbles(blob[i]) ^ "a…z"[i % 26]
//! overlay+4+L    MS-CAB           one MSZIP folder, setID 12345, flags 0 → Disk1\setup.ini … data1.hdr, dataN.cab
//! ```
//!
//! Recognition is structural and exact \[C\] (0 false positives or negatives over 1,194): the blob decodes to
//! `SCG\x01` and a valid CFHEADER sits at `overlay + 4 + L`. Scanning for the first `MSCF` would find family B's LZX
//! engine cabinet instead. The cabinet's members are the container's entries (`Disk1\…`, or bare names on 255
//! packages).
//!
//! Checks: `ScgCabSize` (the blob's `+0x04` = the cabinet's `cbCabinet`, which must fit the bytes left: a free
//! truncation check) and the cabinet's own. Of the blob only the magic and the cabinet size are read ([`Settings`]):
//! its TLV tail after the UI string table (the version string, tag `0x05`; the build time, tag `0x14`, a `SYSTEMTIME`;
//! the build path, tag `0x0D`, which names build servers and users: private) is not.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::format::{Candidate, Container, Format, FormatRole, Probe, ProbeFit};
use ngfxe_fw_core::read::{bad, read_exact};
use ngfxe_fw_core::{Check, CheckKind, Error, FormatId, OpCtx, Source, Span, Verdict};

use crate::mscf::{self, CabContainer, Cabinet};

/// `installer.pftw4`.
pub const PFTW4: FormatId = FormatId::new("installer.pftw4");

/// The blob's key: the lower-case alphabet (an algorithm constant).
const KEY: &[u8; 26] = b"abcdefghijklmnopqrstuvwxyz";
/// The plain blob's magic.
pub const SCG_MAGIC: [u8; 4] = *b"SCG\x01";
/// The largest settings blob accepted (5,510…5,635 bytes measured; generous).
const BLOB_MAX: u32 = 1 << 20;

/// Decodes the settings blob.
#[must_use]
pub fn deobfuscate(blob: &[u8]) -> Vec<u8> {
    blob.iter()
        .zip(KEY.iter().cycle())
        .map(|(&b, &k)| !b.rotate_left(4) ^ k)
        .collect()
}

/// The settings blob, as far as it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// `+0x04`: the following cabinet's `cbCabinet`.
    pub cab_size: u32,
}

/// Parses a plain blob: the magic and the cabinet size.
///
/// # Errors
/// `Error::Format` when the magic is wrong or the blob is shorter than 8 bytes.
pub fn settings(plain: &[u8]) -> Result<Settings, Error> {
    if plain.get(..4) != Some(&SCG_MAGIC) {
        return Err(bad(PFTW4, 4, "settings blob magic"));
    }
    let cab_size = le_u32(plain, 4).ok_or_else(|| bad(PFTW4, 8, "settings blob cabinet size"))?;
    Ok(Settings { cab_size })
}

/// The family-A structure at the head of an overlay: `(L, cabinet header)` when the blob decodes to `SCG\x01` and
/// a CFHEADER follows it (the whole rule needs `4 + L + 36` bytes of head).
#[must_use]
pub fn detect(head: &[u8]) -> Option<(u32, Option<mscf::Header>)> {
    let l = le_u32(head, 0)?;
    if !(8..=BLOB_MAX).contains(&l) {
        return None;
    }
    let magic = deobfuscate(head.get(4..8)?);
    if magic.as_slice() != SCG_MAGIC {
        return None;
    }
    let cab_at = 4usize.checked_add(usize::try_from(l).ok()?)?;
    Some((l, head.get(cab_at..).and_then(mscf::header)))
}

/// The `installer.pftw4` format.
#[derive(Clone, Copy, Debug, Default)]
pub struct PftwFormat;

impl Format for PftwFormat {
    fn id(&self) -> FormatId {
        PFTW4
    }

    fn role(&self) -> FormatRole {
        FormatRole::Transport
    }

    fn priority(&self) -> i16 {
        10
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let Some((l, cab)) = detect(p.head) else {
            return;
        };
        let cab_at = 4 + u64::from(l);
        match cab {
            Some(h) => {
                let fit = if cab_at.saturating_add(u64::from(h.cb_cabinet)) > p.len {
                    ProbeFit::Truncated
                } else {
                    ProbeFit::Exact
                };
                out.push(
                    Candidate::new(PFTW4, 95, fit)
                        .because("u32 L + settings blob `SCG\\x01`", Some(0..8))
                        .because("CFHEADER at overlay + 4 + L", Some(cab_at..cab_at.saturating_add(36))),
                );
            }
            // the blob alone: the cabinet is past the probe window or cut short
            None if cab_at.saturating_add(36) > p.head.len() as u64 => out.push(
                Candidate::new(PFTW4, 70, ProbeFit::Truncated).because("u32 L + settings blob `SCG\\x01`", Some(0..8)),
            ),
            None => {}
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let head = read_exact(src, 0, 8.min(src.len()), 8, "launcher head", PFTW4)?;
        let l = le_u32(&head, 0).ok_or_else(|| bad(PFTW4, 0, "settings blob length"))?;
        if !(8..=BLOB_MAX).contains(&l) {
            return Err(bad(PFTW4, 0, "settings blob length"));
        }
        let blob = read_exact(src, 4, u64::from(l), u64::from(BLOB_MAX), "settings blob", PFTW4)?;
        let plain = deobfuscate(&blob);
        let s = settings(&plain)?;
        let cab_at = 4 + u64::from(l);
        let cab = Cabinet::open(src, cab_at, ctx)?;
        let left = src.len().saturating_sub(cab_at);
        let size_ok = s.cab_size == cab.header.cb_cabinet && u64::from(s.cab_size) <= left;
        let mut c = CabContainer::new(cab);
        let mut check = Check::new(
            CheckKind::ScgCabSize,
            if size_ok { Verdict::Pass } else { Verdict::Fail },
        );
        check.span = Some(Span::here(4..8 + 4));
        c.push_check(check);
        if !size_ok {
            c.push_diag(codes::IS0201.diag(format!(
                "the blob names a {}-byte cabinet; {} bytes follow it",
                s.cab_size, left
            )));
        }
        Ok(Box::new(c))
    }
}

#[cfg(test)]
mod tests {
    use super::{deobfuscate, settings};
    use ngfxe_testkit::synth::pftw;

    #[test]
    fn the_blob_decodes_to_its_cabinet_size() {
        let p = pftw::settings(1234);
        assert_eq!(deobfuscate(&pftw::obfuscate(&p)), p);
        assert_eq!(settings(&p).unwrap().cab_size, 1234);
        assert!(settings(b"SCG\x02\0\0\0\0").is_err());
        assert!(settings(b"SCG\x01\0\0\0").is_err());
    }
}
