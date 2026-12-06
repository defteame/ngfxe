// SPDX-License-Identifier: MPL-2.0

//! Dispatch on `(C2 platform family, C3 algorithm)` against the kb's profile table.
//!
//! `C3` names the prommer's flash-algorithm family, not a cipher (the same `C3` appears on plaintext PPMs), so dispatch
//! only selects how a region *would* be transformed; the region's role, the MCU header's unencrypted-range rule
//! ([`crate::region`]) and the plaintext guard ([`crate::guard`]) decide whether anything is. An unmapped `C3` falls
//! back by `C2` family, never by guess, and is reported (`CRY0001`); with no known family nothing is dispatched.

use alloc::format;

use ngfxe_fw_core::Diagnostic;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_kb::ciphers::{self, CipherProfile, ProfileRow, RegionRole};

/// How the profile was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chosen {
    /// `(C2, C3)` is tabulated.
    Mapped,
    /// `C3` is not tabulated: the `C2` family's profile (`CRY0001`).
    FamilyFallback,
    /// A flat image without container tokens, by its MCU header magic.
    FlatImage,
}

/// A dispatched profile.
#[derive(Clone, Copy, Debug)]
pub struct Dispatch {
    /// The kb row.
    pub row: &'static ProfileRow,
    /// How it was chosen.
    pub chosen: Chosen,
}

impl Dispatch {
    /// The profile.
    #[must_use]
    pub const fn profile(&self) -> &'static CipherProfile {
        &self.row.profile
    }

    /// Whether the profile serves regions of `role`.
    #[must_use]
    pub fn serves(&self, role: RegionRole) -> bool {
        self.row.profile.roles.contains(&role)
    }
}

/// Dispatches a container's tokens: its `C2` and its `C3` tokens in container order (WD2 `.C1` files carry `C3`
/// twice; the first tabulated one decides). Values may carry their NUL. `None` when `C2` is absent or of no known
/// family; the diagnostic is `CRY0001` for a fallback.
#[must_use]
pub fn dispatch(c2: Option<&[u8]>, c3: &[&[u8]]) -> (Option<Dispatch>, Option<Diagnostic>) {
    let Some(c2) = c2 else {
        return (None, None);
    };
    for v in c3 {
        if let Some(row) = ciphers::serving(c2, v) {
            return (
                Some(Dispatch {
                    row,
                    chosen: Chosen::Mapped,
                }),
                None,
            );
        }
    }
    let shown = |v: &[u8]| {
        let v = v.strip_suffix(&[0]).unwrap_or(v);
        if v.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            alloc::string::String::from_utf8_lossy(v).into_owned()
        } else {
            format!("{} bytes, not printable", v.len())
        }
    };
    let c3_text = c3
        .first()
        .map_or_else(|| alloc::string::String::from("none"), |v| shown(v));
    match ciphers::family_fallback(c2) {
        Some(row) => (
            Some(Dispatch {
                row,
                chosen: Chosen::FamilyFallback,
            }),
            Some(codes::CRY0001.diag(format!(
                "C3 `{c3_text}` is not tabulated for C2 `{}`: the family's profile `{}` applies",
                shown(c2),
                row.profile.id
            ))),
        ),
        None => (None, None),
    }
}

/// The DCT-4 MCU header at the flash base: its magic ([`ciphers::DCT4_MCU_MAGIC`]), `F8 1F` at `+0x24` and `PeaK` at
/// `+0x28`, plaintext in both states.
#[must_use]
pub fn is_dct4_mcu_header(head: &[u8]) -> bool {
    ciphers::is_dct4_mcu_magic(head)
        && head.get(0x24..0x26) == Some(&[0xF8, 0x1F][..])
        && head.get(0x28..0x2C) == Some(&b"PeaK"[..])
}

/// The TIKU (DCT-4.5) MCU image: the plaintext little-endian vector table `18 F0 9F E5` (`LDR PC, [PC, #0x18]`) in
/// every vector but the reserved one at `+0x14`, and the header's two marks (`ngfxe_fw_core::tiku::marked`): the
/// word-swapped magic `7E AD 1B B6` at `+0x100` and `KaeP` at `+0x128` (the reserved vector reads `0` on the corpus's
/// RH-12 images \[C\]).
#[must_use]
pub fn is_tiku_mcu_header(head: &[u8]) -> bool {
    head.get(..32).is_some_and(|v| {
        v.chunks_exact(4)
            .enumerate()
            .all(|(i, w)| i == 5 || w == [0x18, 0xF0, 0x9F, 0xE5])
    }) && ngfxe_fw_core::tiku::marked(head)
}

