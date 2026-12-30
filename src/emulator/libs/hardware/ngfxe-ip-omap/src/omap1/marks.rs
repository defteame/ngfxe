// SPDX-License-Identifier: MPL-2.0

//! Which of a DMA's channels are on and which have a piece under way: what the many looks at a controller, several for
//! each piece it moves, need to go through.

use ngfxe_emu_core::{Skip, Visit, Visitor};

/// The marks of `N` channels, fewer than 16. No state: they follow from the channels. A load leaves every mark, and the
/// controller finds them out at its next look; until then, a marked channel may be neither.
#[derive(Clone, Copy, Debug)]
pub(super) struct Marks<const N: usize> {
    on: u16,
    busy: u16,
}

impl<const N: usize> Marks<N> {
    /// No channel is on or has a piece under way.
    pub(super) const NONE: Marks<N> = Marks { on: 0, busy: 0 };
    const ALL: u16 = (1 << N) - 1;

    /// Channel `n` is `on`, and `busy` with a piece.
    #[inline]
    pub(super) const fn set(&mut self, n: usize, on: bool, busy: bool) {
        self.on = self.on & !(1 << n) | (on as u16) << n;
        self.busy = self.busy & !(1 << n) | (busy as u16) << n;
    }

    /// Whether channel `n` is marked so.
    pub(super) const fn has(&self, n: usize, on: bool, busy: bool) -> bool {
        (self.on >> n & 1 != 0) == on && (self.busy >> n & 1 != 0) == busy
    }

    /// Whether a load left them.
    #[inline]
    pub(super) const fn unknown(&self) -> bool {
        self.on > Self::ALL
    }

    /// The channels with a piece under way, by number.
    #[inline]
    pub(super) fn busy(&self) -> impl Iterator<Item = usize> + use<N> {
        each(self.busy & Self::ALL)
    }

    /// The channels that are on, in turn: from the one behind channel `last` round to `last` itself.
    #[inline]
    pub(super) fn on_after(&self, last: u8) -> impl Iterator<Item = usize> + use<N> {
        let on = self.on & Self::ALL;
        let behind = on & !0 << (last & 15) << 1;
        each(behind).chain(each(on & !behind))
    }
}

/// The bits of `some`, from the lowest.
#[inline]
fn each(mut some: u16) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        let n = some.trailing_zeros() as usize;
        some &= some.wrapping_sub(1);
        (n < 16).then_some(n)
    })
}

/// They say nothing the channels don't.
impl<const N: usize> PartialEq for Marks<N> {
    fn eq(&self, _: &Marks<N>) -> bool {
        true
    }
}

impl<const N: usize> Eq for Marks<N> {}

impl<const N: usize> Visit for Marks<N> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.skip(Skip::Derived);
        if v.loading() {
            (self.on, self.busy) = (u16::MAX, u16::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_channels_that_are_on_come_in_turn() {
        for on in 0..1u16 << 6 {
            let marks = Marks::<6> { on, busy: on };
            assert!(marks.busy().eq((0..6).filter(|n| on >> n & 1 != 0)));
            for last in 0..6u8 {
                let turns = (1..=6).map(|k| (usize::from(last) + k) % 6);
                assert!(
                    marks.on_after(last).eq(turns.filter(|n| on >> n & 1 != 0)),
                    "{on:#b} after {last}"
                );
            }
        }
    }
}
