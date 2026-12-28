// SPDX-License-Identifier: MPL-2.0

//! A medium as a view: a name, a 64-bit length and bytes read on demand through a [`ReadAt`] (`ngfxe-bytes`), never a
//! slice of the whole. A NOR die of 16 MiB is held whole and answers [`MediaView::as_slice`]; the view is paged so that
//! a medium no `&[u8]` of a 32-bit host can hold (a DiskOnChip, a memory card, an eMMC of 32 GB) fits behind it too.
//!
//! A node's store (`ngfxe-emu-bus`'s `Store`) is a [`ReadAt`] over its bytes. A view borrows its medium between steps,
//! while nothing writes it, so its bytes do not change during its life, as [`ReadAt`] requires.
//!
//! A reader reads a range ([`MediaView::read_at`]), walks the pages ([`MediaView::pages`]: a file writer, a digest),
//! or takes the medium whole ([`MediaView::whole`]: a kept phone's shadow, the PMM laid on the die). A finished session
//! keeps each medium as a [`MediaHandle`] ([`MediaView::to_handle`]), read on demand by the frontend that writes it.

use alloc::borrow::Cow;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// A source's bytes whole ([`MediaView::whole`], or a [`MediaHandle`] a finished session left): its slice when it is in
/// memory, else a copy read through it.
pub use ngfxe_bytes::read_whole;
pub use ngfxe_bytes::{IoError, ReadAt};

/// A handle to a medium, read on demand ([`MediaView::to_handle`]): a finished session's media, which outlive the
/// machine. Shared, `Send` and `Sync` on every target, as a finished session crosses threads and workers; it holds a
/// copy of the medium as it was when taken.
pub type MediaHandle = Arc<dyn ReadAt + Send + Sync>;

/// One of a node's media as it holds it now ([`PhoneIo::medium`](super::PhoneIo::medium)): its name, its length and
/// its bytes, read on demand.
#[derive(Copy, Clone)]
pub struct MediaView<'a> {
    /// Its name on its node (`"nor"`): with the node's id, the media slot a media set supplies it under (`"upp.nor"`).
    pub name: &'static str,
    bytes: &'a dyn ReadAt,
    made: Option<u64>,
}

impl<'a> MediaView<'a> {
    /// The medium `name`, its bytes read through `bytes`.
    #[must_use]
    pub const fn new(name: &'static str, bytes: &'a dyn ReadAt) -> MediaView<'a> {
        MediaView {
            name,
            bytes,
            made: None,
        }
    }

    /// The medium `name`, its bytes read through `bytes`, which has beside them the contents the phone was made with, known
    /// by `made`.
    #[must_use]
    pub const fn over(name: &'static str, bytes: &'a dyn ReadAt, made: u64) -> MediaView<'a> {
        MediaView {
            name,
            bytes,
            made: Some(made),
        }
    }

    /// What the contents the phone was made with are known by, for a medium that has them beside those of now. A snapshot
    /// holds such a medium as what differs from them, and is of them, not of what the medium held as the run started.
    #[must_use]
    pub const fn made(&self) -> Option<u64> {
        self.made
    }

    /// Its length, bytes.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.bytes.len()
    }

    /// Whether it holds no byte.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Fills `out` from offset `off`.
    ///
    /// # Errors
    /// [`IoError::UnexpectedEof`] past its end; what its store reports.
    pub fn read_at(&self, off: u64, out: &mut [u8]) -> Result<(), IoError> {
        self.bytes.read_exact_at(off, out)
    }

    /// The whole medium as a slice, when it is held whole in memory (the NOR's die): the zero-copy path.
    #[must_use]
    pub fn as_slice(&self) -> Option<&'a [u8]> {
        self.bytes.as_slice()
    }

    /// Calls `each(offset, bytes)` for its pages in order, `page` bytes each (at least 1; the last may be shorter),
    /// through the slice when it is in memory, else through one page's buffer.
    ///
    /// # Errors
    /// What its store reports, at the first page it cannot read (the pages before it were handed on).
    pub fn pages(&self, page: usize, mut each: impl FnMut(u64, &[u8])) -> Result<(), IoError> {
        let page = page.max(1);
        if let Some(all) = self.as_slice() {
            let mut at = 0u64;
            for p in all.chunks(page) {
                each(at, p);
                at = at.saturating_add(p.len() as u64);
            }
            return Ok(());
        }
        let len = self.len();
        let step = page as u64;
        let mut buf = vec![0u8; usize::try_from(len.min(step)).unwrap_or(page)];
        let mut at = 0u64;
        while at < len {
            let n = usize::try_from((len - at).min(step)).unwrap_or(page);
            let Some(p) = buf.get_mut(..n) else {
                break;
            };
            self.bytes.read_exact_at(at, p)?;
            each(at, p);
            at = at.saturating_add(n as u64);
        }
        Ok(())
    }

    /// The whole medium, for a reader that must hold it whole: its slice when it is in memory, else a copy of every
    /// page.
    ///
    /// # Errors
    /// [`IoError::NoMem`] for a medium longer than this host's memory can address; what its store reports.
    pub fn whole(&self) -> Result<Cow<'a, [u8]>, IoError> {
        read_whole(self.bytes)
    }

    /// A handle to the medium as it is now ([`MediaHandle`]): one copy, which outlives the machine.
    ///
    /// # Errors
    /// As [`MediaView::whole`].
    pub fn to_handle(&self) -> Result<MediaHandle, IoError> {
        Ok(match self.as_slice() {
            Some(all) => Arc::new(ngfxe_bytes::Memory::from_arc(Arc::from(all))),
            None => Arc::new(ngfxe_bytes::Memory::new(self.whole()?.into_owned())),
        })
    }

    /// Every byte of it, copied (for a test that knows the medium is small).
    ///
    /// # Errors
    /// As [`MediaView::whole`].
    pub fn to_vec(&self) -> Result<Vec<u8>, IoError> {
        Ok(self.whole()?.into_owned())
    }
}