/// Dispatches a flat MCU image that carries no container tokens (a corpus image, a dump), by its header: a DCT-4
/// header → `dct4crypt`; a TIKU header → `tiku.mcu`. The first bytes of the image are enough.
#[must_use]
pub fn dispatch_flat_mcu(head: &[u8]) -> Option<Dispatch> {
    let id = if is_dct4_mcu_header(head) {
        ngfxe_fw_core::CipherId::DCT4CRYPT
    } else if is_tiku_mcu_header(head) {
        ngfxe_fw_core::CipherId::TIKU_MCU
    } else {
        return None;
    };
    ciphers::profile(id).map(|row| Dispatch {
        row,
        chosen: Chosen::FlatImage,
    })
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_core::CipherId;
    use ngfxe_fw_kb::ciphers::RegionRole;

    use super::{Chosen, dispatch, dispatch_flat_mcu};

    #[test]
    fn tokens_dispatch_and_unmapped_c3_falls_back_by_family() {
        let (d, diag) = dispatch(Some(b"DCT4\0"), &[b"DCT4 ALGORITHM\0"]);
        let d = d.unwrap();
        assert_eq!((d.profile().id, d.chosen), (CipherId::DCT4CRYPT, Chosen::Mapped));
        assert!(diag.is_none() && d.serves(RegionRole::Mcu) && !d.serves(RegionRole::IsaWindow));
        let (d, diag) = dispatch(Some(b"DCT4"), &[b"NEW ALGORITHM"]);
        assert_eq!(d.map(|d| d.chosen), Some(Chosen::FamilyFallback));
        assert_eq!(diag.map(|d| alloc::format!("{}", d.code)).as_deref(), Some("CRY0001"));
        let (d, _) = dispatch(Some(b"TIKU BT2"), &[b"TIKU ALGORITHM"]);
        let d = d.unwrap();
        assert!(!d.serves(RegionRole::IsaWindow), "TIKU decrypts");
        // WD2 .C1 files carry C3 twice; BB5 has no profile; no C2, no dispatch
        let (d, _) = dispatch(Some(b"WD2 BT2"), &[b"??", b"WD2 ALGORITHM"]);
        assert_eq!(d.map(|d| d.profile().id), Some(CipherId::TIKU_WD2_ISA));
        assert!(dispatch(Some(b"BB5"), &[b"BB5 ALGORITHM"]).0.is_none());
        assert!(dispatch(None, &[b"DCT4 ALGORITHM"]).0.is_none());
    }

    #[test]
    fn flat_images_dispatch_by_header() {
        let mut dct4 = alloc::vec![0u8; 0x200];
        dct4[..4].copy_from_slice(&[0xAD, 0x7E, 0xB6, 0x1B]);
        dct4[0x24..0x26].copy_from_slice(&[0xF8, 0x1F]);
        dct4[0x28..0x2C].copy_from_slice(b"PeaK");
        assert_eq!(
            dispatch_flat_mcu(&dct4).map(|d| d.profile().id),
            Some(CipherId::DCT4CRYPT)
        );
        let mut tiku = alloc::vec![0u8; 0x200];
        for w in tiku[..32].chunks_exact_mut(4) {
            w.copy_from_slice(&[0x18, 0xF0, 0x9F, 0xE5]);
        }
        tiku[0x14..0x18].fill(0); // the reserved vector
        tiku[0x100..0x104].copy_from_slice(&[0x7E, 0xAD, 0x1B, 0xB6]);
        tiku[0x128..0x12C].copy_from_slice(b"KaeP");
        assert_eq!(
            dispatch_flat_mcu(&tiku).map(|d| d.profile().id),
            Some(CipherId::TIKU_MCU)
        );
        assert!(dispatch_flat_mcu(&[0u8; 0x200]).is_none());
    }
}
