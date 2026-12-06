// SPDX-License-Identifier: MPL-2.0

//! The sequencer: the track's bytes and delta times, the events in order (the song's end, a fade, a channel's event,
//! the meta and system-exclusive events, the master volume), MIP and the mutes, GM on.

use super::*;

impl Synth {
    /// One byte of track `t`, advancing it (0x0424EE).
    #[cold]
    fn tbyte<B: Bank + ?Sized>(&mut self, bank: &B, t: usize) -> u16 {
        let w = u32::from(self.s[PTR + t]).wrapping_add(udbl(&self.s, BASE_TRACKS)) & 0xFFFF;
        let par = self.s[PAR + t];
        let b = bank.byte(w, u32::from(par & 1));
        if par != 0 {
            self.s[PTR + t] = self.s[PTR + t].wrapping_add(1);
        }
        self.s[PAR + t] = par ^ 1;
        u16::from(b)
    }

    /// Moves track `t` by `n` bytes, back when negative (0x042544).
    #[cold]
    fn tskip(&mut self, t: usize, n: i32) {
        if n == 0 {
            return;
        }
        let par = i32::from(self.s[PAR + t]);
        let np = (n ^ par) & 1;
        let words = (par + n) >> 1;
        if words != 0 {
            self.s[PTR + t] = self.s[PTR + t].wrapping_add(words as u16);
        }
        self.s[PAR + t] = np as u16;
    }

    /// A variable-length quantity of track `t` (0x042F41): as many bytes as have bit 7 set; `unread` moves back over
    /// it.
    #[cold]
    fn tvlq<B: Bank + ?Sized>(&mut self, bank: &B, t: usize, unread: bool) -> u32 {
        let mut v = 0u32;
        let mut n = 1i32;
        let mut b = self.tbyte(bank, t);
        // [D] a run of bytes with bit 7 ends at the bank's end at the latest: the model stops after 8
        while b & 0x80 != 0 && n < 8 {
            v = (v << 7) | u32::from(b & 0x7F);
            b = self.tbyte(bank, t);
            n += 1;
        }
        v = (v << 7) | u32::from(b & 0x7F);
        if unread {
            self.tskip(t, -n);
        }
        v
    }

    /// Track `t`'s next delta (0x042FA0), and its end when its countdown stays below 0 past its length.
    #[cold]
    fn next_delta<B: Bank + ?Sized>(&mut self, bank: &B, t: usize) {
        let d = self.tvlq(bank, t, false);
        let s = &mut self.s;
        let c = udbl(s, COUNTDOWN + 2 * t).wrapping_add(d << 6);
        set_dbl(s, COUNTDOWN + 2 * t, c);
        let k = udbl(s, TICKS + 2 * t).wrapping_add(d);
        set_dbl(s, TICKS + 2 * t, k);
        if c.cast_signed() >= 0 {
            return;
        }
        // [C] words walked less the parities: the DSP compares it with the length in bytes
        let used = i32::from(s[PTR + t]) - i32::from(s[START_PTR + t]) - i32::from(s[START_PAR + t]) + s16(s[PAR + t]);
        if udbl(s, TRACK_LEN + 2 * t) < (used as u32 & 0xFFFF) {
            s[STATUS + t] = 0;
        }
    }

    /// The sequencer's slice (0x043483 and its resumptions): every track's countdown down by a slice's ticks and its
    /// due events played, then the song's end.
    #[cold]
    pub(crate) fn sequencer<B: Bank + ?Sized>(&mut self, bank: &B) {
        if self.s[FLAGS] & 0x0100 != 0 {
            return;
        }
        self.fade();
        let s = &mut self.s;
        s[FLAGS] &= 0xF7FF;
        let p = udbl(s, POS64).wrapping_add(udbl(s, TPS));
        set_dbl(s, POS64, p);
        let u = udbl(s, POS_US).wrapping_add(10_000);
        set_dbl(s, POS_US, u);
        for t in 0..TRACKS {
            if self.s[PTR + t] == 0 || self.s[STATUS + t] == 0 {
                continue;
            }
            self.s[FLAGS] |= 0x0800;
            if self.s[STATUS + t] == 1 {
                self.s[STATUS + t] = 2;
                self.next_delta(bank, t);
            } else {
                let s = &mut self.s;
                let c = udbl(s, COUNTDOWN + 2 * t).wrapping_sub(udbl(s, TPS));
                set_dbl(s, COUNTDOWN + 2 * t, c);
            }
            while dbl(&self.s, COUNTDOWN + 2 * t) < 0 && self.s[STATUS + t] != 0 {
                self.event(bank, t);
                if self.s[STATUS + t] != 0 {
                    self.next_delta(bank, t);
                }
            }
        }
        if (0..TRACKS).all(|t| self.s[STATUS + t] == 0) && self.s[FLAGS] & 0x0400 == 0 {
            self.song_end(bank);
        }
        self.s[FLAGS] &= 0xFDFF;
    }

