// SPDX-License-Identifier: MPL-2.0

//! The third port ("L") without its rings: a word a sample both ways, the voice of a Bluetooth module on the port. The
//! block's own cells hold the two words; a node with such a module keeps an [`LVoice`] beside the block.
//!
//! \[C:fw: the 6600's DSP program, 5.53.0's addresses\] The DSP reaches the block at its ports `0x8280` on, so `LTXR`
//! is `0x82B7` and `LRXR` `0x82B8`:
//!
//! | The program | Where |
//! |---|---|
//! | starts the port: `0x3C00` to `0x829E`, `0x7F` to `0x82C6`, acknowledges and unmasks the CTSI's group 1 bits 9 and 10, `LBRSR` = 7, `LSCR` = 3 (words, not bytes) | `0x845B96` |
//! | serves vector 11 at bit 9: reads `LRXR`, and writes `LTXR` in the same pass; bits 10 and 11 it only acknowledges | `0x01A7BE` |
//! | stops it: `LSSR` = 4, waits for `LSSR` bit 9 ([`super::LS_LINE_EMPTY`]), `LSCR` = 4, masks the three bits | `0x845BF4` |
//!
//! So the words that come in set the pace, 8,000 a second as every voice path of the phone \[D: the handler moves the
//! codec interface's speech buffers by one sample a word\], and each is answered by one. The rate fits: `LBRSR` 7 is
//! 232 kbit/s at 26 MHz, and 8,000 words of two bytes with their start and stop bits are 160 \[D\].
//!
//! A sample has 14 bits, at the word's top, and crosses with its high byte first, which the word shows as its low one
//! \[C:fw: the program writes `LTXR` with the two bytes changed over, always (`0x01A9CF`); of a received word it takes the
//! byte whose two lowest bits are ever set for the high one (`0x01A854`), and changes them over until it knows
//! better\].
//!
//! The model \[S\]: the module sends a word every 125 µs while its voice link is up, silence included, and none without
//! one. The first comes 125 µs after the link's rise. What stands in `LTXR` at that moment is what the module takes. The
//! time a word is on the line isn't modelled.

use ngfxe_emu_state::Visit;

/// The words each way a second \[D\].
pub const RATE_HZ: u32 = 8_000;
/// The words of a clip: 2 ms, as the codec interface's.
pub const CLIP: usize = 16;
/// The bits of a sample that cross \[C:fw\].
pub const SAMPLE: u16 = 0xFFFC;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lvoice", STATE_VERSION);

/// The port's words in time.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
#[schema(prefix = "p->")]
pub struct LVoice {
    /// The time between two words, in the node's ticks.
    #[fact("the time between two voice words of the third port in the node's ticks")]
    word: u64,
    /// When the next word is in, in the node's ticks; never without a voice link.
    #[state]
    due: u64,
    /// Words both ways since the link rose.
    #[state]
    pub words: u64,
    /// The phone's samples no clip has taken yet, the first [`LVoice::words`] modulo [`CLIP`] of them.
    #[state]
    clip: [i16; CLIP],
}

impl LVoice {
    /// The port with no voice link, on ticks of `step_hz` a second.
    #[must_use]
    pub const fn new(step_hz: u64) -> LVoice {
        LVoice {
            word: step_hz / RATE_HZ as u64,
            due: u64::MAX,
            words: 0,
            clip: [0; CLIP],
        }
    }

    /// When the next word is in, in the node's ticks; `u64::MAX` without a voice link.
    #[must_use]
    pub const fn due(&self) -> u64 {
        self.due
    }

    /// Follows the module's voice link at `now`.
    pub const fn follow(&mut self, link: bool, now: u64) {
        match (link, self.due != u64::MAX) {
            (true, false) => {
                self.due = now.saturating_add(self.word);
                self.words = 0;
                self.clip = [0; CLIP];
            }
            (false, true) => self.due = u64::MAX,
            _ => {}
        }
    }

    /// The due word's moment, with `ltxr` in `LTXR` and the module's sample `heard`: the word for `LRXR`, and the clip
    /// the phone's samples made once this one fills it, behind the last sample of the clip before (0 for the link's
    /// first). The next word follows on.
    pub fn exchange(&mut self, ltxr: u16, heard: i16) -> (u16, Option<[i16; CLIP + 1]>) {
        let at = (self.words % CLIP as u64) as usize;
        let mut clip = [self.clip[CLIP - 1]; CLIP + 1];
        self.clip[at] = (ltxr.swap_bytes() & SAMPLE).cast_signed();
        self.words = self.words.wrapping_add(1);
        self.due = self.due.saturating_add(self.word);
        let word = (heard.cast_unsigned() & SAMPLE).swap_bytes();
        clip[1..].copy_from_slice(&self.clip);
        (word, (at + 1 == CLIP).then_some(clip))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// No word without a link; with one a word every 125 µs from its rise on, until its fall.
    #[test]
    fn the_link_sets_the_pace() {
        let mut p = LVoice::new(26_000_000);
        p.follow(false, 5);
        assert_eq!(p.due(), u64::MAX);
        p.follow(true, 1_000);
        p.follow(true, 2_000);
        assert_eq!(p.due(), 1_000 + 3_250);
        let _ = p.exchange(0, 0);
        assert_eq!((p.due(), p.words), (1_000 + 2 * 3_250, 1));
        p.follow(false, 8_000);
        assert_eq!(p.due(), u64::MAX);
        p.follow(true, 9_000);
        assert_eq!((p.due(), p.words), (9_000 + 3_250, 0));
    }

    /// A sample's high byte is its word's low one, both ways, and its two lowest bits don't cross.
    #[test]
    fn a_word_s_bytes_are_changed_over() {
        let mut p = LVoice::new(26_000_000);
        p.follow(true, 0);
        assert_eq!(p.exchange(0x3412, 0x1237), (0x3412, None));
        assert_eq!(p.exchange(0x00FF, -1), (0xFCFF, None));
        for _ in 2..CLIP - 1 {
            assert_eq!(p.exchange(0, 0), (0, None));
        }
        let (_, clip) = p.exchange(0xF07F, 0);
        let mut want = [0; CLIP + 1];
        (want[1], want[2], want[CLIP]) = (0x1234, -256, 0x7FF0);
        assert_eq!(clip, Some(want));
        // the next clip comes behind that last sample, a new link's first behind silence
        for (again, before) in [(false, 0x7FF0), (true, 0)] {
            if again {
                p.follow(false, 0);
                p.follow(true, 0);
            }
            let clips: Vec<_> = (0..CLIP).filter_map(|_| p.exchange(0x0400, 0).1).collect();
            let mut want = [4; CLIP + 1];
            want[0] = before;
            assert_eq!(clips, [want]);
        }
    }
}
