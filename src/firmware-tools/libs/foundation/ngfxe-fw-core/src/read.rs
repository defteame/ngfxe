// SPDX-License-Identifier: MPL-2.0

//! Bounded reads of a [`Source`], and the two structural errors every reader raises: what every format crate reads
//! the same way, in one place.
//!
//! A reader takes a format's bytes through these, so a hostile length yields a typed error, never a panic, and every
//! input-sized allocation is fallible and bounded by the bytes that exist: [`read_upto`] (at most `max` bytes at an
//! offset, fewer at the source's end), [`read_exact`] (exactly so many bytes at an offset, refused above a limit and
//! as a truncation past the end), [`read_all`] (a whole small node, refused above a limit, borrowed when the source is
//! memory). [`bad`], [`bad_magic`] and [`short`] are [`Error::Format`]'s usual kinds, node-free as a container
//! writes them. The fixed-offset integers of a slice are `ngfxe_bytes::endian`'s (`le_u32`, `be_u16`, …).

use alloc::borrow::Cow;
use alloc::vec::Vec;

use crate::{Error, FormatErrorKind, FormatId, Source};

/// Reads up to `max` bytes at `off` (fewer at the end of `src`, none past it).
///
/// # Errors
/// [`Error::NoMem`] when the buffer cannot be allocated; what the source fails with; [`Error::Limit`] for a read
/// longer than this host's address space.
pub fn read_upto(src: &Source, off: u64, max: u64) -> Result<Vec<u8>, Error> {
    let n = at_once(src.len().saturating_sub(off).min(max))?;
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::NoMem { wanted: n as u64 })?;
    v.resize(n, 0);
    if n > 0 {
        src.read_exact_at(off, &mut v)?;
    }
    Ok(v)
}

/// Exactly `len` bytes at `off` of `src`, refused above `limit` (`what` names the limit). A range past the end is a
/// truncation of `format` at `off`, found before anything is allocated; the buffer is allocated fallibly.
///
/// # Errors
/// [`Error::Limit`] above `limit`, or past this host's address space (named `what` too); [`Error::Format`]
/// (`Truncated`, the bytes the range lacks) past the end of `src`; [`Error::NoMem`]; what the source fails with.
pub fn read_exact(
    src: &Source,
    off: u64,
    len: u64,
    limit: u64,
    what: &'static str,
    format: FormatId,
) -> Result<Vec<u8>, Error> {
    if len > limit {
        return Err(Error::Limit {
            what,
            limit,
            needed: len,
        });
    }
    let end = off.checked_add(len).ok_or_else(|| short(format, off, len))?;
    if end > src.len() {
        return Err(short(format, off, end.saturating_sub(src.len())));
    }
    let n = usize::try_from(len).map_err(|_| Error::Limit {
        what,
        limit: usize::MAX as u64,
        needed: len,
    })?;
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::NoMem { wanted: len })?;
    v.resize(n, 0);
    src.read_exact_at(off, &mut v)?;
    Ok(v)
}

/// The whole of `src`, refused above `limit` (`what` names the limit): borrowed when the source is memory, read into
/// a fallibly allocated buffer otherwise (`ngfxe_bytes::read_whole`). The limit is the reader's bound on what it will
/// parse, so it holds for a source in memory too.
///
/// # Errors
/// [`Error::Limit`] for a source longer than `limit`; otherwise as [`read_upto`].
pub fn read_all<'a>(src: &'a Source, limit: u64, what: &'static str) -> Result<Cow<'a, [u8]>, Error> {
    let len = src.len();
    if len > limit {
        return Err(Error::Limit {
            what,
            limit,
            needed: len,
        });
    }
    // a source in memory always fits; one that is not is refused past this host's address space, as `read_upto` does
    at_once(len)?;
    Ok(ngfxe_bytes::read_whole(&**src)?)
}

/// `n` bytes as one read's length on this host: [`Error::Limit`] past its address space.
fn at_once(n: u64) -> Result<usize, Error> {
    usize::try_from(n).map_err(|_| Error::Limit {
        what: "bytes read at once",
        limit: usize::MAX as u64,
        needed: n,
    })
}

/// A structural error of `format` at `offset`: `field` does not hold what the format requires.
#[must_use]
pub fn bad(format: FormatId, offset: u64, field: &'static str) -> Error {
    Error::Format {
        node: None,
        format,
        offset,
        kind: FormatErrorKind::BadField { field },
    }
}

/// A signature error of `format` at `offset`: the bytes there are not the format's magic.
#[must_use]
pub fn bad_magic(format: FormatId, offset: u64) -> Error {
    Error::Format {
        node: None,
        format,
        offset,
        kind: FormatErrorKind::BadMagic,
    }
}

