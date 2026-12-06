// SPDX-License-Identifier: MPL-2.0

//! **The DSP's other servers**: PhoNet's liveness probe, the time server's sleep-clock calibration, the audio
//! server (tones, its set-up and profile), the MIDI player over the synthesiser ([`Midi`]) and the speech server
//! ([`Speech`]) — their requests taken, their answers and reports posted.

use super::*;

impl HleDsp {
    /// `PN_ALIVE_REQ`: the MCU's liveness probe — PhoNet's own answer, objects swapped.
    pub(super) fn on_alive(&mut self, m: &[u8], now: u64) {
        let due = now.wrapping_add(PROBE_REPLY_MS.wrapping_mul(self.ticks_per_ms));
        self.post_at(
            due,
            res::PN_ALIVE,
            m[isi::OFF_SEND_OBJ],
            m[isi::OFF_RECV_OBJ],
            m[isi::OFF_TID],
            msg::alive::RESP,
            &[],
        );
        self.probes = self.probes.wrapping_add(1);
    }

    /// An answer to another server's request: to its device and object, with its tid.
    fn post_answer(&mut self, due: u64, req: &[u8], msgid: u8, payload: &[u8]) {
        self.post_dev_at(due, req[isi::OFF_RESOURCE], Peer::of(req), msgid, payload);
    }

    /// `F2/03`: the system clock counted over 2^16 sleep clocks, answered when the count ends (never, without a sleep
    /// clock).
    pub(super) fn on_calibrate(&mut self, m: &[u8], now: u64) {
        let (num, den) = (self.sleep.sc_ticks_num, self.sleep.sc_ticks_den);
        if num == 0 || den == 0 {
            self.cals_stalled = self.cals_stalled.wrapping_add(1);
            return;
        }
        let span = CAL_PERIODS.wrapping_mul(num).wrapping_add(u64::from(den) - 1) / u64::from(den);
        let v = span.wrapping_mul(SYSCLK_HZ).wrapping_add(self.machine_hz / 2) / self.machine_hz;
        let pl = [0x00, (v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8];
        self.post_answer(now.wrapping_add(span), m, msg::ctrl::CAL_RESP, &pl);
        self.cal_value = v as u32;
        self.cals = self.cals.wrapping_add(1);
    }

    /// Voices 0 and 1 of the DSP's source fall silent at `now`.
    pub(super) fn tone_stop<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, now: u64) {
        if !self.voices_wired || !self.tone_on {
            return;
        }
        let src = self.audio_src.cast_unsigned(); // the port is lent only with the sources taken (>= 0)
        if let Some(v) = self.voices(p) {
            v.off(src, 0, now);
            v.off(src, 1, now);
        }
        self.tone_on = false;
    }

