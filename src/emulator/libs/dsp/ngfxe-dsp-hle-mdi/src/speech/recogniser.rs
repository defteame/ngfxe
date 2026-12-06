// SPDX-License-Identifier: MPL-2.0

//! The recogniser: listening stopped, a frame's energy heard, the word decided and its recording ended, a word
//! recognised against the models, a model made.

use super::*;

impl Speech {
    pub(super) fn stop_listening(&mut self) {
        self.listening = false;
        self.frames = 0;
        self.floor = 0;
        self.region = NONE;
        self.run = 0;
        self.onset = NONE;
        self.last = 0;
        self.loud_sum = 0;
    }

    /// Frame `k`'s mean square (80 samples from the listening's sample `80 · k`).
    fn energy<K: MicPort + ?Sized>(mic: Option<&K>, k: u32) -> u64 {
        const N: usize = (RATE / 1000 * RFRAME_MS) as usize;
        let Some(mic) = mic else { return 0 };
        let mut pcm = [0i16; N];
        mic.read(k.wrapping_mul(N as u32), &mut pcm);
        let e: u64 = pcm.iter().map(|&s| (i64::from(s) * i64::from(s)) as u64).sum();
        e / N as u64
    }

    /// The frames heard by `now`, each once all its samples have been.
    pub(super) fn hear<K: MicPort + ?Sized>(&mut self, mic: Option<&K>, now: u64) {
        while self.listening && !self.decided {
            let end = self
                .listen_from
                .wrapping_add(u64::from(self.frames + 1).wrapping_mul(self.ms(RFRAME_MS)));
            if end > now {
                break;
            }
            let k = self.frames;
            let e = Self::energy(mic, k);
            self.frames += 1;
            if k < NOISE_FRAMES {
                self.floor = self.floor.saturating_add(e);
                if k + 1 == NOISE_FRAMES {
                    self.floor /= u64::from(NOISE_FRAMES);
                }
                continue;
            }
            // three times the floor's RMS: nine times its mean square
            let edge = EDGE_ENERGY.max(self.floor.saturating_mul(9));
            let speech = SPEECH_ENERGY.max(self.floor.saturating_mul(9));
            if e >= edge {
                if self.region == NONE {
                    self.region = k;
                }
                self.last = k;
                self.run = if e >= speech { self.run + 1 } else { 0 };
                if self.onset == NONE && self.run >= SPEECH_RUN {
                    self.onset = self.region;
                }
                if self.onset != NONE {
                    self.loud_sum = self.loud_sum.saturating_add(u64::from(log2_8(e)));
                }
            } else {
                self.run = 0;
                if self.onset == NONE {
                    self.region = NONE;
                }
            }
            let count = self.frames;
            if self.onset == NONE {
                if self.recognising {
                    if count >= RECOGNISE_FRAMES {
                        // no name heard: no match
                        self.decide(count, 0, 0, CAUSE_NONE);
                    }
                } else if count >= LISTEN_FRAMES {
                    // nothing heard: the DSP's 0x435785 (the length left at 100, the start at 0: cause 8)
                    self.decide(count, 0, 100, CAUSE_NONE);
                }
            } else {
                let end = self.last + END_MARGIN;
                if count >= (end + END_HANG).max(END_MIN) || count >= END_MAX {
                    let end = end.min(count);
                    let start = self.onset.saturating_sub(START_MARGIN);
                    let len = end.saturating_sub(start);
                    let cause = if len < MIN_WORD {
                        CAUSE_SHORT
                    } else if len > MAX_WORD {
                        CAUSE_LONG
                    } else {
                        0
                    };
                    self.decide(count, start, len, cause);
                }
            }
        }
    }

