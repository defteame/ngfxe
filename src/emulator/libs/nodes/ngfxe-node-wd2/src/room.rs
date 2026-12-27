// SPDX-License-Identifier: MPL-2.0

//! The room the DSP's translator takes in the second node ([`crate::second`]). Its tables keep a place for every link of
//! every block it ever made, the dropped ones' too, and give none back while it lives (`ngfxe_xlat::exec::Counted`), so
//! they grow for as long as the phone is used. A page's worker that is refused memory ends the phone's run, for the DSP is
//! there. Once so many places are taken ([`PLACES`]) the translator begins anew, between two runs of the core, and makes
//! again only what is met often. The phone's state does not show it.

use alloc::vec::Vec;

use crate::node::Wd2Node;

/// The places at which the second node's translator begins anew. In a page a worker has little memory, and a day with ten
/// calls takes 112,000. Elsewhere that day's blocks are larger and take 206,000: a limit under these would have a call make
/// its blocks again and again.
pub(crate) const PLACES: u32 = if cfg!(target_arch = "wasm32") { 1 << 17 } else { 1 << 19 };

/// What it took.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Taken {
    /// The most places at once.
    pub(crate) most: u32,
    /// The times it began anew.
    pub(crate) anew: u32,
}

/// The room a node's DSP translator has.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Room {
    /// The places it may take ([`PLACES`]).
    pub(crate) places: u32,
    taken: Taken,
    /// The blocks it made that the machine's node has been told of ([`Wd2Node::room_made`]).
    told: usize,
}

impl Room {
    pub(crate) const fn new(places: u32) -> Room {
        Room {
            places,
            taken: Taken { most: 0, anew: 0 },
            told: 0,
        }
    }
}

impl Wd2Node {
    /// The links its DSP's translator has room for from the start: in the second node, whose translators follow each other,
    /// as many as it may take, elsewhere none.
    #[cfg(dsp_xlat)]
    pub(crate) fn room_links(&self) -> u32 {
        if self.fab.second.is_some() {
            self.room.places.min(PLACES)
        } else {
            0
        }
    }

    /// Between two runs of the core: the DSP's translator begun anew where its places are taken.
    pub(crate) fn tidy_room(&mut self) {
        let n = self.dsp_places();
        let r = &mut self.room;
        r.taken.most = r.taken.most.max(n);
        if n >= r.places {
            r.taken.anew += 1;
            r.told = 0;
            self.dsp_xlat_afresh();
        }
    }

    /// The blocks the DSP's translator made since this was last asked, for the machine's node to keep
    /// ([`Wd2Node::keep_second`]): `most` bytes at most, what is left over the next time.
    pub(crate) fn room_made(&mut self, most: usize) -> Vec<u8> {
        let (made, told) = self.dsp_made_since(self.room.told, most);
        self.room.told = told;
        made
    }

    /// What the DSP's translator took so far.
    pub(crate) fn room_taken(&self) -> Taken {
        let t = self.room.taken;
        Taken {
            most: t.most.max(self.dsp_places()),
            ..t
        }
    }
}