    /// `F3/00`, a tone: bit 0 of byte 1 starts it (0xE1) or ends it (0xE0); four frequencies in quarter-hertz, the
    /// level taken as each component's Q15 peak **\[S\]**, a sine **\[S\]**.
    pub(super) fn on_tone<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let p0 = isi::OFF_MSG_ID + 1;
        let plen = m.len().saturating_sub(p0);
        if plen < 4 + 2 * TONE_FREQS {
            self.unhandled = self.unhandled.wrapping_add(1);
            return;
        }
        let t = &m[p0..];
        self.tone_stop(p, now);
        if t[1] & TONE_ON == 0 {
            self.tone_offs = self.tone_offs.wrapping_add(1);
            return;
        }
        self.tones = self.tones.wrapping_add(1);
        if !self.voices_wired {
            return;
        }
        let level = u16::from(t[2]) << 8 | u16::from(t[3]);
        // the DSP's level at the mixer's input when its image is known: the record's times the start-up beep's measured
        // ratio, and half while the synthesiser plays (v4 halves the sum)
        let level = if self.audio_server.known(p.mcu_peek) {
            let l = (u32::from(level) * TONE_GAIN_Q15) >> 15;
            (if self.midi.playing { l >> 1 } else { l }) as u16
        } else {
            level
        };
        let src = self.audio_src.cast_unsigned(); // the port is lent only with the sources taken (>= 0)
        for v in 0..TONE_FREQS / 2 {
            let f = &t[4 + 4 * v..];
            let tone = Tone {
                freq_mhz: [
                    (u32::from(f[0]) << 8 | u32::from(f[1])) * 250, // quarter-Hz -> mHz
                    (u32::from(f[2]) << 8 | u32::from(f[3])) * 250,
                ],
                level,
                wave: wave::SINE,
                duty: 0,
            };
            if tone.freq_mhz == [0, 0] {
                continue;
            }
            if let Some(x) = self.voices(p) {
                x.tone(src, v as u32, now, &tone);
            }
            self.tone_on = true;
        }
    }

    /// `F3/01`, the audio server's set-up (`0x426273` on 04.08): the DSP answers it with `F3/02` — its id + 1, no
    /// payload, to the request's objects and transaction — which the MCU's audio server takes and drops unread
    /// (`0x0136C722`) \[C: LLE mode on the six builds, one for one\], at its take \[S: the DSP's take comes 0.2–0.7 ms
    /// after the MCU's write\]; then the set-up itself ([`AudioServer::setup`]: the audio mode, its settings and stage 1's
    /// table).
    pub(super) fn on_audio_setup<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        self.audio_setups = self.audio_setups.wrapping_add(1);
        self.post_answer(now, m, msg::audio::SETUP_ANSWER, &[]);
        self.audio_server
            .setup(p.mcu_peek, m.get(isi::OFF_MSG_ID + 1..).unwrap_or(&[]));
    }

    /// `F3/13`, the audio server's profile (`0x426496` on 04.08): its first word, heard while the synthesiser is open
    /// ([`AudioServer::profile`]); no answer \[C\].
    pub(super) fn on_audio_profile<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8]) {
        self.audio_setups = self.audio_setups.wrapping_add(1);
        let p0 = isi::OFF_MSG_ID + 1;
        let v = m.get(p0..p0 + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
        self.audio_server.profile(p.mcu_peek, v);
    }

    /// The MIDI player's answers: its request's id + 1 ([`msg::midi::answer`]), `[status][id]` and, for a request
    /// naming a song, its handle.
    fn midi_answer(&mut self, m: &[u8], now: u64, status: u8, handle: bool) {
        let mut pl = [status, m[isi::OFF_MSG_ID], 0x00, 0x00];
        let mut pn = 2;
        if handle && m.len() >= isi::OFF_MSG_ID + 3 {
            pl[2] = m[isi::OFF_MSG_ID + 1];
            pl[3] = m[isi::OFF_MSG_ID + 2];
            pn = 4;
        }
        let due = now.wrapping_add(PROBE_REPLY_MS.wrapping_mul(self.ticks_per_ms));
        self.post_answer(due, m, msg::midi::answer(m[isi::OFF_MSG_ID]), &pl[..pn]);
    }

    /// The synthesiser closed under a song: nothing more rendered or reported; what it rendered plays out (its ring,
    /// one slice) unless the DSP itself stops (`hard`: its reset or the power), which silences its source.
    pub(super) fn midi_stop<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, now: u64, hard: bool) {
        let was = self.midi.playing;
        self.midi.close();
        if hard && was && self.voices_wired {
            let src = self.midi_src.cast_unsigned();
            if let Some(v) = p.voices.as_deref_mut() {
                v.silence(src, now);
            }
        }
    }

    /// Renders the synthesiser's slices due by `now` and posts what they report.
    pub(super) fn midi_service<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, now: u64) {
        if !self.midi.playing {
            return;
        }
        let src = self.midi_src.cast_unsigned();
        let v = if self.voices_wired {
            p.voices.as_deref_mut()
        } else {
            None
        };
        let mut evs = alloc::vec::Vec::new();
        let tone = self.tone_on;
        self.midi.service(
            p.mcu_peek,
            v,
            src,
            now,
            &mut |e| evs.push(e),
            &mut self.audio_server,
            tone,
        );
        for e in evs {
            match e {
                midi::Event::Ended(at, pl) => self.midi_ended(at, &pl),
                midi::Event::Light(at, pl) => self.midi_report(at, msg::midi::LIGHT, &pl),
                midi::Event::Polyphony(at, pl) => self.midi_report(at, msg::midi::POLYPHONY, &pl),
            }
        }
    }

    /// A report of the synthesiser to the objects of the play request, due at `due`.
    fn midi_report(&mut self, due: u64, id: u8, pl: &[u8]) {
        let (robj, sobj) = (self.midi_robj, self.midi_sobj);
        self.post_at(due, res::DSP_MIDI, robj, sobj, 0x00, id, pl);
    }

    /// `E9/00 [rate][voices][mix level]`: the synthesiser opened (the three words are 0x043C07's arguments \[C\]).
    pub(super) fn on_midi_open<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let p0 = isi::OFF_MSG_ID + 1;
        let word = |k: usize| {
            m.get(p0 + 2 * k..p0 + 2 * k + 2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
        };
        let rate = word(0).unwrap_or(3);
        let voices = word(1).map_or(midi::VOICES, |w| w.min(255) as u8);
        let mix = word(2).unwrap_or(u16::from(voices));
        self.midi_stop(p, now, false);
        self.midi = Midi::open(rate, voices, mix, self.machine_hz);
        self.audio_server.open(p.mcu_peek);
        self.midi_answer(m, now, 0x00, false);
        self.midi_opens = self.midi_opens.wrapping_add(1);
    }

    /// `E9/04 [handle][u32]`: the song in the shared bank.
    pub(super) fn on_midi_load<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let p0 = isi::OFF_MSG_ID + 1;
        let mut ok = false;
        if m.len() >= p0 + 6 {
            self.midi_handle = u16::from(m[p0]) << 8 | u16::from(m[p0 + 1]);
            let desc = u32::from_be_bytes([m[p0 + 2], m[p0 + 3], m[p0 + 4], m[p0 + 5]]);
            self.midi_stop(p, now, false);
            ok = self.midi.load(p.mcu_peek, desc);
            if ok {
                self.audio_server.load(p.mcu_peek);
            }
        }
        self.midi_answer(m, now, if ok { 0x00 } else { 0x01 }, true);
        self.midi_loads = self.midi_loads.wrapping_add(1);
    }

    /// `E9/06 [handle]`: play the loaded song, its first slice at the answer (the file is walked at the play,
    /// 0x046637).
    pub(super) fn on_midi_play<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        self.midi_robj = m[isi::OFF_SEND_OBJ];
        self.midi_sobj = m[isi::OFF_RECV_OBJ];
        let _ = self.midi.play(
            p.mcu_peek,
            now.wrapping_add(PROBE_REPLY_MS.wrapping_mul(self.ticks_per_ms)),
        );
        self.midi_answer(m, now, 0x00, true);
        self.midi_plays = self.midi_plays.wrapping_add(1);
    }

    /// `E9/14 [handle][u32 checksum]`: the song has ended, to the objects of its play request, due at `due`, counted;
    /// the checksum is of what the synthesiser rendered (the DSP's phase 13, 0x046D28) \[C\].
    fn midi_ended(&mut self, due: u64, pl: &[u8]) {
        let (robj, sobj) = (self.midi_robj, self.midi_sobj);
        self.post_at(due, res::DSP_MIDI, robj, sobj, 0x00, msg::midi::ENDED, pl);
        self.midi_ends = self.midi_ends.wrapping_add(1);
    }

    /// `E9/08 [handle]`: stop, answered `E9/09`. A song that was playing has then ended, and the DSP reports it with
    /// `E9/14`, as at a song's own end: the player waits for that report before it closes the synthesiser (`E9/12`),
    /// and refuses every tune until then **\[C\]** — 04.08: each of its stops (`0x0138B00A`, `0x0138B122`,
    /// `0x0138B4DC`) leads to state 28, whose `E9/09` leads to state 32 unless the end came first (`0x0138B578`); state
    /// 32 takes `E9/14` alone (`0x0138B5F4`) and goes on to the close (`0x0138B708`). Reporting the end is a golden
    /// move; here it comes at the answer's tick, after it ([`Midi::stop`] has the DSP's timing; the firmware takes
    /// either order: an end ahead of the answer sets the flag state 28 reads, `0x0138B78C`).
    pub(super) fn on_midi_stop<W: Wiring + ?Sized>(&mut self, _p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        self.midi
            .stop(now.wrapping_add(PROBE_REPLY_MS.wrapping_mul(self.ticks_per_ms)));
        self.midi_answer(m, now, 0x00, true);
        self.midi_stops = self.midi_stops.wrapping_add(1);
    }

    /// `E9/0A` pause and `E9/0C` resume (the handle), `E9/12` close (nothing; taken as closing **\[S\]**).
    pub(super) fn on_midi_other<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let id = m[isi::OFF_MSG_ID];
        let close = id == msg::midi::CLOSE;
        if close {
            self.midi_stop(p, now, false);
            self.audio_server.close();
        } else if id == msg::midi::PAUSE {
            self.midi.pause();
        } else if id == msg::midi::RESUME {
            self.midi.resume();
        }
        self.midi_answer(m, now, 0x00, !close);
        self.midi_other = self.midi_other.wrapping_add(1);
    }

    /// `E8`, the speech server: the module answers and this posts. What the DSP's handler answers at once goes at the
    /// DSP's next look at the mailbox, its TDMA frame's (the DSP takes an MCU record at its frame interrupt's poll,
    /// 1.4–4.4 ms after the MCU wrote it, or at the mailbox's interrupt, 56–131 µs after \[C: measured in LLE mode,
    /// 04.08\]); the rest from [`HleDsp::speech_service`].
    pub(super) fn on_speech<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, m: &[u8], now: u64) {
        let mic = p.mic;
        if let Some(a) = self.speech.request(m, now, mic) {
            let at = if self.booted { self.frame_next.max(now) } else { now };
            self.post_speech(at, &a);
        }
    }

    /// One answer of the speech server, to its requester, at `due`.
    fn post_speech(&mut self, due: u64, a: &speech::Answer) {
        self.post_dev_at(due, res::DSP_SPEECH, a.peer, a.msgid, a.payload());
    }

    /// The speech server's answers due by `now`, every one (a group of frames and the word's end go out in the same
    /// tick, as the DSP posts them).
    pub(super) fn speech_service<W: Wiring + ?Sized>(&mut self, p: &mut DspPorts<'_, W>, now: u64) {
        let mic = p.mic;
        while let Some(a) = self.speech.service(now, mic) {
            self.post_speech(now, &a);
        }
    }
}
