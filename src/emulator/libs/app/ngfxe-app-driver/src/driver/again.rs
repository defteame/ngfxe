// SPDX-License-Identifier: MPL-2.0

//! Whether a phone that writes still writes anything new, or the same pages of its DiskOnChip again and again.
//!
//! The disk's software never writes a sector in its place: written again, it is a page at another place, with the same
//! bytes but for a time or a number in a folder or in the table of clusters. So a page is new unless one nearly like it
//! was written before. A file that grows, a message or a picture is new; a program that writes its settings over and
//! over is not, whatever phone it runs on. In a flash without such a disk every change counts as new.

use ngfxe_card::disk::Disk;

/// A page's bytes, and those with the spare ones behind it.
const PAGE: usize = 512;
const WITH_SPARE: usize = PAGE + 16;
/// The most bytes in which a page written again differs: an entry of a folder is 32 bytes.
const NEARLY: usize = 32;
/// How many pages are remembered, the last ones: what is written again and again, and the blocks the disk's software
/// copies for it.
const REMEMBERED: usize = 1024;
/// How long nothing new has come when a phone writes only the same again, microseconds of its own time. A program can
/// do that for as long as it runs: after a call taken with a folder open, a Nokia 9500's desk wrote its settings anew
/// about every 50 ms for as long as it was watched \[C:run\].
const AGAIN_US: u64 = 5_000_000;

/// What a phone wrote while it was looked at.
#[derive(Default)]
pub(super) struct Written {
    /// When something new was last written, in the phone's own time.
    new: u64,
    /// The disk as last looked at, and its count of changes then.
    disk: Option<Disk>,
    changes: Option<u64>,
    /// The pages, one behind the other, and which of them is forgotten next.
    pages: Vec<u8>,
    next: usize,
}

impl Written {
    /// What is written from `now` on, by a phone with `disk` and its count of `changes`.
    pub(super) fn since(now: u64, disk: Option<Disk>, changes: Option<u64>) -> Self {
        Self {
            new: now,
            disk,
            changes,
            ..Self::default()
        }
    }

    /// A look at `now`: whether the `flash` beside the disk changed since the last one, and the disk where its count of
    /// `changes` is another.
    pub(super) fn look(&mut self, now: u64, flash: bool, changes: Option<u64>, disk: impl FnOnce() -> Option<Disk>) {
        let moved = changes != self.changes;
        self.changes = changes;
        if (moved && self.anything_new(disk())) || flash {
            self.new = now;
        }
    }

    /// Whether nothing new has come for [`AGAIN_US`] at `now`.
    pub(super) fn only_again(&self, now: u64) -> bool {
        now.saturating_sub(self.new) >= AGAIN_US
    }

    /// Whether `disk` has a page that is new since the last look. All of them are where there was no disk to look at.
    fn anything_new(&mut self, disk: Option<Disk>) -> bool {
        let (Some(was), Some(now)) = (self.disk.take(), disk.as_ref()) else {
            self.disk = disk;
            return true;
        };
        let mut new = false;
        for b in now.changed(&was) {
            let old = was.block(b);
            for (n, page) in now.block(b).into_iter().flat_map(|b| b.chunks(WITH_SPARE).enumerate()) {
                let same = old.is_some_and(|o| o.chunks(WITH_SPARE).nth(n) == Some(page));
                let page = page.get(..PAGE).unwrap_or_default();
                if !same && page.iter().any(|&x| x != 0xFF) {
                    new |= self.first_time(page);
                }
            }
        }
        self.disk = disk;
        new
    }

