// SPDX-License-Identifier: MPL-2.0

//! **The translators' caches** as one value ([`XlatCaches`]): what a machine's translators made (each processor's
//! dispatcher with its blocks, its executor and their compiled code), given up by one machine and taken by another of
//! the same process or the same worker (`PhoneIo::take_xlat_caches`, `PhoneIo::put_xlat_caches`).
//!
//! Not state: the machine that takes them runs as it would without them, each block checked by content at its first
//! entry (its bytes hashed again, its windows and its entry checks held), so blocks made from other code, another phone's
//! or a stale run's cost time, never exactness. Never written anywhere by itself: the compiled code lies in this
//! process's memory, or in this worker's function table in the browser.

use alloc::boxed::Box;
use core::any::Any;
use core::fmt;

/// A node's own value of its translators, behind the box: `Send` natively, where a session moves to its thread; on
/// wasm32 the browser's executors hold the engine's handles in the worker's one thread, so the bound is native only.
#[cfg(not(target_arch = "wasm32"))]
type Inner = Box<dyn Any + Send>;
/// A node's own value of its translators, behind the box (the worker's one thread).
#[cfg(target_arch = "wasm32")]
type Inner = Box<dyn Any>;

/// What may go in an [`XlatCaches`]: `Send` natively.
#[cfg(not(target_arch = "wasm32"))]
pub trait XlatParts: Any + Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Any + Send> XlatParts for T {}
/// What may go in an [`XlatCaches`]: anything on wasm32.
#[cfg(target_arch = "wasm32")]
pub trait XlatParts: Any {}
#[cfg(target_arch = "wasm32")]
impl<T: Any> XlatParts for T {}

/// The translators a machine gave up, for another machine of this process or worker: the node's own value, opened
/// only by a node of its kind, and the blocks it holds.
pub struct XlatCaches {
    inner: Inner,
    blocks: usize,
}

impl XlatCaches {
    /// A node's translators, holding `blocks` blocks.
    #[must_use]
    pub fn new<T: XlatParts>(parts: T, blocks: usize) -> XlatCaches {
        XlatCaches {
            inner: Box::new(parts),
            blocks,
        }
    }

    /// The node's own value, where it is a `T` (the node that made it); else given back whole.
    ///
    /// # Errors
    ///
    /// The caches as they were, where another kind of node made them.
    pub fn open<T: XlatParts>(self) -> Result<T, XlatCaches> {
        let blocks = self.blocks;
        self.inner
            .downcast::<T>()
            .map(|t| *t)
            .map_err(|inner| XlatCaches { inner, blocks })
    }

    /// The blocks it holds, as the node counted them.
    #[must_use]
    pub const fn blocks(&self) -> usize {
        self.blocks
    }
}

impl fmt::Debug for XlatCaches {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "XlatCaches({} blocks)", self.blocks)
    }
}

/// **A store of the translators' blocks** kept between runs (`PhoneIo::xlat_store`, `PhoneIo::put_xlat_store`): each
/// translator's records as its own bytes (the wire's version and its guest's tag first), gathered under the node's
/// kind (each node crate numbers its own), the store's [`Key`](store::Key) (the build that wrote it, the firmware, the
/// target) and each translator's slot, and closed by a checksum of everything before it. Read back only by the same
/// build for the same firmware and kind of node on the same target, whole: any other store, a damaged or cut short one
/// is refused with the reason in words, and the translators start cold. Not state either: a store of other code, or
/// one the code no longer matches, costs its blocks' compiles, never exactness.
pub mod store {
    use alloc::string::String;
    use alloc::vec::Vec;

    /// A store's first bytes, then its format's version.
    const MAGIC: [u8; 4] = *b"NGXS";
    const FORMAT: u8 = 3;

