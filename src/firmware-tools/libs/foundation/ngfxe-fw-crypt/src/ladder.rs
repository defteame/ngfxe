// SPDX-License-Identifier: MPL-2.0

//! The key-recovery ladder and the verification ladder: a decrypt is proven, never assumed.
//!
//! Keys: an ordered ladder, never a brute force: the profile's `key_sources` run in order and the first key the
//! verification ladder accepts wins: the 4-fold anchor (an MCU's plaintext at `flash_base + 0x84` is `FFFF` four times;
//! the first halfword fixes the key and the other three confirm it, so a file that is not DCT4Crypt ciphertext is
//! refused, not destroyed); the statistical mode, low confidence; the user's key last. Each method that applies to the
//! region's role is recorded as tried; a region no method recovers is `NotRecovered { tried }`, never a guess.
//!
//! Verification before any output: the profile's `oracles` run in increasing strength and each verdict is kept.
//! This crate evaluates `Anchor4` and `RoundTrip`; `EndPointer`, `McuChecksum`, `BannerGrammar` and `RomDigest` are
//! image facts of `ngfxe-fw-mcu`, supplied by the caller through [`ImageOracles`] (the facade's `decrypt` composes the
//! decrypt, never a format crate). Any `Fail` refuses the key; the anchor's miss is forgiven only when the key came
//! from elsewhere and the checksum then passes (the NPE-4 class). The outcome is `Supported` only when a
//! plaintext-constraining oracle passed (the MCU checksum or the banner for an MCU, TIKU's window sum, a WD2 core's
//! ROM digest), else `Partial` with the `DecryptOracle` gap. A round trip alone proves nothing (it holds even with
//! `EN` and `DE` swapped), so it runs last.
//!
//! The TIKU/WD2 ladder: the window comes from the image's descriptor ([`crate::tiku::Window`]); the key from
//! Nokia's own checksum (`WindowSum`). The key-0 plaintext's 16 bit counts over the summed range give every key's sum
//! at once; the keys whose sum is the stored one are tried by their plaintext's count of `0x0000` halfwords (firmware's
//! commonest halfword). The verification re-sums the plaintext (`WindowSum`, plaintext-constraining) and decodes the
//! reset entry at `+0x1E0` (`EntryArm`: an always-condition ARM instruction when the entry lies in the window). A WD2
//! window stores no checksum: its key is the statistical mode, proven by Nokia's ROM digests (`RomDigest`: the MD5 the
//! boot checks over the core as the CPU reads it, whose core entry covers the window), so a WD2 core whose digests
//! match is `Supported`, one whose digest differs is refused, and one without a table stays `Partial`
//! (`DecryptOracle`).
//!
//! The recovered key is private: it goes to the caller (a decrypt report or sidecar may carry it) and never into a
//! check, a diagnostic or a `Debug` string.

use alloc::boxed::Box;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::le_u32;
use ngfxe_fw_core::diag::codes;
use ngfxe_fw_core::outcome::Gap;
use ngfxe_fw_core::tiku::ENTRY_AT;
use ngfxe_fw_core::{
    Check, CheckKind, CipherId, Diagnostic, Error, Guard, KeyMethod, KeyState, Outcome, Span, Verdict,
};
use ngfxe_fw_kb::ciphers::{KeySource, Oracle, RegionRole};

use crate::dct4crypt::Key;
use crate::guard;
use crate::lqc::{Engine, Spec};
use crate::profile::Dispatch;
use crate::region::{Materialised, Region, materialise, mcu_crypt_range};
use crate::{dct4crypt, tiku};

/// The instance of the linear–quadratic cipher a profile names, when this crate implements one.
#[must_use]
pub fn spec_of(cipher: CipherId) -> Option<&'static Spec> {
    if cipher == CipherId::DCT4CRYPT {
        Some(&dct4crypt::SPEC)
    } else if cipher == CipherId::TIKU_MCU || cipher == CipherId::TIKU_WD2_ISA {
        Some(&tiku::SPEC)
    } else {
        None
    }
}

/// Whether the profile's window comes from the image's own descriptor (TIKU/WD2) rather than a fixed crypt start.
fn windowed(cipher: CipherId) -> bool {
    cipher == CipherId::TIKU_MCU || cipher == CipherId::TIKU_WD2_ISA
}