    /// Every track done (0x0433BA): a loop to play (or the song's loop-forever flag, bit 13) restarts the song, else
    /// it has ended.
    #[cold]
    fn song_end<B: Bank + ?Sized>(&mut self, bank: &B) {
        let s = &mut self.s;
        let forever = s[FLAGS] & 0x2000 != 0;
        let mut again = forever;
        if s[LOOPS] != 0 {
            if s[LOOPS_DONE] < s[LOOPS] {
                again = true;
            } else {
                s[LOOPS_DONE] = 0xFFFF;
                if !forever {
                    s[LOOPS] = 0;
                }
            }
            s[LOOPS_DONE] = s[LOOPS_DONE].wrapping_add(1);
        }
        let ended = !again;
        if ended {
            s[FLAGS] |= 0x0400;
            self.g.ended = true;
        } else {
            let _ = self.song_start(bank);
        }
    }

    /// The song's volume fade (0x0425B0).
    #[cold]
    fn fade(&mut self) {
        let s = &mut self.s;
        let rate = dbl(s, FADE_RATE);
        if rate == 0 {
            return;
        }
        let pos = dbl(s, FADE_POS).wrapping_sub(rate);
        set_dbl(s, FADE_POS, pos.cast_unsigned());
        let mut v = (pos >> 16) as i16;
        if i32::from(v) > s16(s[FADE_MAX]) {
            v = s[FADE_MAX] as i16;
            set_dbl(s, FADE_RATE, 0);
        }
        if i32::from(v) < s16(s[FADE_MIN]) {
            v = s[FADE_MIN] as i16;
            set_dbl(s, FADE_RATE, 0);
        }
        self.set_song_volume(v as u16);
        if dbl(&self.s, FADE_RATE) == 0 && self.s[FADE_STOP] != 0 {
            self.release_all(true);
            self.song_stop_tracks(true);
        }
    }

    /// One event of track `t` (0x04300C).
    #[cold]
    fn event<B: Bank + ?Sized>(&mut self, bank: &B, t: usize) {
        let mut st = self.tbyte(bank, t);
        if st == 0xFF {
            return self.meta(bank, t);
        }
        if st > 0x7F {
            self.s[RUNNING + t] = st;
        } else {
            self.tskip(t, -1);
            st = self.s[RUNNING + t];
        }
        let ch = usize::from(st & 0x0F);
        match st & 0xF0 {
            0x90 => {
                let note = self.tbyte(bank, t);
                let vel = self.tbyte(bank, t);
                let watched = usize::from(self.g.watch & 0xFF);
                if ch != watched {
                    if vel != 0 {
                        self.note_on(bank, ch, t, note, vel);
                    } else {
                        self.note_off_entry(ch, t, note);
                    }
                } else if vel != 0 {
                    // the light and vibra channel: its notes are reported, not played (0x043121)
                    self.g.watch_state = (self.g.watch_state & 0x100) | vel | 0x200;
                    self.g.watch = (self.g.watch & 0x80FF) | (note << 8);
                } else if note == (self.g.watch >> 8) & 0x7F {
                    self.g.watch_state &= 0x100;
                }
            }
            0x80 => {
                let note = self.tbyte(bank, t);
                let rv = self.tbyte(bank, t);
                let watched = usize::from(self.g.watch & 0xFF);
                if ch != watched {
                    self.note_off_entry(ch, t, note);
                } else if note == (self.g.watch >> 8) & 0x7F {
                    self.g.watch_state = (self.g.watch_state & 0x100) | rv;
                }
            }
            0xB0 => {
                let c = self.tbyte(bank, t);
                let v = self.tbyte(bank, t);
                self.controller(ch, c, v);
            }
            0xC0 => {
                let p = self.tbyte(bank, t);
                self.program(ch, p);
            }
            0xE0 => {
                let lsb = self.tbyte(bank, t);
                let msb = self.tbyte(bank, t);
                self.bend(ch, lsb, msb);
            }
            0xA0 => self.tskip(t, 2),
            0xD0 => self.tskip(t, 1),
            0xF0 if st == 0xF0 || st == 0xF7 => self.sysex(bank, t),
            _ => {}
        }
    }

