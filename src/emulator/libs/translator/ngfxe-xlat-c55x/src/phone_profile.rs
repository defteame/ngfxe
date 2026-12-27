// SPDX-License-Identifier: MPL-2.0

//! **The profile of a phone with several translators**: each one's own profile (a DSP's: [`crate::cache::profile_bytes`]) in
//! one file, under the firmware they were made with. The processors run different programs at the same addresses, so what
//! one of them met is nothing to another, and a phone's folder keeps one file. The node says which part is whose.
//!
//! | Bytes | What |
//! |---|---|
//! | 0..4 | `XLPD` |
//! | 4..8 | the entries of every part together, where a single DSP's profile has its count, and so has each part |
//! | 8..16 | the firmware's hash |
//! | 16..24 | the hash of everything else in the file |
//! | 24..28 | the parts |
//! | then | each part's length in bytes, then the parts, in the node's order; a translator without a profile has an empty one |
//!
//! Little-endian; the hashes are FNV-1a. A file of fewer parts than the node reads is one kept before the later parts were:
//! those are empty. Another firmware's file, a damaged or cut one, one of more parts and a single DSP's profile are not read:
//! a cold start, never a refusal of the phone. Like the profile itself it is not state, and one that is read changes when a
//! block is made, never what it does.

use alloc::vec::Vec;

use ngfxe_bytes::endian::Cursor;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};

const TAG: &[u8; 4] = b"XLPD";
/// Where the hash of the rest stands, and where the rest goes on behind it.
const HASH_AT: usize = 16;
const REST_AT: usize = 24;

/// The parts' profiles, in the node's order, as one file of the firmware known by the bytes `firmware`.
#[must_use]
pub fn phone_profile_bytes(firmware: &[u8], parts: &[Vec<u8>]) -> Vec<u8> {
    let entries = parts.iter().fold(0u32, |n, p| n.saturating_add(entries_of(p)));
    let mut out = Vec::with_capacity(REST_AT + 4 + parts.iter().map(|p| 4 + p.len()).sum::<usize>());
    out.extend_from_slice(TAG);
    out.extend_from_slice(&entries.to_le_bytes());
    out.extend_from_slice(&fnv1a64(FNV1A64_OFFSET, firmware).to_le_bytes());
    out.extend_from_slice(&[0; REST_AT - HASH_AT]);
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    for p in parts {
        out.extend_from_slice(&(p.len() as u32).to_le_bytes());
    }
    for p in parts {
        out.extend_from_slice(p);
    }
    let hash = hash_of(&out[..HASH_AT], &out[REST_AT..]);
    out[HASH_AT..REST_AT].copy_from_slice(&hash.to_le_bytes());
    out
}

/// Each of `N` translators' profiles from the files in `bytes`, back to back as [`crate::cache::parse_profiles`] reads them: the
/// phone's own file, then its factory's. A whole file of another firmware than the one known by `firmware` is passed over,
/// and reading stops at bytes that are not a whole file of `N` parts or fewer. `None` where none was taken.
#[must_use]
pub fn phone_profile_parts<const N: usize>(bytes: &[u8], firmware: &[u8]) -> Option<[Vec<u8>; N]> {
    let firmware = fnv1a64(FNV1A64_OFFSET, firmware);
    let mut out = [const { Vec::new() }; N];
    let mut taken = false;
    let mut r = Cursor::new(bytes);
    while let Some((of, parts)) = read::<N>(&mut r) {
        if of == firmware {
            taken = true;
            for (o, p) in out.iter_mut().zip(parts) {
                o.extend_from_slice(p);
            }
        }
    }
    taken.then_some(out)
}