/// The image facts a verification ladder asks of the caller; their one implementation is `ngfxe-fw-mcu`, which this
/// crate may not depend on.
pub trait ImageOracles {
    /// The verdict of `oracle` (`EndPointer`, `McuChecksum`, `BannerGrammar`, `NetmonTable`, `RomDigest`) on the
    /// decrypted image `plain`, whose offset 0 lies at flash address `base`. A WD2 core's `RomDigest` reads the core
    /// past `plain` too (the region ends at the window's end; what lies above is plaintext): the caller holds it.
    fn verdict(&self, oracle: Oracle, plain: &[u8], base: u32) -> Verdict;
}

/// Keys the caller holds for this region.
#[derive(Clone, Copy, Debug, Default)]
pub struct Candidates {
    /// The user's key (`KeyProvider`; never from a command line), tried last.
    pub user: Option<Key>,
}

/// One verification step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The oracle.
    pub oracle: Oracle,
    /// Its verdict.
    pub verdict: Verdict,
}

/// What a ladder reports (public only: never the key value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The cipher.
    pub cipher: CipherId,
    /// The key state: `Recovered(method)`, or `NotRecovered { tried }`, or `NotApplicable`.
    pub key: KeyState,
    /// The verification steps of the accepted key, in ladder order.
    pub steps: Vec<Step>,
    /// The steps that have a check kind (`Dct4Anchor4`, `McuEndPointer`, `McuChecksum`, `TikuWindowSum`,
    /// `Wd2RomDigest`), for the node's integrity.
    pub checks: Vec<Check>,
    /// The region's outcome.
    pub outcome: Outcome,
    /// Findings: refused candidates, the guard.
    pub diagnostics: Vec<Diagnostic>,
}

impl Report {
    fn new(cipher: CipherId) -> Report {
        Report {
            cipher,
            key: KeyState::NotApplicable,
            steps: Vec::new(),
            checks: Vec::new(),
            outcome: Outcome::Supported,
            diagnostics: Vec::new(),
        }
    }
}

/// A verified decryption.
#[derive(Clone, Debug)]
pub struct Decrypted {
    /// The plaintext region, flat: holes read as their fill (applied after decryption).
    pub plain: Vec<u8>,
    /// The key (private).
    pub key: Key,
    /// The report.
    pub report: Report,
}

/// A refused decryption: the error an operation returns and the report behind it (filled as far as the ladder got).
#[derive(Clone, Debug)]
pub struct Refused {
    /// The error (`Encrypted`, `Rejected`, `Mismatch`, …).
    pub error: Error,
    /// The report.
    pub report: Box<Report>,
}

fn refuse(error: Error, report: Report) -> Refused {
    Refused {
        error,
        report: Box::new(report),
    }
}