    /// The recogniser's decision at frame count `at` (`0x7FE8` bit 11): the word's bounds or the refusal's cause; the
    /// model for a word taken; the last group of a word's recording.
    fn decide(&mut self, at: u32, start: u32, len: u32, cause: u8) {
        self.decided = true;
        self.decision = at;
        self.start = start;
        self.len = len;
        self.cause = cause;
        self.listening = false;
        if self.recognising {
            self.result = self.recognise(len, cause);
            return;
        }
        if cause == 0 {
            self.states = states_for(len);
            self.make_model();
        }
        if self.prompt {
            self.end_word_recording();
        }
    }

    /// A word's recording ends with the recogniser's decision: the group of four frames holding the decision's frame is
    /// the last (the recording's 20 ms frames beside the recogniser's 10 ms ones, from their starts), then `E8/2D`
    /// \[C: measured, twelve decisions from frame 197 to 402: the groups `⌈decision / 8⌉`\].
    fn end_word_recording(&mut self) {
        if self.recording && self.rec_last == NONE {
            let before = (self.rec_from.saturating_sub(self.listen_from) / self.ms(RFRAME_MS).max(1)) as u32;
            self.rec_last = self.decision.saturating_sub(1 + before) / 8;
        }
    }

    /// Voice dialling's result for a name `len` frames long (`cause` 8: none heard): `[u16 (model << 8) | match][u16
    /// score]` (`0x83A536`–`0x83A560`) \[C: the layout\]. Which model matches is the DSP's recogniser's (its models'
    /// features against the name's) \[U\]; here the stored model nearest in length matches when the name is at least
    /// half and at most twice as long, a time warp's bound \[S: every name measured in LLE mode on 04.08 gets the DSP's
    /// answer: the word, 6 dB quieter, twice as long: matched; less than half as long, none: not\].
    fn recognise(&self, len: u32, cause: u8) -> [u8; 4] {
        let (mut best, mut best_d) = (0usize, u32::MAX);
        for (i, &m) in self.model_lens.iter().take(usize::from(self.n_models)).enumerate() {
            let d = len.abs_diff(u32::from(m));
            if d < best_d {
                (best, best_d) = (i, d);
            }
        }
        let m = u32::from(self.model_lens.get(best).copied().unwrap_or(0));
        let matched = cause != CAUSE_NONE && self.n_models != 0 && m != 0 && 2 * len >= m && len <= 2 * m;
        let flag = if matched { MATCH } else { NO_MATCH };
        let score = if matched { SCORE_MATCH } else { SCORE_NONE };
        let s = score.to_be_bytes();
        [best as u8, flag, s[0], s[1]]
    }

    /// The model's bytes: per state, its share of the word's loudness in the first word, the rest 0; the last word
    /// `[states][0]` (the DSP's `([8B07] << 8) + …`, `0x43535F`) — this model's own content in the DSP's size \[S\].
    fn make_model(&mut self) {
        self.model = [0; MODEL_BYTES];
        let n = model_bytes(self.states);
        let per = if self.states == 0 {
            0
        } else {
            (self.loud_sum / u64::from(self.states)).min(0xFFFF) as u32
        };
        for s in 0..self.states as usize {
            let at = s * 28;
            if at + 1 < n {
                self.model[at..at + 2].copy_from_slice(&be16(per));
            }
        }
        if n >= 2 {
            self.model[n - 2] = self.states as u8;
            self.model[n - 1] = 0;
        }
    }

    /// `E8/07`'s answer: the word's bounds, or the refusal's cause (`0x839EE1`); then the recogniser starts afresh
    /// (`0x435963`), the model kept.
    pub(super) fn info(&mut self, peer: Peer) -> Option<Answer> {
        let a = if self.cause == 0 {
            self.train_oks = self.train_oks.wrapping_add(1);
            let s = be16(self.start / 2);
            let e = be16((self.start + self.len) / 2);
            self.answer(MODEL_INFO_OK, peer, &[s[0], s[1], e[0], e[1]])
        } else {
            self.train_fails = self.train_fails.wrapping_add(1);
            self.answer(MODEL_INFO_FAIL, peer, &be16(u32::from(self.cause)))
        };
        self.decided = false;
        self.train_open = false;
        self.stop_listening();
        a
    }
}
