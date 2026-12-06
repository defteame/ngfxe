// SPDX-License-Identifier: MPL-2.0

//! The channels: the volumes, the pedal, the controllers, the wheel and data entry, the notes and voices released, a
//! program and its bank, the bend, a note on and off.

use super::*;

impl Synth {
    /// A channel's volume (0x04397B): `(volume · expression + 63) / 127`, each at most 127.
    #[cold]
    fn chan_volume(&mut self, ch: usize) -> i32 {
        let ch = ch & 0xF;
        let v = u32::from(self.s[VOLUME + ch].min(127));
        let e = u32::from(self.s[EXPRESSION + ch].min(127));
        (self.udiv(v * e + 63, 127) & 0x7F).cast_signed()
    }

    /// A note's volume on a channel (0x0422E5): scaled by the channel's and the song's volumes.
    #[cold]
    pub(crate) fn note_volume(&mut self, ch: usize, v: i32) -> i32 {
        let ch = ch & 0xF;
        let cv = self.chan_volume(ch);
        let v1 = self.udiv(mul32(v, cv).cast_unsigned(), 127);
        let sv = s16(self.s[SONG_VOL]);
        self.udiv(mul32(v1.cast_signed(), sv).cast_unsigned(), 127)
            .cast_signed()
    }

    /// Every voice of the channel takes its volume again (0x042324).
    #[cold]
    fn update_volumes(&mut self, ch: usize) {
        let ch = ch & 0xF;
        for vi in 0..self.nv() {
            let (mode, vch, vel) = (self.v[vi][vo::MODE], self.v[vi][vo::CH], self.v[vi][vo::VEL]);
            if mode == 0 || usize::from(vch) != ch {
                continue;
            }
            let nv = self.note_volume(ch, i32::from(vel));
            let x = mul32(nv, self.g.scale).cast_unsigned() >> 8;
            set_dbl(&mut self.v[vi], vo::NOTE_VOL, x);
        }
    }

    /// The sustain pedal (0x042388): down marks the channel's voices held from their start; up releases those it
    /// held past their note's end.
    #[cold]
    fn pedal(&mut self, ch: usize, value: u16) {
        let ch = ch & 0xF;
        for vi in 0..self.nv() {
            let w = &mut self.v[vi];
            if w[vo::MODE] == 0 || w[vo::SONG] == 0 || usize::from(w[vo::CH]) != ch {
                continue;
            }
            if value >= 0x40 {
                if w[vo::PEDAL] >> 12 != 2 {
                    w[vo::PEDAL] = (w[vo::PEDAL] & 0x1FFF) | 0x1000;
                }
            } else {
                if w[vo::PEDAL] >> 12 == 2 {
                    w[vo::MODE] = 3;
                }
                w[vo::PEDAL] &= 0x0FFF;
            }
        }
    }

    /// A controller (0x042DA4).
    #[cold]
    pub(crate) fn controller(&mut self, ch: usize, c: u16, v: u16) {
        let ch = ch & 0xF;
        let mip = self.s[MIP] == 1;
        match c {
            0 => {
                if mip {
                    self.s[BANK_MSB + ch] = v;
                } else {
                    let b = if v <= 3 { v } else { 0 };
                    self.s[BANK_LSB + ch] = b;
                    self.s[BANK + ch] = b;
                }
            }
            0x20 => {
                let max = if mip { 6 } else { 3 };
                self.s[BANK_LSB + ch] = if v <= max { v } else { 0 };
            }
            _ => {}
        }
        match c {
            0x63 => {
                self.s[NRPN_MSB + ch] = v;
                self.s[RPN_MODE + ch] = 1;
            }
            0x62 => {
                self.s[NRPN_LSB + ch] = v;
                self.s[RPN_MODE + ch] = 1;
            }
            0x65 => {
                self.s[RPN_MSB + ch] = v;
                self.s[RPN_MODE + ch] = 2;
            }
            0x64 => {
                self.s[RPN_LSB + ch] = v;
                self.s[RPN_MODE + ch] = 2;
            }
            0x0B => {
                self.s[EXPRESSION + ch] = v;
                self.update_volumes(ch);
            }
            7 => {
                self.s[VOLUME + ch] = v;
                self.update_volumes(ch);
            }
            6 => self.data_entry(ch, v),
            1 => {
                self.s[MODW + ch] = v;
                self.wheel(ch, v);
            }
            0x40 => {
                self.s[SUSTAIN + ch] = u16::from(v > 0x3F);
                self.pedal(ch, v);
            }
            0x79 => self.reset_controllers(ch),
            0x78 => self.release_voices(Some(ch), false),
            0x7B => self.notes_off(ch),
            0x7D => self.release_voices(None, false),
            _ => {}
        }
    }