    /// A meta event (0x043241): the end of a track, a tempo; the rest skipped.
    #[cold]
    fn meta<B: Bank + ?Sized>(&mut self, bank: &B, t: usize) {
        let kind = self.tbyte(bank, t);
        if kind == 0x2F {
            self.s[STATUS + t] = 0;
        } else if kind == 0x51 {
            let w = u32::from(self.s[PTR + t]).wrapping_add(udbl(&self.s, BASE_TRACKS)) & 0xFFFF;
            let p = u32::from(self.s[PAR + t]);
            let tempo = (1..=3).fold(0u32, |a, k| a << 8 | u32::from(bank.byte(w, p + k)));
            set_dbl(&mut self.s, TEMPO, tempo);
            let spq = self.udiv(tempo, 10_000);
            set_dbl(&mut self.s, SPQ, spq);
            let d = self.s[DIVISION];
            self.set_tps(d);
        }
        let n = self.tvlq(bank, t, false);
        self.tskip(t, n.cast_signed());
    }

    /// A system exclusive (0x0435E5): General MIDI 1 and 2 on, the master volume, SP-MIDI's polyphony.
    #[cold]
    fn sysex<B: Bank + ?Sized>(&mut self, bank: &B, t: usize) {
        let mut n = self.tvlq(bank, t, false).cast_signed();
        let b0 = self.tbyte(bank, t);
        n -= 1;
        if b0 == 0x7F || b0 == 0x7E {
            let _ = self.tbyte(bank, t);
            let sub1 = self.tbyte(bank, t);
            let sub2 = self.tbyte(bank, t);
            n -= 3;
            if b0 == 0x7F {
                if sub1 == 4 && sub2 == 1 {
                    n = self.master_volume(bank, t, n);
                } else if sub1 == 0x0B && sub2 == 1 {
                    n = self.mip(bank, t, n);
                }
            } else if sub1 == 9 {
                if sub2 == 1 {
                    self.gm_on(false);
                } else if sub2 == 3 {
                    self.gm_on(true);
                }
            }
        }
        self.tskip(t, n);
    }

    /// The master volume (0x0436BA): the song's volume from the square of the 14-bit value.
    #[cold]
    fn master_volume<B: Bank + ?Sized>(&mut self, bank: &B, t: usize, n: i32) -> i32 {
        if n != 3 {
            return n;
        }
        let lsb = u32::from(self.tbyte(bank, t));
        let msb = u32::from(self.tbyte(bank, t));
        let v = (msb << 7) + lsb;
        let sq = v.wrapping_mul(v);
        let r = self.udiv(sq.wrapping_add(0x10_1FBF), 0x20_3F7F);
        self.set_song_volume(r as u16);
        1
    }

    /// The song's volume (0x04262B): at most 635; every voice's volume again, and at 0 each released at once.
    #[cold]
    pub(crate) fn set_song_volume(&mut self, v: u16) {
        self.s[SONG_VOL] = v.min(0x27B);
        for vi in 0..self.nv() {
            if self.v[vi][vo::MODE] == 0 {
                continue;
            }
            if v == 0 {
                let w = &mut self.v[vi];
                w[vo::MODE] = 3;
                w[vo::DECAY_LEFT] = 0;
                set_dbl(w, vo::ADSR + vo::E_TIMES, 1);
                w[vo::ADSR + vo::E_KINDS] = 3;
                set_dbl(w, vo::ADSR + vo::E_LEVELS, 0);
            }
            let (ch, vel) = (usize::from(self.v[vi][vo::CH] & 15), self.v[vi][vo::VEL]);
            let nv = self.note_volume(ch, i32::from(vel));
            let x = (mul32(i32::from(nv as u16), self.g.scale).cast_unsigned() >> 8) & 0xFFFF;
            set_dbl(&mut self.v[vi], vo::NOTE_VOL, x);
        }
    }

