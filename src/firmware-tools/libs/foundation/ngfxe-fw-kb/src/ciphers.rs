// SPDX-License-Identifier: MPL-2.0

//! The cipher profiles, dispatched on a Phoenix container's `(C2 platform, C3 algorithm)` tokens (`prior:work`: the
//! dispatch table, the key and verification ladders, the TIKU/WD2 cipher), and the types a profile is written in
//! ([`CipherProfile`], its [`RegionRole`]s, [`KeySource`] and [`Oracle`] ladders, [`ProfileStatus`]). `ngfxe-fw-crypt`
//! interprets them; adding or amending a profile is a table change, never an API change.
//!
//! C3 names the prommer's flash-algorithm family, not a cipher, so a profile says how a region *would* be transformed;
//! the region's role and the plaintext guard decide whether anything is. No key value appears here or anywhere in the
//! repository; the anchor value is the anchor's known plaintext, an algorithm fact.
//!
//! The DCT-4 MCU header's magic ([`DCT4_MCU_MAGIC`]) is here too: a format reader and the cipher both test it.

use ngfxe_fw_core::vocab::{CipherId, Endian};

/// The role of a region a cipher profile serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegionRole {
    /// An MCU software image.
    Mcu,
    /// The WD2 ISA window.
    IsaWindow,
    /// A loader (`.fia`, `.fg`, `.adl`).
    Loader,
}

/// Whether a cipher profile decrypts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProfileStatus {
    /// Verified: decrypts, with the verification ladder.
    Verified,
}

/// A key-recovery method of a profile's ordered ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    /// A redundant `0xFFFF` anchor at `off` (4-fold for DCT4).
    Anchor {
        /// Offset from `flash_base`.
        off: u32,
        /// How many anchor halfwords must agree.
        redundancy: u8,
    },
    /// Modal halfword and entropy drop; low confidence, flagged.
    Statistical,
    /// TIKU/WD2: the image's stored checksum over the cipher window (`+0x170`): every key whose plaintext sums to it,
    /// ranked by the count of plaintext `0x0000` halfwords.
    WindowSum,
    /// Supplied by the caller through `KeyProvider`.
    User,
}

/// A verification step of a profile's ordered ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Oracle {
    /// The 4-fold anchor decrypts to `0xFFFF`.
    Anchor4,
    /// The end pointer is valid.
    EndPointer,
    /// The inclusive MCU checksum matches.
    McuChecksum,
    /// The banner parses.
    BannerGrammar,
    /// The netmonitor table decodes.
    NetmonTable,
    /// A decrypt/encrypt round trip (never sufficient alone: it passes even with the codebooks swapped).
    RoundTrip,
    /// TIKU/WD2: the plaintext's sum over the cipher window equals the stored checksum (`+0x170`).
    WindowSum,
    /// TIKU/WD2: the reset entry the header names (`+0x1E0`), when it lies in the cipher window, decrypts to an
    /// always-condition ARM instruction.
    EntryArm,
    /// WD2: Nokia's ROM digests (the table at `0x8F00`: the MD5 of each range the boot checks) match the core as the CPU
    /// reads it, the window deciphered; the core's entry covers the window, so a match proves the key.
    RomDigest,
}

impl Oracle {
    /// Its name as the tools print it and the census records a ladder step (`Anchor4`, `McuChecksum`, …); the digest
    /// spells it its own way (`canon`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Oracle::Anchor4 => "Anchor4",
            Oracle::EndPointer => "EndPointer",
            Oracle::McuChecksum => "McuChecksum",
            Oracle::BannerGrammar => "BannerGrammar",
            Oracle::NetmonTable => "NetmonTable",
            Oracle::RoundTrip => "RoundTrip",
            Oracle::WindowSum => "WindowSum",
            Oracle::EntryArm => "EntryArm",
            Oracle::RomDigest => "RomDigest",
        }
    }
}

/// A cipher profile: pure data, tabulated here and interpreted by `ngfxe-fw-crypt`.
#[derive(Clone, Copy, Debug)]
pub struct CipherProfile {
    /// The cipher.
    pub id: CipherId,
    /// The `C2` platform families served.
    pub c2: &'static [&'static str],
    /// The `C3` algorithm tokens served.
    pub c3: &'static [&'static str],
    /// The roles served.
    pub roles: &'static [RegionRole],
    /// Halfword byte order.
    pub halfword: Endian,
    /// The flash base the offsets count from.
    pub flash_base: u32,
    /// Where ciphertext begins, from `flash_base`.
    pub crypt_start: u32,
    /// The ordered key-recovery ladder.
    pub key_sources: &'static [KeySource],
    /// The ordered verification ladder.
    pub oracles: &'static [Oracle],
    /// Whether the profile decrypts.
    pub status: ProfileStatus,
}

/// One profile row: the profile plus the parameters the kb keeps next to it.
#[derive(Clone, Copy, Debug)]
pub struct ProfileRow {
    /// The profile.
    pub profile: CipherProfile,
    /// The known plaintext of the key anchor (`0xFFFF` for DCT4Crypt), when the ladder has an anchor.
    pub anchor_value: Option<u16>,
    /// Where it was measured.
    pub src: &'static str,
}