    /// Remembers `page`, in the place of the one it was before. Whether there was none.
    fn first_time(&mut self, page: &[u8]) -> bool {
        let differs = |old: &[u8]| old.iter().zip(page).filter(|(a, b)| a != b).count();
        if let Some(old) = self.pages.chunks_mut(PAGE).find(|old| differs(old) <= NEARLY) {
            old.copy_from_slice(page);
            return false;
        }
        if self.pages.len() < REMEMBERED * PAGE {
            self.pages.extend_from_slice(page);
        } else {
            self.pages[self.next * PAGE..][..PAGE].copy_from_slice(page);
            self.next = (self.next + 1) % REMEMBERED;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_card::disk::FLOOR;

    use super::*;

    /// A chip with `page` written on block `b`, page `n`, over `disk`.
    fn write(disk: &Disk, b: u32, n: usize, page: &[u8]) -> Disk {
        let mut d = disk.clone();
        d.block_mut(b).expect("the block")[n * WITH_SPARE..][..PAGE].copy_from_slice(page);
        d
    }

    /// A page of a file: every byte another than in the page of any other `n`.
    fn page(n: u8) -> [u8; PAGE] {
        std::array::from_fn(|i| u8::try_from(i % 200).expect("under 200").wrapping_add(n))
    }

    /// The `n`th page of a long file.
    fn nth(n: usize) -> [u8; PAGE] {
        let n = u16::try_from(n).expect("a short number").to_be_bytes();
        std::array::from_fn(|i| n[i % 2])
    }

    /// Looks every 100 ms at a phone that writes `page(n)` before look `n`, and `flash` at some: when it is let go, in
    /// looks.
    fn let_go(page: impl Fn(u64) -> [u8; PAGE], flash: impl Fn(u64) -> bool) -> Option<u64> {
        let mut d = Disk::erased(FLOOR).expect("a chip of a size there is");
        let mut w = Written::since(0, Some(d.clone()), Some(0));
        (1..=300u64).find(|&n| {
            let at = usize::try_from(n).expect("a look");
            d = write(&d, u32::try_from(at / 64).expect("a block"), at % 64, &page(n));
            w.look(n * 100_000, flash(n), Some(n), || Some(d.clone()));
            w.only_again(n * 100_000)
        })
    }

    #[test]
    fn a_phone_that_writes_the_same_again_is_through_after_five_seconds_of_it() {
        let same = |n: u64| page(u8::try_from(n % 3).expect("one of three"));
        // the third of the three pages is the last new thing, at look 3
        assert_eq!(let_go(same, |_| false), Some(53));
        // something new among them, at look 40
        assert_eq!(let_go(|n| if n == 40 { page(9) } else { same(n) }, |_| false), Some(90));
        // the flash beside the disk counts at every change
        assert_eq!(let_go(same, |n| n == 40), Some(90));
        assert_eq!(let_go(same, |n| n % 40 == 0), None);
        // a file that grows
        let grows = |n: u64| nth(usize::try_from(n).expect("a look"));
        assert_eq!(let_go(grows, |_| false), None);
    }

    #[test]
    fn a_page_written_again_elsewhere_is_not_new_and_a_growing_file_is() {
        let mut d = Disk::erased(FLOOR).expect("a chip of a size there is");
        let mut w = Written::since(0, Some(d.clone()), None);
        for (n, new) in [(1, true), (2, true), (1, false), (2, false), (3, true)]
            .into_iter()
            .enumerate()
        {
            d = write(&d, 3, n, &page(new.0));
            assert_eq!(w.anything_new(Some(d.clone())), new.1, "write {n}");
        }
        // an entry of a folder in it anew each time, however often
        let mut folder = page(4);
        for n in 0..40u8 {
            folder[64..96].fill(n);
            d = write(&d, 4, usize::from(n), &folder);
            assert_eq!(w.anything_new(Some(d.clone())), n == 0, "entry {n}");
        }
        // one byte more than an entry
        folder[64..97].fill(0xEE);
        d = write(&d, 5, 0, &folder);
        assert!(w.anything_new(Some(d.clone())));
        // a block erased is nothing written, and nothing is no news
        assert!(d.lay(3, None));
        assert!(!w.anything_new(Some(d.clone())));
        assert!(!w.anything_new(Some(d)));
    }

    #[test]
    fn the_oldest_page_is_forgotten() {
        let mut w = Written::default();
        assert!((0..=REMEMBERED).all(|n| w.first_time(&nth(n))));
        assert_eq!(w.pages.len(), REMEMBERED * PAGE);
        assert!(!w.first_time(&nth(1)));
        assert!(w.first_time(&nth(0)));
    }
}