/// Decrypts and verifies `region` under `dispatch`'s profile: guard, key ladder, verification ladder; no output unless
/// a key verifies.
///
/// # Errors
/// [`Refused`] with `Error::Encrypted` (no key recovered: `NotRecovered { tried }`), `Error::Rejected` (the plaintext
/// guard), `Error::InvalidArg` (a role the profile does not serve, an MCU region that does not start at the flash
/// base), or what reading the region fails with.
pub fn decrypt(
    region: &Region,
    dispatch: &Dispatch,
    cand: &Candidates,
    oracles: &dyn ImageOracles,
) -> Result<Decrypted, Refused> {
    let p = dispatch.profile();
    let mut report = Report::new(p.id);
    if !dispatch.serves(region.role) {
        return Err(refuse(
            Error::InvalidArg {
                what: "the cipher profile does not serve this region's role",
            },
            report,
        ));
    }
    let Some(spec) = spec_of(p.id) else {
        return Err(refuse(
            Error::InvalidArg {
                what: "a verified profile whose cipher this crate does not implement",
            },
            report,
        ));
    };
    let m = materialise(&region.src).map_err(|e| refuse(e, report.clone()))?;
    let len = m.bytes.len() as u64;
    let crypt = if windowed(p.id) {
        let window = (region.base == p.flash_base)
            .then(|| m.bytes.get(..0x200).and_then(tiku::Window::parse))
            .flatten()
            .and_then(|w| w.within(len));
        window.ok_or_else(|| {
            refuse(
                Error::InvalidArg {
                    what: "a TIKU/WD2 image starts at its flash base with its window descriptor at +0x174",
                },
                report.clone(),
            )
        })?
    } else {
        // a profile with a fixed crypt start serves MCU images alone (the role is checked above)
        mcu_crypt_range(region.base, len, p.flash_base, p.crypt_start).ok_or_else(|| {
            refuse(
                Error::InvalidArg {
                    what: "an MCU region starts at its profile's flash base and extends past the crypt start",
                },
                report.clone(),
            )
        })?
    };

    // the plaintext guard, before any cipher runs
    let plaintext = if windowed(p.id) {
        guard::tiku_window(&m.bytes, &m.holes, &crypt)
    } else {
        guard::mcu(&m.bytes, p.flash_base, len)
    };
    if let Some(why) = plaintext {
        report
            .diagnostics
            .push(codes::CRY0002.diag(why.what()).at(Span::here(0..len.min(0x104))));
        report.outcome = Outcome::Rejected {
            guard: Guard::PlaintextGuard,
        };
        let error = Error::Rejected {
            node: None,
            guard: Guard::PlaintextGuard,
        };
        return Err(refuse(error, report));
    }

    let engine = Engine::new(spec);
    let lad = Ladder {
        m: &m,
        base: region.base,
        role: region.role,
        crypt: crypt.clone(),
        dispatch,
        engine: &engine,
        oracles,
    };
    let mut tried: Vec<KeyMethod> = Vec::new();
    let mut attempts: Vec<Attempt> = Vec::new();
    for ks in p.key_sources {
        attempts.clear();
        match *ks {
            KeySource::Anchor { off, redundancy } if region.role == RegionRole::Mcu => {
                tried.push(KeyMethod::Anchor4);
                if let Some(key) = lad.anchor(off, redundancy) {
                    attempts.push(Attempt::new(KeyMethod::Anchor4, key));
                }
            }
            KeySource::WindowSum if region.role == RegionRole::Mcu => {
                tried.push(KeyMethod::WindowSum);
                attempts.extend(
                    lad.window_sum_keys()
                        .into_iter()
                        .map(|k| Attempt::new(KeyMethod::WindowSum, k)),
                );
            }
            KeySource::Statistical => {
                tried.push(KeyMethod::Statistical);
                if let Some(key) = lad.statistical() {
                    attempts.push(Attempt::new(KeyMethod::Statistical, key));
                }
            }
            KeySource::User => {
                tried.push(KeyMethod::User);
                if let Some(key) = cand.user {
                    attempts.push(Attempt::new(KeyMethod::User, key));
                }
            }
            _ => {} // a source for another role
        }
        if let Some(d) = lad.try_all(&attempts, &mut report) {
            return Ok(Decrypted { report, ..d });
        }
    }
    let key = KeyState::NotRecovered { tried };
    report.key = key.clone();
    report.steps.clear();
    report.checks.clear();
    report.outcome = Outcome::Encrypted {
        cipher: Some(p.id),
        key: key.clone(),
        ranges: vec![crypt],
    };
    let error = Error::Encrypted {
        node: None,
        cipher: Some(p.id),
        key,
    };
    Err(refuse(error, report))
}

#[derive(Clone, Copy, Debug)]
struct Attempt {
    method: KeyMethod,
    key: Key,
}

impl Attempt {
    fn new(method: KeyMethod, key: Key) -> Attempt {
        Attempt { method, key }
    }
}

/// What the verification ladder concluded about one key.
enum Verdicts {
    /// No oracle failed; `proven` when a plaintext-constraining one passed.
    Accepted { proven: bool },
    /// This oracle failed.
    Refused(Oracle),
}

struct Ladder<'a> {
    m: &'a Materialised,
    base: u32,
    role: RegionRole,
    crypt: Range<u64>,
    dispatch: &'a Dispatch,
    engine: &'a Engine,
    oracles: &'a dyn ImageOracles,
}

/// The fewest bytes the statistical mode judges.
const ENTROPY_MIN: u64 = 4096;

