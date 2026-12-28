// SPDX-License-Identifier: MPL-2.0

//! [`Integrity`]: are a node's bytes intact, and which checks passed.
//!
//! Integrity is diagnostic, never fatal by default: a failed check lowers a node's [`IntegrityState`] and emits a
//! diagnostic; the walk continues. The aggregation is the pure function [`aggregate_integrity`], here so that every
//! build (the minimal and emulator bundles included) fills it.

use alloc::vec::Vec;

use crate::diag::Span;

/// The aggregate state of a node's checks, worst last in the order
/// `Intact < Unverified < Salvaged < Mismatch < Truncated < Damaged`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntegrityState {
    /// Every applicable check passed (and at least one exists).
    Intact,
    /// No check exists for this node.
    Unverified,
    /// A truncated or damaged input from which intact members were still yielded, marked with byte ranges.
    Salvaged,
    /// A strong whole-object check (CRC-32, MD5, MCU checksum, RSA) failed but the bytes are complete.
    Mismatch,
    /// The container or record chain ends short.
    Truncated,
    /// A localised corruption (a bad CFDATA block, a zero block, a bad record sum) with intact bytes around it.
    Damaged,
}

impl IntegrityState {
    /// Severity rank: 0 for `Intact` up to 5 for `Damaged`.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            IntegrityState::Intact => 0,
            IntegrityState::Unverified => 1,
            IntegrityState::Salvaged => 2,
            IntegrityState::Mismatch => 3,
            IntegrityState::Truncated => 4,
            IntegrityState::Damaged => 5,
        }
    }

    /// The worse of two states.
    #[must_use]
    pub const fn worst(self, other: IntegrityState) -> IntegrityState {
        if other.rank() > self.rank() { other } else { self }
    }
}

/// A check's verdict. `NotApplicable` and `Unverifiable` never lower the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// The check holds.
    Pass,
    /// The check fails.
    Fail,
    /// The check does not apply (e.g. a stored checksum of 0 = not present).
    NotApplicable,
    /// The rule is unknown or cannot be evaluated (a verdict, not a failure).
    Unverifiable,
}

impl Verdict {
    /// Its name, as the tools print it and the census records it (`Pass`, `NotApplicable`, …).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Verdict::Pass => "Pass",
            Verdict::Fail => "Fail",
            Verdict::NotApplicable => "NotApplicable",
            Verdict::Unverifiable => "Unverifiable",
        }
    }
}

/// The normative check catalogue: one variant per check, each with a fixed formula and verdict rule. The formulas live
/// with the format crates and `ngfxe-digest`; this enum names them and says what a failure means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckKind {
    /// MS-CAB CFDATA XOR fold (`csum == 0` → not present).
    CfData,
    /// MD5 of an inflated InstallShield file against its descriptor.
    IsMd5,
    /// Each InstallShield 32 KiB DEFLATE chunk ends with `BFINAL = 1`.
    IsChunkFinal,
    /// CRC-32 of a zip entry.
    ZipCrc,
    /// CRC-32 of a 7z entry.
    SevenZCrc,
    /// CRC-32 of a RAR entry.
    RarCrc,
    /// CRC-32 of a Wise installer's stream: its inflated bytes against the CRC-32 stored after it.
    WiseCrc,
    /// The ZipCrypto check byte (the NFP key self-test).
    ZipCryptoCheckByte,
    /// An installer record chain consumes the overlay exactly to EOF or the Authenticode offset.
    ChainToEof,
    /// PE anomalies (a flag; never fails extraction).
    PeAnomaly,
    /// PFTW family A: the settings-blob cabinet size against the bytes left.
    ScgCabSize,
    /// `.dpc` directory self-consistency (weak: the format has no CRC).
    DpcDirectory,
    /// A gzip member's CRC-32 and ISIZE.
    GzipCrc,
    /// Phoenix record header one's-complement sum.
    FlsHeaderSum,
    /// Phoenix record data two's-complement sum.
    FlsDataSum,
    /// The Phoenix header's token count against the walk.
    FlsTokenCount,
    /// APE `0x28` record sums.
    Rec28DataSum,
    /// Bluetooth group length and XOR (`0x26`/`0x21`).
    BtLenXor,
    /// BB5 XOR of BE16 words.
    Bb5Xor16,
    /// BB5 `F7` block count.
    Bb5F7Count,
    /// DCT4Crypt: the decrypted 4-fold anchor is `FFFF`.
    Dct4Anchor4,
    /// The MCU end pointer (`NotApplicable` for the absent sentinels).
    McuEndPointer,
    /// The inclusive BE16 MCU checksum `[0x100, last]`.
    McuChecksum,
    /// TIKU: the LE16 sum of the plaintext over the cipher window to the end pointer, stored at `+0x170`.
    TikuWindowSum,
    /// WD2: the MD5 of each ROM range the digest table at `0x8F00` names, over the core as the CPU reads it (the
    /// window deciphered; `NotApplicable` without a table).
    Wd2RomDigest,
    /// PPM chunk sum (a stored 0 → not applicable).
    PpmChunkSum,
    /// FileManager CCITT CRC.
    FmanCrc,
    /// VPL-listed file CRC-32.
    VplCrc32,
    /// ULC2 RSA signature (reported; never changes the outcome).
    RsaSignature,
    /// The Adler-32 of the header before an image of a DCT-4 communicator's application processor.
    ApeHeaderAdler,
    /// The Adler-32 of that image's stored bytes.
    ApeDataAdler,
    /// BB5 certificates (always unverifiable).
    Bb5Cert,
    /// The SHA-1 a BB5 partition's certificate (its common header) carries of the partition's data, inflated for a
    /// compressed partition (measured on the BB5 corpus, the signature over it stays `Bb5Cert`).
    Bb5DataSha1,
    /// DCT3 FIASCO block sums.
    FiascoBlockSum,
}

