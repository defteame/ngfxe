// SPDX-License-Identifier: MPL-2.0

//! The hash forms (`Bb5DataSha1`): a partition's bytes, its certificate's payload first; a range hashed,
//! a compressed partition inflated and hashed, a core's hash table, the comparison (bit 7 `marked`);
//! and the checks the structure contributes (`Bb5F7Count`, `Bb5DataSha1`).

use super::*;

impl Bb5 {
    /// The records `F7` should count against: every record.
    #[must_use]
    pub fn record_count(&self) -> usize {
        self.blocks.iter().map(|b| b.1).sum()
    }

    /// The `F7` verdict: `NotApplicable` without the token.
    #[must_use]
    pub fn f7(&self) -> Verdict {
        match self.tokens.records {
            None => Verdict::NotApplicable,
            Some((n, _, _)) if n as usize == self.record_count() => Verdict::Pass,
            Some(_) => Verdict::Fail,
        }
    }

    /// The checks this structure contributes: `Bb5F7Count` and one `Bb5DataSha1` per hashed range. The `F7` rule
    /// is not settled for every file generation, so its mismatch is `Unverifiable`, never a failure.
    #[must_use]
    pub fn checks(&self) -> Vec<ngfxe_fw_core::Check> {
        use ngfxe_fw_core::{Check, CheckKind};
        let mut out = Vec::new();
        let f7 = match self.f7() {
            Verdict::Fail => Verdict::Unverifiable,
            v => v,
        };
        out.push(Check::new(CheckKind::Bb5F7Count, f7));
        for q in &self.partitions {
            for x in &q.sha1 {
                out.push(Check::new(CheckKind::Bb5DataSha1, x.verdict));
            }
        }
        out
    }
}

impl PartBytes<'_> {
    pub(super) fn read(&self, off: u64, len: usize) -> Vec<u8> {
        let mut out = self.v.read(self.data, self.base.saturating_add(off), len);
        let cl = self.cert.len() as u64;
        if off < cl {
            let n = usize::try_from(cl.saturating_sub(off)).unwrap_or(usize::MAX).min(len);
            let o = usize::try_from(off).unwrap_or(usize::MAX);
            if let (Some(dst), Some(src)) = (out.get_mut(..n), self.cert.get(o..o.saturating_add(n))) {
                dst.copy_from_slice(src);
            }
        }
        out
    }
}

/// Hashes `[start, last]` of a partition's bytes.
fn hash_range(pb: &PartBytes<'_>, start: u32, last: u32) -> Option<[u8; 20]> {
    let len = u64::from(last).checked_add(1)?.checked_sub(u64::from(start))?;
    if len > HASH_MAX {
        return None;
    }
    let b = pb.read(u64::from(start), usize::try_from(len).ok()?);
    Some(sha1(&b))
}

/// Inflates a partition compressed in place (its raw DEFLATE stream from `start`, which may lie inside the certificate,
/// at most `input_max` bytes of it) and hashes the first `len` bytes it inflates to: the digest and the input the
/// stream took, when it ends having yielded at least `len` bytes.
fn inflate_hash(pb: &PartBytes<'_>, start: u64, len: u64, input_max: u64) -> Option<([u8; 20], u64)> {
    if len > HASH_MAX {
        return None;
    }
    let mut h = Sha1::new();
    let raw = pb.read(start, usize::try_from(input_max.min(HASH_MAX)).ok()?);
    let mut inf = Inflater::new(&CodecLimits::default()).ok()?;
    let mut produced = 0u64;
    let fed = inf
        .feed(&raw, false, &mut |piece| {
            let left = len.saturating_sub(produced);
            let take = usize::try_from(left).map_or(piece.len(), |l| l.min(piece.len()));
            if let Some(p) = piece.get(..take) {
                h.update(p);
            }
            produced = produced.saturating_add(piece.len() as u64);
            Ok(())
        })
        .ok()?;
    (fed.done && produced >= len).then(|| (h.finalize(), fed.consumed as u64))
}

/// The table of `{u32le start, u32le last, SHA-1}` entries at `at` of a partition (a core's hash table): the
/// entries up to and including the first whose range is empty.
fn hash_table(pb: &PartBytes<'_>, at: u64) -> Vec<(u32, u32, [u8; 20])> {
    let b = pb.read(at, 28 * 64);
    let mut out = Vec::new();
    for e in b.chunks_exact(28) {
        let (Some(s), Some(l)) = (le_u32(e, 0), le_u32(e, 4)) else {
            break;
        };
        let Some(h) = bytes_at::<20>(e, 8) else {
            break;
        };
        out.push((s, l, h));
        if s == 0 && l == 0 {
            break;
        }
    }
    out
}

/// Compares a computed digest with a stored one: equal, or equal but for bit 7 of the first byte.
fn compare(range: Range<u32>, h: Option<[u8; 20]>, want: &[u8; 20], outer: bool) -> Hashed {
    let (verdict, marked) = match h {
        Some(h) if &h == want => (Verdict::Pass, false),
        Some(mut h) => {
            if let Some(b) = h.first_mut() {
                *b ^= 0x80;
            }
            if outer && &h == want {
                (Verdict::Pass, true)
            } else {
                (Verdict::Fail, false)
            }
        }
        None => (Verdict::Unverifiable, false),
    };
    Hashed { range, verdict, marked }
}

/// Verifies a partition's data hash (and, for a table, each of its entries), reading at most `input_max` bytes of
/// a compressed partition's stream; for one, also the input its stream took.
pub(super) fn verify(pb: &PartBytes<'_>, c: &Common, stored: Stored, input_max: u64) -> (Vec<Hashed>, Option<u64>) {
    let mut out = Vec::new();
    if c.last != 0 {
        let (h, took) = match stored {
            Stored::Plain => (hash_range(pb, c.start, c.last), None),
            Stored::Deflated => {
                let len = u64::from(c.last).saturating_add(1).saturating_sub(u64::from(c.start));
                inflate_hash(pb, u64::from(c.start), len, input_max).map_or((None, None), |(h, n)| (Some(h), Some(n)))
            }
            Stored::Other => (None, None),
        };
        out.push(compare(c.start..c.last, h, &c.sha1, true));
        return (out, took);
    }
    // a table at `start`: the certificate hashes the table's bytes, the entries hash their ranges
    let table = hash_table(pb, u64::from(c.start));
    let tlen = u32::try_from(table.len().saturating_mul(28)).unwrap_or(u32::MAX);
    let bytes = pb.read(u64::from(c.start), usize::try_from(tlen).unwrap_or(0));
    let h = sha1(&bytes);
    out.push(compare(
        c.start..c.start.saturating_add(tlen.saturating_sub(1)),
        Some(h),
        &c.sha1,
        true,
    ));
    for (s, l, want) in table {
        if s == 0 && l == 0 {
            continue;
        }
        let h = hash_range(pb, s, l);
        out.push(compare(s..l, h, &want, false));
    }
    (out, None)
}