    /// The modulation wheel to the channel's voices (0x04241C).
    #[cold]
    fn wheel(&mut self, ch: usize, v: u16) {
        let ch = ch & 0xF;
        for vi in 0..self.nv() {
            let w = &mut self.v[vi];
            if w[vo::MODE] != 0 && w[vo::SONG] != 0 && usize::from(w[vo::CH]) == ch {
                w[vo::MODW] = v;
            }
        }
    }

    /// Data entry (0x042CAB): the bend's range for registered parameter 0; the bank mode for Beatnik's
    /// non-registered parameter 5/0.
    #[cold]
    fn data_entry(&mut self, ch: usize, v: u16) {
        let ch = ch & 0xF;
        let s = &mut self.s;
        match s[RPN_MODE + ch] {
            1 => {
                let num = (u32::from(s[NRPN_MSB + ch]) << 7).wrapping_add(u32::from(s[NRPN_LSB + ch])) & 0xFFFF;
                if num == 0x280 && v <= 3 {
                    s[BANK_MODE + ch] = v;
                    match v {
                        0 => {
                            if ch == DRUMS {
                                s[BANK_MSB + DRUMS] = 0x78;
                            } else {
                                s[BANK_MSB + ch] = 0x79;
                            }
                        }
                        3 => s[BANK_MSB + ch] = 0x79,
                        _ => s[BANK_MSB + ch] = 0x78,
                    }
                    if s[INIT_PROG + ch] == 0xFFFF {
                        s[INIT_PROG + ch] = 0;
                        s[INIT_BANK + ch] = 0;
                    }
                }
                s[NRPN_LSB + ch] = 0xFFFF;
                s[NRPN_MSB + ch] = 0xFFFF;
            }
            2 => {
                let num = (u32::from(s[RPN_MSB + ch]) << 7).wrapping_add(u32::from(s[RPN_LSB + ch])) & 0xFFFF;
                if num == 0 {
                    s[BEND_RANGE + ch] = v;
                }
                s[RPN_LSB + ch] = 0xFFFF;
                s[RPN_MSB + ch] = 0xFFFF;
            }
            _ => return,
        }
        s[RPN_MODE + ch] = 0;
    }

    /// Reset all controllers (0x0439BC).
    #[cold]
    fn reset_controllers(&mut self, ch: usize) {
        let ch = ch & 0xF;
        self.s[MODW + ch] = 0;
        self.wheel(ch, 0);
        self.s[EXPRESSION + ch] = 127;
        self.update_volumes(ch);
        self.s[SUSTAIN + ch] = 0;
        self.pedal(ch, 0);
        self.s[RPN_MODE + ch] = 0;
        self.s[RPN_LSB + ch] = 0xFFFF;
        self.s[RPN_MSB + ch] = 0xFFFF;
        self.bend(ch, 0, 0x40);
    }

    /// All notes off (0x043A0D): the channel's voices released unless the pedal holds them.
    #[cold]
    fn notes_off(&mut self, ch: usize) {
        let ch = ch & 0xF;
        for vi in 0..self.nv() {
            let w = &mut self.v[vi];
            if w[vo::SONG] != 0 && usize::from(w[vo::CH]) == ch && w[vo::MODE] != 0 && w[vo::PEDAL] & 0xF000 == 0 {
                w[vo::MODE] = 3;
            }
        }
        if usize::from(self.g.watch & 0xFF) == ch {
            self.g.watch_state &= 0x100;
        }
    }

    /// The channel's voices (or every channel's) released, the pedal notwithstanding (0x0462C4, soft): all sound off
    /// and omni on.
    #[cold]
    fn release_voices(&mut self, ch: Option<usize>, hard: bool) {
        for vi in 0..self.nv() {
            let (mode, vch) = (self.v[vi][vo::MODE], self.v[vi][vo::CH]);
            if mode == 0 || ch.is_some_and(|c| usize::from(vch) != c) {
                continue;
            }
            self.v[vi][vo::MODE] = 3;
            if hard {
                self.v[vi][vo::MODE] = 0;
                self.voice_done(vi);
                let w = &mut self.v[vi];
                w[vo::DECAY_LEFT] = 0;
                w[vo::ADSR + vo::E_STAGE] = 0;
                set_dbl(w, vo::ADSR + vo::E_LEVELS, 0);
                set_dbl(w, vo::ADSR + vo::E_TIMES, 1);
                w[vo::ADSR + vo::E_KINDS] = 3;
                w[vo::ENV] = 0;
            }
        }
        let watched = usize::from(self.g.watch & 0xFF);
        if ch.is_none_or(|c| c == watched) {
            self.g.watch_state &= 0x100;
            if self.g.watch & 0x10 == 0
                && let Some(x) = self.s.get_mut(SUSTAIN + watched)
            {
                *x = 0;
            }
        }
    }

