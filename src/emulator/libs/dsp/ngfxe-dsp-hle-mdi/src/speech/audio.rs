// SPDX-License-Identifier: MPL-2.0

//! The recorder's chunks and their due, and the player's stop and its consumption.

use super::*;

impl Speech {
    // --- the recorder -----------------------------------------------------------------------------------------------

    /// An `E8/1D`: `[u16 frames sent before][u16 4]` and four slots, each `[00]` and a frame of the asked mode.
    pub(super) fn rec_chunk(&self, pl: &mut [u8; DATA_BYTES]) {
        pl.fill(0);
        let n = self.rec_sent.wrapping_mul(SLOTS as u32);
        pl[..2].copy_from_slice(&be16(n));
        pl[2..4].copy_from_slice(&be16(SLOTS as u32));
        for k in 0..SLOTS {
            let slot = DATA_HDR + k * SLOT_BYTES;
            // [S] no AMR encoder here: every frame is its mode's silence, whatever the microphone heard
            if usize::from(self.frame_bytes) == SILENCE_122.len() {
                pl[slot + 1..slot + 1 + SILENCE_122.len()].copy_from_slice(&SILENCE_122);
            } else {
                pl[slot + 1..slot + 1 + SILENCE_59.len()].copy_from_slice(&SILENCE_59);
            }
        }
    }

    /// When `E8/1D` number `j` goes out.
    pub(super) fn rec_due(&self, j: u32) -> u64 {
        let mut t = self
            .rec_from
            .wrapping_add(self.ms(FIRST_DATA_MS))
            .wrapping_add(self.ms(FRAME_MS).wrapping_mul(u64::from(j) * SLOTS as u64));
        if j == self.rec_last {
            t = t.wrapping_add(self.ms(LAST_DATA_LATE_MS));
        }
        t
    }

    // --- the player -------------------------------------------------------------------------------------------------

    pub(super) fn stop_playing(&mut self) {
        self.playing = false;
        self.held = 0;
        self.ack_owed = false;
    }

    /// The player's consumptions by `now`: two messages each, an answer owed sent.
    pub(super) fn consume(&mut self, now: u64) -> Option<Answer> {
        if !self.playing || self.play_next > now {
            return None;
        }
        self.play_next = self.play_next.wrapping_add(self.ms(PLAY_EVERY_MS));
        self.held = self.held.saturating_sub(2);
        if self.ack_owed {
            self.ack_owed = false;
            let peer = self.ack_peer;
            return self.answer(PLAY_TAKEN, peer, &be16(1));
        }
        None
    }
}