/// Every profile; `key_sources` and `oracles` are ordered ladders.
pub const CIPHER_PROFILES: &[ProfileRow] = &[
    ProfileRow {
        profile: CipherProfile {
            id: CipherId::DCT4CRYPT,
            c2: &["DCT4"],
            c3: &[
                "DCT4 ALGORITHM",
                "DCT4 HITCHHIKER ALGORITHM",
                "MX/ORCA ALGORITHM",
                "DCT4 & BT ALGORITHM",
            ],
            roles: &[RegionRole::Mcu],
            halfword: Endian::Big,
            flash_base: 0x0100_0000,
            crypt_start: 0x84,
            key_sources: &[
                KeySource::Anchor {
                    off: 0x84,
                    redundancy: 4,
                },
                KeySource::Statistical,
                KeySource::User,
            ],
            oracles: &[
                Oracle::Anchor4,
                Oracle::EndPointer,
                Oracle::McuChecksum,
                Oracle::BannerGrammar,
                Oracle::RoundTrip,
            ],
            status: ProfileStatus::Verified,
        },
        // the plaintext of the 4-fold anchor at flash_base + 0x84 (decr.c records 0x5E80 for the CDMA 2280 RH-17,
        // unverified)
        anchor_value: Some(0xFFFF),
        src: "prior:work: the C3 counts 6,134/2/11/4, the dispatch table, the key and verification ladders; the anchor \
              recovers the key on 597 of 598 archive MCU images",
    },
    ProfileRow {
        profile: CipherProfile {
            id: CipherId::TIKU_MCU,
            c2: &["TIKU BT2"],
            c3: &[
                "TIKU ALGORITHM",
                "TIKU MON CSM",
                "TIKU EIJA SSR",
                "TIKU MU MON CSM",
                "TIKU & BT ALGORITHM",
            ],
            roles: &[RegionRole::Mcu],
            halfword: Endian::Little,
            flash_base: 0x0000_0000,
            // the lowest window start (0x1F4..0x1FF is a constant plaintext tail); the window itself is the image's own
            // descriptor at +0x174 (0x200 on every build but the 7600's 0x20000, measured)
            crypt_start: 0x200,
            // Nokia's own checksum at +0x170 first; the statistical mode and the user's key behind it
            key_sources: &[KeySource::WindowSum, KeySource::Statistical, KeySource::User],
            oracles: &[Oracle::WindowSum, Oracle::EntryArm, Oracle::RoundTrip],
            status: ProfileStatus::Verified,
        },
        anchor_value: None,
        src: "measured: the stored checksum closes on 72 of 72 TIKU MCU images, the entry decodes on all 72; \
              prior:work: the TIKU/WD2 cipher",
    },
    ProfileRow {
        profile: CipherProfile {
            id: CipherId::TIKU_WD2_ISA,
            c2: &["WD2 BT2"],
            c3: &["WD2 ALGORITHM", "WD2 & BT ALGORITHM", "STARSHIP & BT ALGORITHM"],
            roles: &[RegionRole::IsaWindow],
            halfword: Endian::Little,
            flash_base: 0x0000_0000,
            // the ISA window [0xA000, end) that the 0x174 descriptor names on the measured WD2 cores
            crypt_start: 0xA000,
            // no checksum is stored for the window: the statistical mode (measured: equal to the most likely key on 96
            // of 96 core windows), then the user's key
            key_sources: &[KeySource::Statistical, KeySource::User],
            // Nokia's ROM digests at 0x8F00 first: the core's entry covers the window, so its match proves the key
            // (Supported); a core without a table stays Partial
            oracles: &[Oracle::RomDigest, Oracle::EntryArm, Oracle::RoundTrip],
            status: ProfileStatus::Verified,
        },
        anchor_value: None,
        src: "measured: 96 of 96 distinct core windows of 7 image lines decrypt; the ROM digests at 0x8F00 match the \
              decrypted core on 110 of the library's 124 distinct WD2 cores, every one but the 7650's, which hold no \
              table; prior:work: the TIKU/WD2 cipher's WD2 window",
    },
];

/// The DCT-4 MCU header's magic at [`DCT4CRYPT`](CipherId::DCT4CRYPT)'s `flash_base`, in the plaintext below its
/// `crypt_start`: `AD 7E B6 1A` on 93 of 100 measured MCU builds, `…1B` on the other 7 (2007–08). A Phoenix
/// container's MCU role and the cipher's DCT-4 header test both key on it.
pub const DCT4_MCU_MAGIC: [[u8; 4]; 2] = [[0xAD, 0x7E, 0xB6, 0x1A], [0xAD, 0x7E, 0xB6, 0x1B]];

/// Whether `head` begins with a [`DCT4_MCU_MAGIC`].
#[must_use]
pub fn is_dct4_mcu_magic(head: &[u8]) -> bool {
    head.get(..4)
        .is_some_and(|m| DCT4_MCU_MAGIC.iter().any(|v| v.as_slice() == m))
}

/// The profile with id `id`.
#[must_use]
pub fn profile(id: CipherId) -> Option<&'static ProfileRow> {
    CIPHER_PROFILES.iter().find(|p| p.profile.id == id)
}

/// The profile that serves `(c2, c3)` exactly (each value without its NUL, or with it), if one is tabulated.
#[must_use]
pub fn serving(c2: &[u8], c3: &[u8]) -> Option<&'static ProfileRow> {
    let strip = |v: &'static [u8], w: &[u8]| v == w.strip_suffix(&[0]).unwrap_or(w);
    CIPHER_PROFILES.iter().find(|p| {
        p.profile.c2.iter().any(|v| strip(v.as_bytes(), c2)) && p.profile.c3.iter().any(|v| strip(v.as_bytes(), c3))
    })
}

/// The profile a `C2` family falls back to when its `C3` is not tabulated: the family's first (by family, never by
/// guess).
#[must_use]
pub fn family_fallback(c2: &[u8]) -> Option<&'static ProfileRow> {
    let c2 = c2.strip_suffix(&[0]).unwrap_or(c2);
    CIPHER_PROFILES
        .iter()
        .find(|p| p.profile.c2.iter().any(|v| v.as_bytes() == c2))
}