    /// SP-MIDI's maximum instantaneous polyphony message (0x0437FB): the channels by priority with their cumulative
    /// polyphony; a channel past the synthesiser's voices is muted, and so is every channel the message leaves out.
    #[cold]
    fn mip<B: Bank + ?Sized>(&mut self, bank: &B, t: usize, mut n: i32) -> i32 {
        if n & 1 == 0 || n < 3 {
            return n;
        }
        let pairs = (n / 2) as usize;
        let (mut used, mut chans, mut mips) = ([false; 16], [0u16; 16], [0u16; 16]);
        for k in 0..pairs {
            let c = self.tbyte(bank, t);
            n -= 1;
            if c > 15 || used[usize::from(c)] {
                return n;
            }
            used[usize::from(c)] = true;
            if k < 16 {
                chans[k] = c;
            }
            if n == 0 {
                return n;
            }
            let m = self.tbyte(bank, t);
            n -= 1;
            if k < 16 {
                mips[k] = m;
            }
            if k != 0 && k < 16 && m < mips[k - 1] {
                return n;
            }
        }
        let mut j = pairs.min(16);
        for c in 0..super::super::opaque(16) {
            let c = c & 0xF;
            if !used[c] && j < 16 {
                chans[j] = c as u16;
                mips[j] = if j > 0 { mips[j - 1] } else { 0 };
                j += 1;
            }
        }
        self.s[MIP_VAL..MIP_VAL + 16].copy_from_slice(&mips);
        self.s[MIP_CH..MIP_CH + 16].copy_from_slice(&chans);
        self.s[MIP] = 1;
        for i in 0..pairs.min(16) {
            let c = usize::from(self.s[MIP_CH + i]);
            if self.g.voices >= self.s[MIP_VAL + i] {
                self.unmute(c);
            } else {
                if i == 0 {
                    self.s[MIP_OVER] = 1;
                }
                self.mute(c);
            }
        }
        for i in pairs.min(16)..16 {
            let c = usize::from(self.s[MIP_CH + i]);
            self.mute(c);
        }
        n
    }

    /// SP-MIDI's tables cleared and its default priority, channel 10 first (0x04723D, 0x047248).
    #[cold]
    pub(super) fn mip_reset(&mut self) {
        let s = &mut self.s;
        s[MIP] = 0;
        s[MIP_VAL..MIP_VAL + 16].fill(0);
        s[MIP_CH..MIP_CH + 16].copy_from_slice(&[9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15]);
    }

    /// A channel muted for polyphony (0x04459B): its voices fade out over two slices (0x044530).
    #[cold]
    fn mute(&mut self, c: usize) {
        if c >= 16 {
            return;
        }
        set_bit(&mut self.s, CH_MUTE, c, true);
        for vi in 0..self.nv() {
            let w = &mut self.v[vi];
            if w[vo::MODE] != 0 && usize::from(w[vo::CH]) == c {
                w[vo::MODE] = 3;
                w[vo::DECAY_LEFT] = 2;
                w[vo::ADSR + vo::E_MODE] = 3;
                w[vo::ADSR + vo::E_STAGE] = 0;
                set_dbl(w, vo::ADSR + vo::E_LEVELS, 0);
                set_dbl(w, vo::ADSR + vo::E_TIMES, 1);
                w[vo::ADSR + vo::E_KINDS] = 3;
                w[vo::ENV] = 0;
            }
        }
    }

    #[cold]
    fn unmute(&mut self, c: usize) {
        if c < 16 {
            set_bit(&mut self.s, CH_MUTE, c, false);
        }
    }

    /// General MIDI 1 or 2 on (0x043714, 0x043785): every voice stopped at once, the channels reset, SP-MIDI's
    /// defaults (General MIDI 2 turns its mode on), every channel unmuted, program 0 and bank mode 0.
    #[cold]
    fn gm_on(&mut self, gm2: bool) {
        self.release_all(true);
        self.reset_channels(None, true);
        self.mip_reset();
        if gm2 {
            self.s[MIP] = 1;
        }
        for c in 0..super::super::opaque(16) {
            let c = c & 0xF;
            self.unmute(c);
            self.program(c, 0);
            self.controller(c, 0x63, 5);
            self.controller(c, 0x62, 0);
            self.controller(c, 6, 0);
        }
    }
}