    /// What a store is written under and taken by alone, each field compared whole.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Key {
        /// The build of ngfxe that writes and takes it: the app's identity of itself (its version and the SHA-256 of
        /// its own program, which a new commit or any change of its code changes), so a store another front end made is
        /// never read.
        pub build: String,
        /// The firmware: the machine's identity of it (the hash of its MCU span that its snapshots carry), as hex.
        pub firmware: String,
        /// The target its blocks are compiled for ([`target`]).
        pub target: String,
    }

    impl Key {
        /// The key of a store of the build `build` for the firmware `firmware`, on the running code's target.
        #[must_use]
        pub fn new(build: &str, firmware: &str) -> Self {
            Self {
                build: String::from(build),
                firmware: String::from(firmware),
                target: String::from(target()),
            }
        }
    }

    /// The running code's target: `wasm32`, `x86_64`, `aarch64` or `other`.
    #[must_use]
    pub const fn target() -> &'static str {
        if cfg!(target_arch = "wasm32") {
            "wasm32"
        } else if cfg!(target_arch = "x86_64") {
            "x86_64"
        } else if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else {
            "other"
        }
    }

    /// Why a store is not read ([`parts`]), in words.
    pub const NOT_A_STORE: &str = "not a translators' store of this format";
    /// See [`NOT_A_STORE`].
    pub const ANOTHER_KIND: &str = "a store of another kind of phone";
    /// See [`NOT_A_STORE`].
    pub const ANOTHER_BUILD: &str = "a store another build of ngfxe wrote";
    /// See [`NOT_A_STORE`].
    pub const ANOTHER_FIRMWARE: &str = "a store of other firmware";
    /// See [`NOT_A_STORE`].
    pub const ANOTHER_TARGET: &str = "a store made for another kind of processor";
    /// See [`NOT_A_STORE`].
    pub const DAMAGED: &str = "the store is damaged or cut short";
    /// See [`NOT_A_STORE`].
    pub const NO_TRANSLATOR: &str = "no translator here takes it";

    /// The checksum closing a store: FNV-1a over everything before it.
    fn sum(b: &[u8]) -> u64 {
        ngfxe_digest::fnv::fnv1a64_of(b)
    }

    /// A key's field as the store holds it: its length, then at most 255 of its bytes.
    fn put_field(out: &mut Vec<u8>, f: &str) {
        let b = f.as_bytes();
        let b = &b[..b.len().min(usize::from(u8::MAX))];
        out.push(u8::try_from(b.len()).unwrap_or(u8::MAX));
        out.extend_from_slice(b);
    }

    /// A key's field as [`put_field`] put it, and the bytes after it.
    fn get_field(b: &[u8]) -> Option<(&[u8], &[u8])> {
        let (&n, rest) = b.split_first()?;
        rest.split_at_checked(usize::from(n))
    }

    /// Whether `field` is `want` as [`put_field`] keeps it.
    fn same(field: &[u8], want: &str) -> bool {
        let w = want.as_bytes();
        field == &w[..w.len().min(usize::from(u8::MAX))]
    }

    /// A node of `kind`'s translators' parts as one store under `key` (a later run under another refuses it): each
    /// part's slot (the node's numbering of its translators) and bytes.
    #[must_use]
    pub fn bytes(kind: u8, key: &Key, parts: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        out.push(FORMAT);
        out.push(kind);
        put_field(&mut out, &key.build);
        put_field(&mut out, &key.firmware);
        put_field(&mut out, &key.target);
        out.push(u8::try_from(parts.len()).unwrap_or(u8::MAX));
        for (slot, p) in parts.iter().take(usize::from(u8::MAX)) {
            out.push(*slot);
            out.extend_from_slice(&u32::try_from(p.len()).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(p);
        }
        let c = sum(&out);
        out.extend_from_slice(&c.to_le_bytes());
        out
    }

    /// The parts of a store a node of `kind` wrote under `key` ([`bytes`]'), each slot and its bytes.
    ///
    /// # Errors
    ///
    /// Why the store is not read, in words: not a store of this format ([`NOT_A_STORE`]), damaged or cut short
    /// ([`DAMAGED`]), another kind of phone's ([`ANOTHER_KIND`]), another build's ([`ANOTHER_BUILD`]), other
    /// firmware's ([`ANOTHER_FIRMWARE`]), another target's ([`ANOTHER_TARGET`]).
    pub fn parts<'a>(bytes: &'a [u8], kind: u8, key: &Key) -> Result<Vec<(u8, &'a [u8])>, &'static str> {
        let rest = bytes.strip_prefix(&MAGIC).ok_or(NOT_A_STORE)?;
        let (&[format, k], rest) = rest.split_first_chunk::<2>().ok_or(NOT_A_STORE)?;
        if format != FORMAT {
            return Err(NOT_A_STORE);
        }
        // the checksum first: a damaged store's header is no evidence
        let (body, c) = bytes.split_last_chunk::<8>().ok_or(DAMAGED)?;
        if body.len() < MAGIC.len() + 2 || sum(body) != u64::from_le_bytes(*c) {
            return Err(DAMAGED);
        }
        if k != kind {
            return Err(ANOTHER_KIND);
        }
        let rest = &rest[..rest.len() - 8];
        let (build, rest) = get_field(rest).ok_or(DAMAGED)?;
        let (firmware, rest) = get_field(rest).ok_or(DAMAGED)?;
        let (target, rest) = get_field(rest).ok_or(DAMAGED)?;
        if !same(build, &key.build) {
            return Err(ANOTHER_BUILD);
        }
        if !same(firmware, &key.firmware) {
            return Err(ANOTHER_FIRMWARE);
        }
        if !same(target, &key.target) {
            return Err(ANOTHER_TARGET);
        }
        let (&n, mut rest) = rest.split_first().ok_or(DAMAGED)?;
        let mut out = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let (&slot, r) = rest.split_first().ok_or(DAMAGED)?;
            let (len, r) = r.split_first_chunk::<4>().ok_or(DAMAGED)?;
            let len = usize::try_from(u32::from_le_bytes(*len)).map_err(|_| DAMAGED)?;
            let (p, r) = r.split_at_checked(len).ok_or(DAMAGED)?;
            out.push((slot, p));
            rest = r;
        }
        if rest.is_empty() { Ok(out) } else { Err(DAMAGED) }
    }
}