/// The file `r` stands at: its firmware's hash and its parts, those it does not have empty.
fn read<'a, const N: usize>(r: &mut Cursor<'a>) -> Option<(u64, [&'a [u8]; N])> {
    let head = r.take(HASH_AT)?;
    if head.get(..TAG.len())? != TAG {
        return None;
    }
    let hash = r.le_u64()?;
    let rest = *r;
    let n = r.le_u32()? as usize;
    if !(1..=N).contains(&n) {
        return None;
    }
    let mut sizes = [0usize; N];
    for s in &mut sizes[..n] {
        *s = r.le_u32()? as usize;
    }
    let mut parts = [&[][..]; N];
    for (p, s) in parts.iter_mut().zip(sizes) {
        *p = r.take(s)?;
    }
    let len = rest.remaining().checked_sub(r.remaining())?;
    let rest = { rest }.take(len)?;
    let firmware = u64::from_le_bytes(head.get(8..HASH_AT)?.try_into().ok()?);
    (hash_of(head, rest) == hash).then_some((firmware, parts))
}

/// The hash of a file but for the hash itself.
fn hash_of(head: &[u8], rest: &[u8]) -> u64 {
    fnv1a64(fnv1a64(FNV1A64_OFFSET, head), rest)
}

/// The entries a translator's profile, a part of the file, counts in its header; none in an empty one.
#[must_use]
pub fn entries_of(profile: &[u8]) -> u32 {
    let mut r = Cursor::new(profile);
    r.take(4).and_then(|_| r.le_u32()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{phone_profile_bytes, phone_profile_parts};
    use crate::cache::{ProfileEntry, parse_profiles, profile_bytes};
    use crate::field::{C55xFields as _, Field};
    use crate::front::Key;
    use alloc::vec;
    use alloc::vec::Vec;

    /// A DSP's profile of `n` entries from `pc` on.
    fn part(pc: u32, n: u32) -> Vec<u8> {
        let of = |k| ProfileEntry {
            pc: pc + k,
            key: Key::from_words([u64::from(k), 0, 0, 0, 0]),
            checks: vec![],
            hints: vec![(Field::SP, 7)],
        };
        profile_bytes(&(0..n).map(of).collect::<Vec<_>>())
    }

    fn two(bytes: &[u8], firmware: &[u8]) -> Option<[Vec<u8>; 2]> {
        phone_profile_parts(bytes, firmware)
    }

    /// Each DSP gets its own entries back, and the header counts them all.
    #[test]
    fn each_dsp_gets_its_own_part() {
        let parts = [part(0x100, 3), part(0x200, 2)];
        let f = phone_profile_bytes(b"fw", &parts);
        assert_eq!(f[..8], *b"XLPD\x05\0\0\0");
        assert_eq!(two(&f, b"fw"), Some(parts));
        // a DSP that made nothing has its empty part
        let one = [part(0, 0), part(0x200, 2)];
        assert_eq!(two(&phone_profile_bytes(b"fw", &one), b"fw"), Some(one));
    }

    /// Files back to back are each DSP's union; one of another firmware among them is passed over.
    #[test]
    fn files_back_to_back_are_each_dsp_s_union() {
        let own = phone_profile_bytes(b"fw", &[part(0x100, 3), part(0x200, 2)]);
        let other = phone_profile_bytes(b"other", &[part(0x700, 1), part(0x800, 1)]);
        let factory = phone_profile_bytes(b"fw", &[part(0x100, 4), part(0x300, 1)]);
        let [c, a] = two(&[own, other, factory].concat(), b"fw").unwrap();
        let pcs = |p: &[u8]| parse_profiles(p).unwrap().iter().map(|e| e.pc).collect::<Vec<_>>();
        assert_eq!(pcs(&c), [0x100, 0x101, 0x102, 0x103]);
        assert_eq!(pcs(&a), [0x200, 0x201, 0x300]);
    }

    /// A file kept before the later parts were: those are empty, and beside a newer one the parts are joined all the same.
    #[test]
    fn a_file_of_fewer_parts_is_read() {
        let old = phone_profile_bytes(b"fw", &[part(0x100, 1)]);
        assert_eq!(two(&old, b"fw"), Some([part(0x100, 1), vec![]]));
        let new = phone_profile_bytes(b"fw", &[part(0x100, 1), part(0x200, 2)]);
        for both in [[&old[..], &new], [&new, &old]] {
            let twice = [part(0x100, 1), part(0x100, 1)].concat();
            assert_eq!(two(&both.concat(), b"fw"), Some([twice, part(0x200, 2)]));
        }
    }

    /// Another firmware's file, one cut anywhere, one with any byte changed, one of more parts and a single DSP's profile
    /// are not read; what came whole before one is kept.
    #[test]
    fn what_is_not_this_phone_s_is_not_read() {
        let f = phone_profile_bytes(b"fw", &[part(0x100, 1), part(0x200, 1)]);
        assert!(two(&f, b"fw").is_some());
        assert_eq!(two(&f, b"other"), None);
        for n in 0..f.len() {
            assert_eq!(two(&f[..n], b"fw"), None, "cut at {n}");
            let mut bad = f.clone();
            bad[n] ^= 0x10;
            assert_eq!(two(&bad, b"fw"), None, "byte {n} changed");
        }
        let more = [part(0x100, 1), part(0x200, 1), part(0x300, 1)];
        assert_eq!(two(&phone_profile_bytes(b"fw", &more), b"fw"), None);
        assert_eq!(two(&phone_profile_bytes(b"fw", &[]), b"fw"), None);
        assert_eq!(two(&part(0x100, 3), b"fw"), None);
        assert_eq!(two(&[f.as_slice(), &f[..40]].concat(), b"fw"), two(&f, b"fw"));
    }
}
