// SPDX-License-Identifier: MPL-2.0

//! The DSP's STI trace (LLE mode): a decoder for the messages the DSP writes to STI's data-output registers (`STIDOAR`,
//! `STIDODR`, [`super::Sti`]'s DSP rows). It is a diagnostic channel, never state the machine acts on.
//!
//! What the DSP does \[C: 04.08\]: in reached code it writes `STITER0` once, `STITER1` three times and `STIDBWR` once (a
//! set-up, by their count), and `STIDOAR` and `STIDODR` four times each; the linear sweep adds 14 and 33, more data
//! writes than address writes. Nothing on the six builds' boots to `main`'s first idle touches STI, so whether the DSP
//! emits any trace is not known.
//!
//! The framing \[S\]: a write to `STIDOAR` (data-output address, by its name) opens a message addressed to its value and
//! closes the one before; each write to `STIDODR` (data-output data) is the open message's next word. A message is well
//! formed with an address and at least one word. An address closed with no word is empty, and a word with no open
//! address is an orphan; both are malformed and counted apart (the negative control). The first [`MSG_WORDS`] words are
//! kept; a longer message is kept truncated and counted. What the addresses and words mean is \[U\]: the DSP's trace
//! routines are not read.

use core::fmt;

use ngfxe_emu_state::Visit;

/// The words a message keeps.
pub const MSG_WORDS: usize = 16;

/// One well-formed message.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct StiMessage {
    /// Its address (`STIDOAR`'s value).
    pub addr: u16,
    /// Its words, all counted (past [`MSG_WORDS`] not kept).
    pub n: u16,
    /// The first [`MSG_WORDS`] of them.
    pub words: [u16; MSG_WORDS],
}

impl StiMessage {
    /// The words kept.
    #[must_use]
    pub fn kept(&self) -> &[u16] {
        &self.words[..usize::from(self.n).min(MSG_WORDS)]
    }
}

impl fmt::Display for StiMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:04X} [{}]", self.addr, self.n)?;
        for w in self.kept() {
            write!(f, " {w:04X}")?;
        }
        if usize::from(self.n) > MSG_WORDS {
            f.write_str(" ...")?;
        }
        Ok(())
    }
}

/// What a write closed.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Closed {
    /// A well-formed message.
    Message(StiMessage),
    /// An address with no word (malformed).
    Empty {
        /// The address.
        addr: u16,
    },
    /// A word with no open address (malformed).
    Orphan {
        /// The word.
        word: u16,
    },
}

/// The decoder's state.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct StiDecoder {
    /// A message is open.
    #[state]
    pub open: bool,
    /// Its address.
    #[state]
    pub addr: u16,
    /// Its words so far.
    #[state]
    pub n: u16,
    /// The first [`MSG_WORDS`] of them.
    #[state]
    pub words: [u16; MSG_WORDS],
    /// Well-formed messages.
    #[state]
    pub well_formed: u64,
    /// Empty messages (malformed).
    #[state]
    pub empty: u64,
    /// Orphan words (malformed).
    #[state]
    pub orphans: u64,
    /// Well-formed messages longer than [`MSG_WORDS`].
    #[state]
    pub truncated: u64,
}

impl StiDecoder {
    /// A decoder with nothing open.
    #[must_use]
    pub const fn new() -> StiDecoder {
        StiDecoder {
            open: false,
            addr: 0,
            n: 0,
            words: [0; MSG_WORDS],
            well_formed: 0,
            empty: 0,
            orphans: 0,
            truncated: 0,
        }
    }

    /// Closes the open message, if any.
    pub fn flush(&mut self) -> Option<Closed> {
        if !self.open {
            return None;
        }
        self.open = false;
        if self.n == 0 {
            self.empty += 1;
            return Some(Closed::Empty { addr: self.addr });
        }
        self.well_formed += 1;
        if usize::from(self.n) > MSG_WORDS {
            self.truncated += 1;
        }
        Some(Closed::Message(StiMessage {
            addr: self.addr,
            n: self.n,
            words: self.words,
        }))
    }

    /// A write of `STIDOAR`: closes the open message and opens one at `addr`.
    pub fn address(&mut self, addr: u16) -> Option<Closed> {
        let closed = self.flush();
        self.open = true;
        self.addr = addr;
        self.n = 0;
        self.words = [0; MSG_WORDS];
        closed
    }

    /// A write of `STIDODR`: the open message's next word, or an orphan.
    pub fn data(&mut self, word: u16) -> Option<Closed> {
        if !self.open {
            self.orphans += 1;
            return Some(Closed::Orphan { word });
        }
        if let Some(w) = self.words.get_mut(usize::from(self.n)) {
            *w = word;
        }
        self.n = self.n.saturating_add(1);
        None
    }

    /// Whether the decoder has read at least one well-formed message.
    #[must_use]
    pub const fn any(&self) -> bool {
        self.well_formed != 0
    }
}