impl fmt::Debug for MediaView<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaView")
            .field("name", &self.name)
            .field("len", &self.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A medium that is not in memory: every read a copy, no slice.
    struct Paged(Vec<u8>);

    impl ReadAt for Paged {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }
        fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
            let at = usize::try_from(off).unwrap_or(usize::MAX).min(self.0.len());
            let n = buf.len().min(self.0.len() - at);
            buf[..n].copy_from_slice(&self.0[at..at + n]);
            Ok(n)
        }
    }

    /// A view reads the same through its slice and through its pages, and a range at either; a medium not in memory
    /// is taken whole by its pages.
    #[test]
    fn a_view_reads_the_same_whether_its_medium_is_in_memory_or_not() {
        let bytes: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
        let held = ngfxe_bytes::Memory::new(bytes.clone());
        let paged = Paged(bytes.clone());
        for (view, slice) in [
            (MediaView::new("nor", &held), true),
            (MediaView::new("card", &paged), false),
        ] {
            assert_eq!((view.len(), view.is_empty()), (10_000, false));
            assert_eq!(view.as_slice().is_some(), slice);
            // its pages, in order: 4096, 4096, 1808
            let mut seen = Vec::new();
            let mut at = Vec::new();
            view.pages(4096, |off, p| {
                at.push((off, p.len()));
                seen.extend_from_slice(p);
            })
            .expect("its pages");
            assert_eq!(at, [(0, 4096), (4096, 4096), (8192, 1808)]);
            assert_eq!(seen, bytes);
            // a range, and past the end
            let mut r = [0u8; 3];
            view.read_at(258, &mut r).expect("a range");
            assert_eq!(r, [2, 3, 4]);
            assert!(view.read_at(9_999, &mut r).is_err());
            // whole: borrowed when in memory, a copy when not; a handle of its own reads the same
            let whole = view.whole().expect("whole");
            assert_eq!(matches!(whole, Cow::Borrowed(_)), slice);
            assert_eq!(&*whole, &bytes[..]);
            let kept = view.to_handle().expect("a handle");
            assert_eq!((kept.len(), kept.as_slice()), (10_000, Some(&bytes[..])));
            assert_eq!(read_whole(&*kept).expect("whole"), &bytes[..]);
            assert_eq!(view.to_vec().expect("its bytes"), bytes);
        }
        // a page of 0 is a page of 1; an empty medium has no page
        let empty = ngfxe_bytes::Memory::new(Vec::new());
        let mut n = 0;
        MediaView::new("e", &empty).pages(0, |_, _| n += 1).expect("none");
        assert_eq!(n, 0);
        let mut ones = 0;
        MediaView::new("p", &Paged(vec![1, 2, 3]))
            .pages(0, |_, p| ones += p.len())
            .expect("three");
        assert_eq!(ones, 3);
        assert_eq!(
            alloc::format!("{:?}", MediaView::new("nor", &held)),
            "MediaView { name: \"nor\", len: 10000, .. }"
        );
    }
}