    /// Every voice of the song released (`hard`: stopped at once) (0x04638F, 0x0463B2).
    pub(crate) fn release_all(&mut self, hard: bool) {
        self.release_voices(None, hard);
    }

    /// The tracks stopped (0x044443): each track's status and pointer cleared; `unregister` forgets the song.
    #[cold]
    pub(crate) fn song_stop_tracks(&mut self, unregister: bool) {
        self.release_all(false);
        if unregister {
            self.g.song = false;
        }
        for t in 0..0x41 {
            self.s[STATUS + t] = 0;
            self.s[PTR + t] = 0;
        }
    }

    /// A program change (0x042783): the light and vibra channel (programs 124–125 on bank 121/6 in SP-MIDI mode),
    /// General MIDI 2's bank modes, SP-MIDI's bank LSB, the drum channel's program.
    #[cold]
    pub(super) fn program(&mut self, ch: usize, mut p: u16) {
        let ch = ch & 0xF;
        let mip = self.s[MIP] == 1;
        if mip && self.s[BANK_MSB + ch] == 0x79 && self.s[BANK_LSB + ch] == 6 && (p == 0x7C || p == 0x7D) {
            if self.g.watch & 0x10 != 0 {
                self.g.watch = ch as u16;
            }
            self.s[BANK_LSB + ch] = 0;
            return;
        }
        if usize::from(self.g.watch & 0xFF) == ch {
            self.g.watch = 0x10;
            self.g.watch_state &= 0x100;
        }
        if self.s[FLAGS] & 0x4000 == 0 {
            self.s[BANK_LSB + ch] = 0;
            return;
        }
        let msb = self.s[BANK_MSB + ch];
        let mode = self.s[BANK_MODE + ch];
        if msb == 0x78 {
            if ch == DRUMS {
                if !matches!(self.s[BANK_MODE + DRUMS], 0 | 2) {
                    self.nrpn_bank(DRUMS, 2);
                }
            } else if mode != 2 {
                self.nrpn_bank(ch, 2);
            }
        } else if msb == 0x79 {
            if ch == DRUMS {
                if self.s[BANK_MODE + DRUMS] != 3 {
                    self.nrpn_bank(DRUMS, 3);
                }
            } else if !matches!(mode, 0 | 3) {
                self.nrpn_bank(ch, 3);
            }
        }
        if mip {
            let lsb = s16(self.s[BANK_LSB + ch]);
            if lsb >= 0 {
                if lsb <= 4 {
                    self.s[BANK + ch] = 0;
                } else if lsb == 5 {
                    self.s[BANK + ch] = 1;
                } else if lsb == 6 {
                    self.s[BANK + ch] = 2;
                }
            }
        }
        if ch == DRUMS && s16(self.s[DRUM_PROG]) > 0 {
            p = self.s[DRUM_PROG];
        }
        self.s[PROGRAM + ch] = p;
        self.s[BANK_LSB + ch] = 0;
    }

    /// Beatnik's non-registered parameter 5/0 through the controllers (0x042DA4 × 3).
    #[cold]
    fn nrpn_bank(&mut self, ch: usize, v: u16) {
        let ch = ch & 0xF;
        self.controller(ch, 0x63, 5);
        self.controller(ch, 0x62, 0);
        self.controller(ch, 6, v);
    }

    /// A pitch bend (0x042C68, 0x04246A): 1/256 semitone over the channel's range, to the channel and its voices; the
    /// drum channel bends only when the song fixes its program.
    #[cold]
    pub(super) fn bend(&mut self, ch: usize, lsb: u16, msb: u16) {
        let ch = ch & 0xF;
        if s16(self.s[DRUM_PROG]) < 0 && ch == DRUMS {
            return;
        }
        let raw = ((u32::from(msb) << 7).wrapping_add(u32::from(lsb)) & 0xFFFF).cast_signed() - 0x2000;
        let range = ((u32::from(self.s[BEND_RANGE + ch]) << 8) & 0xFFFF).cast_signed();
        let p = mul32(raw, range);
        let bias = ((p >> 12).cast_unsigned() >> 19).cast_signed();
        let b = p.wrapping_add(bias) >> 13;
        self.s[BEND + ch] = b as u16;
        for vi in 0..self.nv() {
            let w = &mut self.v[vi];
            if w[vo::MODE] != 0 && w[vo::SONG] != 0 && usize::from(w[vo::CH]) == ch {
                w[vo::BEND] = b as u16;
            }
        }
    }

