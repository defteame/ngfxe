// SPDX-License-Identifier: MPL-2.0

//! The receive chain's delay ([`RxDelay`]): from a sample's instant on the air to its word in the modem front end's
//! FIFO, on a board whose RF die names one (`ngfxe_desc::RfPart::rx_delay`). The window still opens at its strobe and
//! its samples are still heard at their instants, so the delay moves only when the DSP has them. A block still on its
//! way when the window closes is dropped, the model taking the FIFO's input to be the window's \[D\].

use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::mfi::{BLOCK_SAMPLES, BLOCK_WORDS};

/// The delay line's section leaf (LLE mode, a board whose RF die names a receive delay): `mfi.delay`.
pub const DELAY_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi.delay", DELAY_STATE_VERSION);
/// Its version.
pub const DELAY_STATE_VERSION: u32 = 1;
/// The blocks the line holds at once: a delay a block's duration short of this many blocks fits ([`RxDelay::fits`]).
pub const DELAY_BLOCKS: usize = 16;

/// The receive chain's delay line: the blocks the window completed and the DSP does not have yet, each with the
/// machine tick it reaches the FIFO (see the module doc). Its section is [`DELAY_SECTION`].
#[derive(Visit, Clone, Debug, PartialEq, Eq)]
pub struct RxDelay {
    /// The delay, machine ticks (the part's quarter bits on the build's clocks).
    #[skip(wiring)]
    pub ticks: u64,
    /// The blocks on their way, from slot [`RxDelay::head`]: [`BLOCK_WORDS`] words each, I then Q.
    #[whole]
    pub words: [u16; DELAY_BLOCKS * BLOCK_WORDS],
    /// Each slot's delivery, machine tick.
    #[whole]
    pub due: [u64; DELAY_BLOCKS],
    /// The oldest block's slot.
    #[state]
    pub head: u8,
    /// Blocks on their way.
    #[state]
    pub n: u8,
    /// Blocks delivered.
    #[state]
    pub n_delivered: u64,
    /// Blocks dropped at a window's close.
    #[state]
    pub n_dropped: u64,
    /// A load visited the section ([`RxDelay::loading`]).
    #[skip(transient)]
    loaded: bool,
}

impl RxDelay {
    /// An empty line of `ticks` machine ticks.
    #[must_use]
    pub fn new(ticks: u64) -> RxDelay {
        RxDelay {
            ticks,
            words: [0; DELAY_BLOCKS * BLOCK_WORDS],
            due: [0; DELAY_BLOCKS],
            head: 0,
            n: 0,
            n_delivered: 0,
            n_dropped: 0,
            loaded: false,
        }
    }

    /// A load visited the section.
    pub const fn loading(&mut self) {
        self.loaded = true;
    }

    /// After a load: a snapshot without the section (one saved before the board's RF part named its delay,
    /// `ngfxe_catalogue::corrections::RX_DELAYS`) leaves the line as a fresh machine's, empty. The mark is cleared.
    pub fn loaded(&mut self) {
        if !core::mem::replace(&mut self.loaded, false) {
            *self = RxDelay::new(self.ticks);
        }
    }

    /// Whether a delay of `ticks` fits the line with blocks of `block_ticks` ticks: no more than
    /// [`DELAY_BLOCKS`] are on their way at once.
    #[must_use]
    pub const fn fits(ticks: u64, block_ticks: u64) -> bool {
        block_ticks != 0 && ticks / block_ticks + 2 <= DELAY_BLOCKS as u64
    }

    /// A block completed at its last sample `last`, on its way.
    pub fn push(&mut self, last: u64, iq: &[(i16, i16); BLOCK_SAMPLES]) {
        if usize::from(self.n) == DELAY_BLOCKS {
            // full (a delay [`RxDelay::fits`] refuses): the oldest goes
            self.head = ((usize::from(self.head) + 1) % DELAY_BLOCKS) as u8;
            self.n -= 1;
            self.n_dropped = self.n_dropped.wrapping_add(1);
        }
        let slot = (usize::from(self.head) + usize::from(self.n)) % DELAY_BLOCKS;
        for (k, &(i, q)) in iq.iter().enumerate() {
            self.words[slot * BLOCK_WORDS + 2 * k] = i as u16;
            self.words[slot * BLOCK_WORDS + 2 * k + 1] = q as u16;
        }
        self.due[slot] = last.saturating_add(self.ticks);
        self.n += 1;
    }

    /// The next delivery, machine tick; `None` when nothing is on its way.
    #[must_use]
    pub fn next_due(&self) -> Option<u64> {
        (self.n != 0).then(|| self.due[usize::from(self.head)])
    }

    /// The oldest block when it is due by machine tick `now`, off the line.
    pub fn pop_due(&mut self, now: u64) -> Option<[(i16, i16); BLOCK_SAMPLES]> {
        if self.next_due()? > now {
            return None;
        }
        let slot = usize::from(self.head);
        let w = &self.words[slot * BLOCK_WORDS..(slot + 1) * BLOCK_WORDS];
        let block = core::array::from_fn(|k| (w[2 * k] as i16, w[2 * k + 1] as i16));
        self.head = ((slot + 1) % DELAY_BLOCKS) as u8;
        self.n -= 1;
        self.n_delivered = self.n_delivered.wrapping_add(1);
        Some(block)
    }

    /// The window closed: what is on its way is dropped.
    pub fn drop_all(&mut self) {
        self.n_dropped = self.n_dropped.wrapping_add(u64::from(self.n));
        self.n = 0;
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut impl core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mfi.delay the receive chain's delay: {} machine tick(s); {} block(s) delivered, {} dropped at a window's \
             close, {} on their way",
            self.ticks, self.n_delivered, self.n_dropped, self.n
        )
    }
}