/// What a failed check means for a node's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureClass {
    /// A localised corruption: the node is `Damaged`.
    Damaged,
    /// A chain that ends short: the node is `Truncated`.
    Truncated,
    /// A strong whole-object check: the node is `Mismatch`.
    Mismatch,
    /// Reported only: never lowers the state (PE anomalies, pairing, key self-tests, rules not derived).
    Flag,
}

impl CheckKind {
    /// What a `Fail` of this check means: `Damaged`, `Truncated` or `Mismatch` by the check's kind; a check that is
    /// reported but never damage is `Flag`.
    #[must_use]
    pub const fn on_fail(self) -> FailureClass {
        use CheckKind::{
            ApeDataAdler, ApeHeaderAdler, Bb5Cert, Bb5DataSha1, Bb5F7Count, Bb5Xor16, BtLenXor, CfData, ChainToEof,
            Dct4Anchor4, DpcDirectory, FiascoBlockSum, FlsDataSum, FlsHeaderSum, FlsTokenCount, FmanCrc, GzipCrc,
            IsChunkFinal, IsMd5, McuChecksum, McuEndPointer, PeAnomaly, PpmChunkSum, RarCrc, Rec28DataSum,
            RsaSignature, ScgCabSize, SevenZCrc, TikuWindowSum, VplCrc32, Wd2RomDigest, WiseCrc, ZipCrc,
            ZipCryptoCheckByte,
        };
        match self {
            CfData | IsChunkFinal | FlsHeaderSum | FlsDataSum | Rec28DataSum | BtLenXor | Bb5Xor16 | PpmChunkSum
            | FmanCrc | FiascoBlockSum | DpcDirectory | ApeHeaderAdler => FailureClass::Damaged,
            ChainToEof | ScgCabSize | FlsTokenCount | Bb5F7Count => FailureClass::Truncated,
            IsMd5 | ZipCrc | SevenZCrc | RarCrc | WiseCrc | GzipCrc | McuChecksum | TikuWindowSum | Wd2RomDigest
            | McuEndPointer | Dct4Anchor4 | VplCrc32 | RsaSignature | Bb5DataSha1 | ApeDataAdler => {
                FailureClass::Mismatch
            }
            PeAnomaly | ZipCryptoCheckByte | Bb5Cert => FailureClass::Flag,
        }
    }