    /// Whether a note of the channel and track is muted (0x042705): channel mute and solo, track mute and solo.
    #[cold]
    fn muted(&self, ch: usize, t: usize) -> bool {
        let ch = ch & 0xF;
        let s = &self.s;
        let mut ch_ok = !bit(s, CH_MUTE, ch);
        if s[CH_SOLO] != 0 || s[CH_SOLO + 1] != 0 {
            ch_ok = ch_ok && bit(s, CH_SOLO, ch);
        }
        let tr_ok = if t >= TRACKS {
            true
        } else {
            let mut ok = !bit(s, TRACK_MUTE, t);
            if (0..6).any(|k| s[TRACK_SOLO + k] != 0) {
                ok = ok && bit(s, TRACK_SOLO, t);
            }
            ok
        };
        !(ch_ok && tr_ok)
    }

    /// The instrument a note plays (0x0429DA, 0x04296B): its program or, on a percussion bank, its key, with the
    /// bank's offset.
    #[cold]
    fn instrument_id(&self, ch: usize, note: u16) -> u16 {
        let ch = ch & 0xF;
        let s = &self.s;
        let prog = s[PROGRAM + ch];
        if s16(s[DRUM_PROG]) >= 0 {
            return prog;
        }
        let bank = s[BANK + ch];
        let (base, drum) = match s[BANK_MODE + ch] {
            0 => {
                if ch == DRUMS {
                    (note, true)
                } else {
                    (prog, false)
                }
            }
            1 => (prog, true),
            3 => (prog, false),
            2 => (note, true),
            _ => return 0,
        };
        let b2 = if drum { (bank << 1).wrapping_add(1) } else { bank << 1 };
        if s16(b2) < 6 { base.wrapping_add(b2 << 7) } else { base }
    }

    /// A note on (0x042A73).
    #[cold]
    pub(super) fn note_on<B: Bank + ?Sized>(&mut self, bank: &B, ch: usize, t: usize, note: u16, vel: u16) {
        let ch = ch & 0xF;
        if self.muted(ch, t) {
            return;
        }
        let mut note = note;
        if bit(&self.s, MELODIC, ch) {
            note = note.wrapping_add(self.s[TRANSPOSE]);
        }
        let iid = self.instrument_id(ch, note);
        if self.s[MIP] == 1 {
            let drums = self.s[BANK_MODE + ch] == 2 || (ch == DRUMS && self.s[BANK_MODE + DRUMS] == 0);
            if drums
                && self.s[BANK + ch] == 0
                && let Some((a, b)) = exclusive(note)
            {
                for vi in 0..self.nv() {
                    let w = &mut self.v[vi];
                    if usize::from(w[vo::CH]) == ch
                        && w[vo::MODE] != 0
                        && (w[vo::KEY] == a || (b != 0 && w[vo::KEY] == b))
                    {
                        set_dbl(w, vo::STAMP, 0);
                        w[vo::MODE] = 0;
                    }
                }
            }
        }
        self.start_note(bank, ch, t as u16, note, vel, iid);
    }

    /// A note off's entry (0x042A3E): muted notes ignored, the transpose applied.
    #[cold]
    pub(super) fn note_off_entry(&mut self, ch: usize, t: usize, note: u16) {
        let ch = ch & 0xF;
        if self.muted(ch, t) {
            return;
        }
        let mut note = note;
        if bit(&self.s, MELODIC, ch) {
            note = note.wrapping_add(self.s[TRANSPOSE]);
        }
        self.note_off(ch, note);
    }

    /// A note off (0x046233): the newest voice of the key released, or marked for the pedal.
    #[cold]
    fn note_off(&mut self, ch: usize, note: u16) {
        let ch = ch & 0xF;
        let mut best: Option<usize> = None;
        let mut bs = 0u32;
        for vi in 0..self.nv() {
            let w = &self.v[vi];
            if w[vo::MODE] == 0 || usize::from(w[vo::CH]) != ch {
                continue;
            }
            let d = w[vo::KEY]
                .wrapping_sub(w[vo::TRANSPOSE])
                .wrapping_sub(note)
                .wrapping_add(self.s[TRANSPOSE]);
            if d != 0 {
                continue;
            }
            let st = udbl(w, vo::STAMP);
            if st >= bs {
                bs = st;
                best = Some(vi);
            }
        }
        let Some(vi) = best else { return };
        let held = self.s[SUSTAIN + ch] != 0;
        let w = &mut self.v[vi];
        if held {
            w[vo::PEDAL] = (w[vo::PEDAL] & 0x0FFF) | 0x2000;
        } else {
            set_dbl(w, vo::STAMP, 0);
            w[vo::MODE] = 3;
            let d = s16(w[vo::DECAY_LEFT]);
            if !(0..=500).contains(&d) {
                w[vo::DECAY_LEFT] = 1;
            }
        }
    }
}