impl Ladder<'_> {
    /// The cipher's instance.
    fn spec(&self) -> &'static Spec {
        self.engine.spec()
    }

    /// The ciphertext halfword at offset `off`, when it is written data.
    fn ct(&self, off: u64) -> Option<u16> {
        if !self.m.is_data(off..off.saturating_add(2)) {
            return None;
        }
        self.spec().halfword(&self.m.bytes, usize::try_from(off).ok()?)
    }

    /// The key-0 plaintext halfword at offset `off`.
    fn p0(&self, off: u64) -> Option<u16> {
        let addr = self.base.wrapping_add(u32::try_from(off).ok()?);
        let s = self.spec();
        self.ct(off).map(|c| s.de(c ^ s.a(addr)))
    }

    /// The written halfwords of `r` (offsets), as maximal runs of whole halfwords at even offsets.
    fn data_runs(&self, r: &Range<u64>) -> Vec<Range<u64>> {
        let mut out = Vec::new();
        let mut at = r.start;
        let mut push = |a: u64, b: u64| {
            let (a, b) = (a.saturating_add(a % 2), b.saturating_sub(b % 2));
            if a < b {
                out.push(a..b);
            }
        };
        for h in &self.m.holes {
            if h.end <= at {
                continue;
            }
            if h.start >= r.end {
                break;
            }
            push(at, h.start.min(r.end));
            at = at.max(h.end);
        }
        push(at, r.end.min(self.m.bytes.len() as u64));
        out
    }

    /// Calls `f` with the key-0 plaintext of every written halfword of `r`, by the block engine.
    fn key0_over(&self, r: &Range<u64>, mut f: impl FnMut(u16)) {
        let mut buf = Vec::new();
        for run in self.data_runs(r) {
            let (Ok(a), Ok(b)) = (usize::try_from(run.start), usize::try_from(run.end)) else {
                continue;
            };
            let (Some(bytes), Ok(o)) = (self.m.bytes.get(a..b), u32::try_from(run.start)) else {
                continue;
            };
            buf.clear();
            self.engine.key0(bytes, self.base.wrapping_add(o), &mut buf);
            buf.iter().for_each(|&z| f(z));
        }
    }

    /// TIKU's keys from Nokia's own checksum: every key under which the plaintext sums to the stored value, by their
    /// plaintext's count of `0x0000` halfwords (most first, then by key).
    fn window_sum_keys(&self) -> Vec<Key> {
        let head = self.m.bytes.get(..0x200).unwrap_or_default();
        let (Some(w), Some(stored)) = (tiku::Window::parse(head), tiku::StoredSum::parse(head)) else {
            return Vec::new();
        };
        let Some(r) = stored.range(&w, self.m.bytes.len() as u64) else {
            return Vec::new();
        };
        let mut ones = [0u64; 16];
        let mut n = 0u64;
        let mut hist = vec![0u32; 1 << 16];
        self.key0_over(&r, |z| {
            n = n.saturating_add(1);
            for (b, o) in ones.iter_mut().enumerate() {
                *o = o.saturating_add(u64::from((z >> b) & 1));
            }
            if let Some(x) = hist.get_mut(usize::from(z)) {
                *x = x.saturating_add(1);
            }
        });
        let mut keys = tiku::keys_for_sum(n, &ones, stored.stored);
        keys.sort_by_key(|k| {
            (
                core::cmp::Reverse(hist.get(usize::from(k.expose())).copied().unwrap_or(0)),
                k.expose(),
            )
        });
        keys
    }

    /// The 4-fold anchor: `redundancy` halfwords at `off` from the flash base decrypt to the anchor value under one
    /// key (the first fixes it, the rest confirm).
    fn anchor(&self, off: u32, redundancy: u8) -> Option<Key> {
        let value = self.dispatch.row.anchor_value?;
        let at = u64::from(off);
        let first = self.p0(at)?;
        let k = first ^ value;
        let mut i = 1u64;
        while i < u64::from(redundancy) {
            let h = self.p0(at.saturating_add(i.saturating_mul(2)))?;
            if h ^ k != value {
                return None;
            }
            i = i.saturating_add(1);
        }
        Some(Key::new(k))
    }

    /// The modal key-0 plaintext halfword over the encrypted data (plaintext `0x0000`, padding and BSS, is the
    /// commonest halfword of firmware).
    fn statistical(&self) -> Option<Key> {
        let mut hist = vec![0u32; 1 << 16];
        let mut seen = 0u64;
        self.key0_over(&self.crypt, |h| {
            if let Some(x) = hist.get_mut(usize::from(h)) {
                *x = x.saturating_add(1);
                seen = seen.saturating_add(2);
            }
        });
        if seen < ENTROPY_MIN {
            return None;
        }
        let (mode, _) = hist
            .iter()
            .enumerate()
            .max_by_key(|&(i, c)| (*c, core::cmp::Reverse(i)))?;
        u16::try_from(mode).ok().map(Key::new)
    }

    /// Decrypts the encrypted range under `key` into a flat plaintext (holes refilled after).
    fn plaintext(&self, key: Key) -> Option<Vec<u8>> {
        let mut plain = self.m.bytes.clone();
        let (Ok(s), Ok(e)) = (usize::try_from(self.crypt.start), usize::try_from(self.crypt.end)) else {
            return None;
        };
        let addr = self.base.wrapping_add(u32::try_from(self.crypt.start).ok()?);
        self.engine.decrypt(plain.get_mut(s..e)?, addr, key.expose());
        self.m.refill(&mut plain);
        Some(plain)
    }

    /// Whether re-encrypting `plain` restores the ciphertext on every written byte of the encrypted range.
    fn round_trip(&self, plain: &[u8], key: Key) -> Option<bool> {
        let (s, e) = (
            usize::try_from(self.crypt.start).ok()?,
            usize::try_from(self.crypt.end).ok()?,
        );
        let mut back = plain.get(s..e)?.to_vec();
        let addr = self.base.wrapping_add(u32::try_from(self.crypt.start).ok()?);
        self.engine.encrypt(&mut back, addr, key.expose());
        let cipher = self.m.bytes.get(s..e)?;
        let mut ok = true;
        let mut from = 0usize;
        // compare data only: a hole reads as fill on both sides of nothing
        for h in &self.m.holes {
            let (hs, he) = (usize::try_from(h.start).ok()?, usize::try_from(h.end).ok()?);
            let (hs, he) = (
                hs.saturating_sub(s).min(back.len()),
                he.saturating_sub(s).min(back.len()),
            );
            ok &= back.get(from..hs) == cipher.get(from..hs);
            from = from.max(he);
        }
        ok &= back.get(from..) == cipher.get(from..);
        Some(ok)
    }

    /// The reset entry's instruction: the header names the entry at `+0x1E0` (on every TIKU build; the vector
    /// table's `+0x20` word names it too, through `LDR PC, [PC, #0x18]` on the early builds); when it lies in the
    /// cipher window, its plaintext word is an always-condition ARM instruction (`Pass`). Otherwise (a WD2 core, whose
    /// vectors branch into plaintext boot code) the oracle does not apply.
    fn entry_arm(&self, plain: &[u8]) -> Verdict {
        let Some(entry) = le_u32(plain, ENTRY_AT) else {
            return Verdict::NotApplicable;
        };
        let e = u64::from(entry);
        if e % 4 != 0
            || e < self.crypt.start
            || e.saturating_add(4) > self.crypt.end
            || !self.m.is_data(e..e.saturating_add(4))
        {
            return Verdict::NotApplicable;
        }
        match usize::try_from(entry).ok().and_then(|at| le_u32(plain, at)) {
            Some(w) if w >> 28 == 0xE => Verdict::Pass,
            _ => Verdict::Fail,
        }
    }

    /// The verification ladder over one key's plaintext.
    fn verify(&self, at: &Attempt, plain: &[u8], steps: &mut Vec<Step>, checks: &mut Vec<Check>) -> Verdicts {
        let p = self.dispatch.profile();
        let mut anchor_missed = false;
        let mut proven = false;
        for &o in p.oracles {
            let v = match (o, self.role) {
                (Oracle::Anchor4, RegionRole::Mcu) => {
                    let Some((off, n)) = p.key_sources.iter().find_map(|k| match k {
                        KeySource::Anchor { off, redundancy } => Some((*off, *redundancy)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let anchor = self.dispatch.row.anchor_value.unwrap_or(0xFFFF);
                    let value = if self.spec().big_endian {
                        anchor.to_be_bytes()
                    } else {
                        anchor.to_le_bytes()
                    };
                    let r = u64::from(off)..u64::from(off).saturating_add(u64::from(n).saturating_mul(2));
                    let held = usize::try_from(r.start)
                        .ok()
                        .zip(usize::try_from(r.end).ok())
                        .and_then(|(a, b)| plain.get(a..b))
                        .is_some_and(|w| w.chunks_exact(2).all(|h| h == value));
                    let v = if held { Verdict::Pass } else { Verdict::Fail };
                    checks.push(Check {
                        kind: CheckKind::Dct4Anchor4,
                        verdict: v,
                        span: Some(Span::here(r)),
                    });
                    if v == Verdict::Fail && at.method != KeyMethod::Anchor4 {
                        anchor_missed = true; // decided once the checksum has spoken
                    }
                    v
                }
                (
                    Oracle::EndPointer | Oracle::McuChecksum | Oracle::BannerGrammar | Oracle::NetmonTable,
                    RegionRole::Mcu,
                ) => {
                    let v = self.oracles.verdict(o, plain, self.base);
                    let kind = match o {
                        Oracle::EndPointer => Some(CheckKind::McuEndPointer),
                        Oracle::McuChecksum => Some(CheckKind::McuChecksum),
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        checks.push(Check::new(kind, v));
                    }
                    if matches!(o, Oracle::McuChecksum | Oracle::BannerGrammar) && v == Verdict::Pass {
                        proven = true;
                    }
                    v
                }
                (Oracle::WindowSum, RegionRole::Mcu) => {
                    let head = plain.get(..0x200).unwrap_or_default();
                    let v = match (tiku::Window::parse(head), tiku::StoredSum::parse(head)) {
                        (Some(w), Some(s)) => match s.range(&w, plain.len() as u64) {
                            Some(r) if tiku::sum16(plain, r.clone(), &self.m.holes) == s.stored => Verdict::Pass,
                            Some(_) => Verdict::Fail,
                            None => Verdict::NotApplicable,
                        },
                        _ => Verdict::NotApplicable,
                    };
                    checks.push(Check::new(CheckKind::TikuWindowSum, v));
                    if v == Verdict::Pass {
                        proven = true;
                    }
                    v
                }
                (Oracle::RomDigest, RegionRole::IsaWindow) => {
                    // the caller's fact: Nokia's digests over the whole core, a Pass only when one covers the window
                    let v = self.oracles.verdict(o, plain, self.base);
                    checks.push(Check::new(CheckKind::Wd2RomDigest, v));
                    if v == Verdict::Pass {
                        proven = true;
                    }
                    v
                }
                (Oracle::EntryArm, RegionRole::Mcu | RegionRole::IsaWindow) => self.entry_arm(plain),
                (Oracle::RoundTrip, _) => match self.round_trip(plain, at.key) {
                    Some(true) => Verdict::Pass,
                    _ => Verdict::Fail,
                },
                _ => continue, // an oracle of another role
            };
            steps.push(Step { oracle: o, verdict: v });
            if v == Verdict::Fail && !(o == Oracle::Anchor4 && anchor_missed) {
                return Verdicts::Refused(o);
            }
        }
        if anchor_missed {
            // the NPE-4 class: the image's anchor plaintext differs, the checksum proves a key from elsewhere
            let checksum_passed = steps
                .iter()
                .any(|s| s.oracle == Oracle::McuChecksum && s.verdict == Verdict::Pass);
            if !checksum_passed {
                return Verdicts::Refused(Oracle::Anchor4);
            }
            for c in checks.iter_mut() {
                if c.kind == CheckKind::Dct4Anchor4 {
                    c.verdict = Verdict::NotApplicable;
                }
            }
            for s in steps.iter_mut() {
                if s.oracle == Oracle::Anchor4 {
                    s.verdict = Verdict::NotApplicable;
                }
            }
        }
        Verdicts::Accepted { proven }
    }

    /// Tries `attempts` in order; the first that verifies becomes the result.
    fn try_all(&self, attempts: &[Attempt], report: &mut Report) -> Option<Decrypted> {
        for at in attempts {
            let Some(plain) = self.plaintext(at.key) else {
                continue;
            };
            let (mut steps, mut checks) = (Vec::new(), Vec::new());
            match self.verify(at, &plain, &mut steps, &mut checks) {
                Verdicts::Refused(o) => {
                    report.diagnostics.push(codes::CRY0004.diag(format!(
                        "a key from {} failed the {} oracle: refused",
                        method_name(at.method),
                        o.name()
                    )));
                }
                Verdicts::Accepted { proven } => {
                    report.key = KeyState::Recovered(at.method);
                    report.steps = steps;
                    report.checks = checks;
                    report.outcome = if proven {
                        Outcome::Supported
                    } else {
                        Outcome::Partial {
                            missing: vec![Gap {
                                what: "DecryptOracle".into(),
                            }],
                        }
                    };
                    return Some(Decrypted {
                        plain,
                        key: at.key,
                        report: report.clone(),
                    });
                }
            }
        }
        None
    }
}

/// A public name of a key method.
#[must_use]
pub fn method_name(m: KeyMethod) -> &'static str {
    match m {
        KeyMethod::Anchor4 => "the 4-fold anchor",
        KeyMethod::Statistical => "the statistical mode",
        KeyMethod::User => "the user",
        KeyMethod::WindowSum => "the stored window checksum",
    }
}