#[cfg(test)]
mod tests {
    use super::XlatCaches;

    /// The node's own value comes back only to a node of its kind; another's is given back whole.
    #[test]
    fn caches_open_only_as_their_own_kind() {
        let c = XlatCaches::new(7u32, 3);
        assert_eq!(c.blocks(), 3);
        let c = c.open::<u64>().expect_err("another kind's");
        assert_eq!(c.blocks(), 3);
        assert_eq!(c.open::<u32>().ok(), Some(7));
    }

    /// A store's parts come back to a node of its kind under its key alone (the same build, firmware and target); one
    /// cut short, damaged anywhere or of another format reads as none, each with its reason.
    #[test]
    fn a_stores_parts_come_back_to_its_kind_and_key() {
        use super::store::{self, Key};
        // two kinds of node, as their crates number them
        const ONE: u8 = 1;
        const TWO: u8 = 2;
        let key = Key::new("0.4.2+ab", "f1");
        let b = store::bytes(ONE, &key, &[(0, alloc::vec![1, 2, 3]), (2, alloc::vec![])]);
        assert_eq!(
            store::parts(&b, ONE, &key),
            Ok(alloc::vec![(0, &[1u8, 2, 3][..]), (2, &[][..])])
        );
        assert_eq!(store::parts(&b, TWO, &key), Err(store::ANOTHER_KIND));
        let other = |f: fn(&mut Key)| {
            let mut k = key.clone();
            f(&mut k);
            store::parts(&b, ONE, &k)
        };
        assert_eq!(other(|k| k.build.push('c')), Err(store::ANOTHER_BUILD));
        assert_eq!(other(|k| k.firmware = "f2".into()), Err(store::ANOTHER_FIRMWARE));
        assert_eq!(other(|k| k.target = "other".into()), Err(store::ANOTHER_TARGET));
        assert_eq!(store::parts(&b[..b.len() - 1], ONE, &key), Err(store::DAMAGED));
        for i in 6..b.len() {
            let mut d = b.clone();
            d[i] ^= 0x40;
            assert_eq!(store::parts(&d, ONE, &key), Err(store::DAMAGED), "byte {i}");
        }
        let mut old = b.clone();
        old[4] = 2;
        assert_eq!(store::parts(&old, ONE, &key), Err(store::NOT_A_STORE));
        assert_eq!(store::parts(b"NGX", ONE, &key), Err(store::NOT_A_STORE));
    }
}