    /// Its name in the catalogue, as the tools print it and the trials' goldens count it (`McuChecksum`, `IsMd5`, …).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            CheckKind::CfData => "CfData",
            CheckKind::IsMd5 => "IsMd5",
            CheckKind::IsChunkFinal => "IsChunkFinal",
            CheckKind::ZipCrc => "ZipCrc",
            CheckKind::SevenZCrc => "SevenZCrc",
            CheckKind::RarCrc => "RarCrc",
            CheckKind::WiseCrc => "WiseCrc",
            CheckKind::ZipCryptoCheckByte => "ZipCryptoCheckByte",
            CheckKind::ChainToEof => "ChainToEof",
            CheckKind::PeAnomaly => "PeAnomaly",
            CheckKind::ScgCabSize => "ScgCabSize",
            CheckKind::DpcDirectory => "DpcDirectory",
            CheckKind::GzipCrc => "GzipCrc",
            CheckKind::FlsHeaderSum => "FlsHeaderSum",
            CheckKind::FlsDataSum => "FlsDataSum",
            CheckKind::FlsTokenCount => "FlsTokenCount",
            CheckKind::Rec28DataSum => "Rec28DataSum",
            CheckKind::BtLenXor => "BtLenXor",
            CheckKind::Bb5Xor16 => "Bb5Xor16",
            CheckKind::Bb5F7Count => "Bb5F7Count",
            CheckKind::Dct4Anchor4 => "Dct4Anchor4",
            CheckKind::McuEndPointer => "McuEndPointer",
            CheckKind::McuChecksum => "McuChecksum",
            CheckKind::TikuWindowSum => "TikuWindowSum",
            CheckKind::Wd2RomDigest => "Wd2RomDigest",
            CheckKind::PpmChunkSum => "PpmChunkSum",
            CheckKind::FmanCrc => "FmanCrc",
            CheckKind::VplCrc32 => "VplCrc32",
            CheckKind::RsaSignature => "RsaSignature",
            CheckKind::ApeHeaderAdler => "ApeHeaderAdler",
            CheckKind::ApeDataAdler => "ApeDataAdler",
            CheckKind::Bb5Cert => "Bb5Cert",
            CheckKind::Bb5DataSha1 => "Bb5DataSha1",
            CheckKind::FiascoBlockSum => "FiascoBlockSum",
        }
    }
}

/// One check and its verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// The check.
    pub kind: CheckKind,
    /// Its verdict.
    pub verdict: Verdict,
    /// Where (a block, a record); `NodeId::SELF` in node-free code.
    pub span: Option<Span>,
}

impl Check {
    /// A check without a span.
    #[must_use]
    pub const fn new(kind: CheckKind, verdict: Verdict) -> Self {
        Check {
            kind,
            verdict,
            span: None,
        }
    }
}

/// A node's integrity: its aggregate state and the checks behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Integrity {
    /// The aggregate.
    pub state: IntegrityState,
    /// The checks.
    pub checks: Vec<Check>,
}

impl Integrity {
    /// A node with no checks.
    #[must_use]
    pub const fn unverified() -> Self {
        Integrity {
            state: IntegrityState::Unverified,
            checks: Vec::new(),
        }
    }

    /// Aggregates `checks` over the state of the layer below (see [`aggregate_integrity`]).
    #[must_use]
    pub fn from_checks(checks: Vec<Check>, below: Option<IntegrityState>, within_intact_prefix: bool) -> Self {
        let state = aggregate_integrity(&checks, below, within_intact_prefix);
        Integrity { state, checks }
    }
}

/// The pure aggregation: the worst candidate among the node's own failed checks, "no applicable
/// check" (`Unverified`) or "all applicable pass" (`Intact`), and the state of the layer below. A node whose bytes lie
/// wholly inside the intact prefix of a `Truncated`/`Damaged` parent takes `Salvaged` instead of the parent's state,
/// unless its own checks fail.
#[must_use]
pub fn aggregate_integrity(own: &[Check], below: Option<IntegrityState>, within_intact_prefix: bool) -> IntegrityState {
    let applicable = own.iter().any(|c| matches!(c.verdict, Verdict::Pass | Verdict::Fail));
    let mut state = if applicable {
        IntegrityState::Intact
    } else {
        IntegrityState::Unverified
    };
    let mut own_failed = false;
    for c in own {
        if c.verdict != Verdict::Fail {
            continue;
        }
        let s = match c.kind.on_fail() {
            FailureClass::Damaged => IntegrityState::Damaged,
            FailureClass::Truncated => IntegrityState::Truncated,
            FailureClass::Mismatch => IntegrityState::Mismatch,
            FailureClass::Flag => continue,
        };
        own_failed = true;
        state = state.worst(s);
    }
    if let Some(b) = below {
        let b = match b {
            IntegrityState::Truncated | IntegrityState::Damaged if within_intact_prefix && !own_failed => {
                IntegrityState::Salvaged
            }
            // a pass below says nothing about this node's own bytes
            IntegrityState::Intact | IntegrityState::Unverified => state,
            other => other,
        };
        state = state.worst(b);
    }
    state
}

#[cfg(test)]
mod tests {
    use super::{Check, CheckKind, FailureClass, IntegrityState as S, Verdict, aggregate_integrity};