/// A truncation error of `format` at `offset`, `needed` bytes short.
#[must_use]
pub fn short(format: FormatId, offset: u64, needed: u64) -> Error {
    Error::Format {
        node: None,
        format,
        offset,
        kind: FormatErrorKind::Truncated { needed },
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::Cow;
    use alloc::sync::Arc;
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_bytes::{IoError, Memory, ReadAt};

    use super::{bad, bad_magic, read_all, read_exact, read_upto, short};
    use crate::{Error, FormatErrorKind, FormatId, Source};

    /// Bytes that are not "in memory" to a reader: no `as_slice`.
    struct Opaque(Vec<u8>);

    impl ReadAt for Opaque {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }

        fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
            let rest = usize::try_from(off)
                .ok()
                .and_then(|o| self.0.get(o..))
                .unwrap_or_default();
            let n = rest.len().min(buf.len());
            if let (Some(d), Some(s)) = (buf.get_mut(..n), rest.get(..n)) {
                d.copy_from_slice(s);
            }
            Ok(n)
        }
    }

    fn sources() -> [Source; 2] {
        let b: Vec<u8> = (0u8..10).collect();
        [Memory::source(b.clone()), Arc::new(Opaque(b))]
    }

    #[test]
    fn read_upto_is_bounded_by_the_bytes_that_exist() {
        for src in sources() {
            assert_eq!(read_upto(&src, 0, 4), Ok(vec![0, 1, 2, 3]));
            assert_eq!(read_upto(&src, 7, 64), Ok(vec![7, 8, 9]), "fewer at the end");
            assert_eq!(read_upto(&src, 10, 64), Ok(vec![]), "none at the end");
            assert_eq!(read_upto(&src, u64::MAX, u64::MAX), Ok(vec![]), "none past it");
            assert_eq!(read_upto(&src, 3, 0), Ok(vec![]));
            assert_eq!(read_upto(&src, 0, u64::MAX).map(|v| v.len()), Ok(10));
        }
    }

    #[test]
    fn read_exact_refuses_a_range_past_the_end_before_reading() {
        const F: FormatId = FormatId::new("archive.zip");
        for src in sources() {
            assert_eq!(read_exact(&src, 2, 3, 3, "three", F), Ok(vec![2, 3, 4]));
            assert_eq!(read_exact(&src, 10, 0, 0, "none", F), Ok(vec![]), "nothing at the end");
            assert_eq!(
                read_exact(&src, 2, 4, 3, "three", F),
                Err(Error::Limit {
                    what: "three",
                    limit: 3,
                    needed: 4
                })
            );
            assert_eq!(
                read_exact(&src, 8, 4, 64, "any", F),
                Err(short(F, 8, 2)),
                "two bytes short"
            );
            assert_eq!(
                read_exact(&src, 12, 4, 64, "any", F),
                Err(short(F, 12, 6)),
                "past the end"
            );
            assert_eq!(
                read_exact(&src, u64::MAX, 2, 64, "any", F),
                Err(short(F, u64::MAX, 2)),
                "an offset that wraps"
            );
        }
    }

    #[test]
    fn read_all_refuses_above_the_limit_and_borrows_memory() {
        let [mem, opaque] = sources();
        let want: Vec<u8> = (0u8..10).collect();
        assert!(matches!(read_all(&mem, 10, "ten"), Ok(Cow::Borrowed(b)) if b == want.as_slice()));
        assert!(matches!(read_all(&opaque, 10, "ten"), Ok(Cow::Owned(b)) if b == want));
        for src in [&mem, &opaque] {
            assert_eq!(
                read_all(src, 9, "nine").map(Cow::into_owned),
                Err(Error::Limit {
                    what: "nine",
                    limit: 9,
                    needed: 10
                }),
                "the limit holds for bytes in memory too"
            );
        }
        let empty: Source = Arc::new(Opaque(Vec::new()));
        assert_eq!(read_all(&empty, 0, "none").map(Cow::into_owned), Ok(vec![]));
    }

    #[test]
    fn the_structural_errors() {
        const F: FormatId = FormatId::new("archive.zip");
        let f = F;
        assert_eq!(
            bad(f, 7, "magic"),
            Error::Format {
                node: None,
                format: f,
                offset: 7,
                kind: FormatErrorKind::BadField { field: "magic" }
            }
        );
        assert_eq!(
            bad_magic(f, 5),
            Error::Format {
                node: None,
                format: f,
                offset: 5,
                kind: FormatErrorKind::BadMagic
            }
        );
        assert_eq!(
            short(f, 9, 3),
            Error::Format {
                node: None,
                format: f,
                offset: 9,
                kind: FormatErrorKind::Truncated { needed: 3 }
            }
        );
    }
}