    fn c(kind: CheckKind, verdict: Verdict) -> Check {
        Check::new(kind, verdict)
    }

    #[test]
    fn no_check_is_unverified_and_passes_are_intact() {
        assert_eq!(aggregate_integrity(&[], None, false), S::Unverified);
        assert_eq!(
            aggregate_integrity(&[c(CheckKind::IsMd5, Verdict::Pass)], None, false),
            S::Intact
        );
        assert_eq!(
            aggregate_integrity(&[c(CheckKind::Bb5Cert, Verdict::Unverifiable)], None, false),
            S::Unverified,
            "an unverifiable verdict never counts as a check that passed"
        );
    }

    #[test]
    fn failures_take_their_class_and_the_worst_wins() {
        let md5 = c(CheckKind::IsMd5, Verdict::Fail);
        let cf = c(CheckKind::CfData, Verdict::Fail);
        assert_eq!(
            aggregate_integrity(core::slice::from_ref(&md5), None, false),
            S::Mismatch
        );
        assert_eq!(aggregate_integrity(&[md5, cf], None, false), S::Damaged);
        assert_eq!(
            aggregate_integrity(&[c(CheckKind::PeAnomaly, Verdict::Fail)], None, false),
            S::Intact,
            "a flag never lowers the state"
        );
        assert_eq!(
            aggregate_integrity(&[c(CheckKind::ChainToEof, Verdict::Fail)], None, false),
            S::Truncated
        );
    }

    #[test]
    fn the_layer_below_folds_in_and_intact_prefix_members_are_salvaged() {
        let pass = [c(CheckKind::IsMd5, Verdict::Pass)];
        assert_eq!(aggregate_integrity(&pass, Some(S::Truncated), false), S::Truncated);
        assert_eq!(aggregate_integrity(&pass, Some(S::Truncated), true), S::Salvaged);
        assert_eq!(aggregate_integrity(&pass, Some(S::Damaged), true), S::Salvaged);
        assert_eq!(aggregate_integrity(&pass, Some(S::Intact), false), S::Intact);
        assert_eq!(aggregate_integrity(&[], Some(S::Intact), false), S::Unverified);
        let fail = [c(CheckKind::IsMd5, Verdict::Fail)];
        assert_eq!(
            aggregate_integrity(&fail, Some(S::Truncated), true),
            S::Truncated,
            "own failures keep the parent's state"
        );
        assert_eq!(aggregate_integrity(&pass, Some(S::Mismatch), false), S::Mismatch);
    }

    /// Every kind has a failure class (`on_fail`'s match names each); the checks that are reported only are flags.
    #[test]
    fn the_reported_only_checks_are_flags() {
        use CheckKind::{Bb5Cert, PeAnomaly, ZipCryptoCheckByte};
        for k in [PeAnomaly, ZipCryptoCheckByte, Bb5Cert] {
            assert_eq!(k.on_fail(), FailureClass::Flag, "{k:?}");
        }
        assert_eq!(CheckKind::CfData.on_fail(), FailureClass::Damaged);
        assert_eq!(CheckKind::ChainToEof.on_fail(), FailureClass::Truncated);
        assert_eq!(CheckKind::IsMd5.on_fail(), FailureClass::Mismatch);
        // a stream's CRC-32, as a zip, 7z or RAR member's: a strong whole-object check
        assert_eq!(CheckKind::WiseCrc.on_fail(), FailureClass::Mismatch);
    }

    #[test]
    fn worst_is_an_order() {
        assert_eq!(S::Intact.worst(S::Damaged), S::Damaged);
        assert_eq!(S::Damaged.worst(S::Truncated), S::Damaged);
        assert_eq!(S::Salvaged.worst(S::Unverified), S::Salvaged);
    }

    /// The spellings the tools print, pinned: the census's verdicts and the trials' check counts.
    #[test]
    fn spellings() {
        let verdicts = [
            Verdict::Pass,
            Verdict::Fail,
            Verdict::NotApplicable,
            Verdict::Unverifiable,
        ];
        let names: alloc::vec::Vec<&str> = verdicts.iter().map(|v| v.name()).collect();
        assert_eq!(names, ["Pass", "Fail", "NotApplicable", "Unverifiable"]);
        assert_eq!(CheckKind::McuChecksum.name(), "McuChecksum");
        assert_eq!(CheckKind::WiseCrc.name(), "WiseCrc");
        assert_eq!(CheckKind::Bb5DataSha1.name(), "Bb5DataSha1");
    }
}
