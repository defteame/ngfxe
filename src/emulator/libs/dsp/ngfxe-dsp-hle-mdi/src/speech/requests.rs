// SPDX-License-Identifier: MPL-2.0

//! The requests: a speech request answered, the server's service at a frame, the state's visit.

use super::*;

impl Speech {
    /// A request `m` (a whole ISI record) at `now`, the microphone heard to `now` first; its answer when the DSP
    /// answers at once.
    pub fn request<K: MicPort + ?Sized>(&mut self, m: &[u8], now: u64, mic: Option<&K>) -> Option<Answer> {
        if m.len() < isi::OFF_MSG_ID + 1 {
            return None;
        }
        self.hear(mic, now);
        let id = m[isi::OFF_MSG_ID];
        let p = &m[isi::OFF_MSG_ID + 1..];
        let plen = p.len();
        self.requests = self.requests.wrapping_add(1);
        self.last_msg = id;
        let peer = Peer::of(m);
        let word = |i: usize| {
            if plen >= i + 2 {
                u16::from_be_bytes([p[i], p[i + 1]])
            } else {
                0
            }
        };

        match id {
            // voice tags: the recogniser
            TRAIN => {
                // 0x839CFE: the recogniser's code loaded, its state cleared (0x435963)
                self.trains = self.trains.wrapping_add(1);
                self.train_open = true;
                self.stop_listening();
                self.decided = false;
                self.cause = 0;
                self.info_owed = false;
                self.prompt = false;
                self.answer(TRAIN_OK, peer, &[])
            }
            TRAIN_LISTEN => {
                // 0x839DCB: listening from now (0x7FE8 |= 0x401), E8/05 at once
                self.stop_listening();
                self.decided = false;
                self.cause = 0;
                self.listening = true;
                self.listen_from = now;
                self.answer(TRAIN_OK2, peer, &[])
            }
            MODEL_INFO => {
                if self.decided && !self.recognising {
                    self.info(peer)
                } else {
                    // 0x839EFA: answered when the recogniser decides
                    self.info_owed = true;
                    self.info_peer = peer;
                    None
                }
            }
            MODEL_GET => {
                // 0x839FFD: the piece the transaction id names; none past the model's end
                let n = model_bytes(self.states);
                let from = usize::from(peer.tid) * MODEL_CHUNK;
                if from >= n {
                    self.out_of_turn = self.out_of_turn.wrapping_add(1);
                    return None;
                }
                let k = (n - from).min(MODEL_CHUNK);
                let mut pl = [0u8; DATA_BYTES];
                pl[1] = if k == MODEL_CHUNK { MODEL_MORE } else { MODEL_LAST };
                pl[2..4].copy_from_slice(&be16(k as u32));
                pl[4..4 + k].copy_from_slice(&self.model[from..from + k]);
                self.answer(MODEL_DATA, peer, &pl[..4 + k])
            }
            LOAD_MODELS => {
                // 0x83A175: the models' sizes (their words' lengths); E8/0F once the DSP has them
                let n = usize::from(p.first().copied().unwrap_or(0)).min(MAX_MODELS);
                self.n_models = n as u8;
                self.model_lens = [0; MAX_MODELS];
                for i in 0..n {
                    let bytes = usize::from(word(2 + 4 * n + 2 * i));
                    self.model_lens[i] = length_of(bytes) as u16;
                }
                self.answer(LOADED, peer, &[])
            }
            RECOGNISE => {
                // 0x83A3AB: listening for a name (0x7FE8 |= 0x440), E8/12 at once
                self.stop_listening();
                self.decided = false;
                self.cause = 0;
                self.result_owed = false;
                self.listening = true;
                self.recognising = true;
                self.listen_from = now;
                self.answer(RECOGNISING, peer, &[])
            }
            RESULT => {
                // 0x83A4C1: answered when the recogniser has decided (0x7FE8 bit 9)
                if self.recognising && self.decided {
                    let r = self.result;
                    return self.answer(RESULT_OK, peer, &r);
                }
                self.result_owed = true;
                self.result_peer = peer;
                None
            }
            RECOGNISE_END => {
                // 0x83A5DE: stopped (0x7FE8 &= ~0x440), E8/18 at once
                self.recognising = false;
                self.result_owed = false;
                self.decided = false;
                self.stop_listening();
                self.answer(RECOGNISE_ENDED, peer, &[])
            }
            ABORT => {
                // 0x83A0D1: listening stops, E8/0D at once
                self.aborts = self.aborts.wrapping_add(1);
                self.train_open = false;
                self.stop_listening();
                self.decided = false;
                self.info_owed = false;
                self.prompt = false;
                self.recording = false;
                self.answer(ABORTED, peer, &[])
            }
            PROMPT => {
                // 0x83AEBD: E8/2D at once when the utterance has ended, else when it does
                if self.decided {
                    return self.answer(PROMPT_DONE, peer, &[]);
                }
                self.prompt = true;
                self.prompt_peer = peer;
                None
            }
            // the recorder
            RECORD => {
                // 0x83A61A: 5.9 kbit/s (5) or 12.2 (10), E8/1B [10] for any other; E8/1A at once
                self.frame_bytes = match word(2) {
                    5 => 16,
                    10 => 32,
                    _ => 0,
                };
                self.recording = false;
                if self.frame_bytes == 0 {
                    self.refused = self.refused.wrapping_add(1);
                    return self.answer(RECORD_FAIL, peer, &be16(u32::from(CAUSE_MODE)));
                }
                self.records = self.records.wrapping_add(1);
                self.answer(RECORD_OK, peer, &[])
            }
            RECORD_GO => {
                // 0x83A877: the frames go out, no answer
                if self.frame_bytes == 0 {
                    self.out_of_turn = self.out_of_turn.wrapping_add(1);
                    return None;
                }
                self.recording = true;
                self.rec_from = now;
                self.rec_sent = 0;
                self.rec_last = NONE;
                self.rec_peer = peer;
                None
            }
            RECORD_END => {
                // 0x83A887: stopped, E8/1F at once
                self.recording = false;
                self.frame_bytes = 0;
                self.answer(RECORD_ENDED, peer, &[])
            }
            // the player
            PLAY => {
                // 0x83A925: the eight AMR modes (3-10), E8/22 [10] for any other; E8/21 at once
                self.stop_playing();
                if !(3..=10).contains(&word(2)) {
                    self.refused = self.refused.wrapping_add(1);
                    return self.answer(PLAY_FAIL, peer, &be16(u32::from(CAUSE_MODE)));
                }
                self.plays = self.plays.wrapping_add(1);
                self.answer(PLAY_OK, peer, &[])
            }
            PLAY_GO => {
                // 0x83AAF0: the decoder's overlays, then E8/24; the consumption from ~110 ms after it
                let at = now.wrapping_add(self.ms(PLAY_GO_MS));
                self.playing = true;
                self.play_next = at.wrapping_add(self.ms(PLAY_FIRST_MS));
                self.later(PLAY_MORE, peer, at, &[]);
                None
            }
            PLAY_DATA => {
                // 0x83AC4D: held; answered at once while fewer than three are held, else at a consumption
                let n = u32::from(word(2).min(8));
                self.play_in = self.play_in.wrapping_add(n);
                self.held = self.held.saturating_add(1);
                if self.held <= PLAY_HOLD {
                    return self.answer(PLAY_TAKEN, peer, &be16(1));
                }
                self.ack_owed = true;
                self.ack_peer = peer;
                None
            }
            PLAY_END => {
                // 0x83ADD2: stopped at once, what is held unplayed; E8/2B at once
                self.stop_playing();
                self.answer(PLAY_ENDED, peer, &[])
            }
            _ => {
                self.unknown = self.unknown.wrapping_add(1);
                None
            }
        }
    }

    /// An answer due at `now`, if any (one per call: the caller asks again until none), the microphone heard to `now`.
    pub fn service<K: MicPort + ?Sized>(&mut self, now: u64, mic: Option<&K>) -> Option<Answer> {
        self.hear(mic, now);
        // the recogniser has decided: an E8/14 waiting is answered
        if self.result_owed && self.recognising && self.decided {
            self.result_owed = false;
            let (peer, r) = (self.result_peer, self.result);
            return self.answer(RESULT_OK, peer, &r);
        }
        // the recogniser has decided: an E8/07 waiting is answered
        if self.info_owed && self.decided && !self.recognising {
            self.info_owed = false;
            let peer = self.info_peer;
            return self.info(peer);
        }
        // the earliest answer queued
        let mut best = PENDING;
        for i in 0..self.npend as usize {
            if self.pend[i].due <= now && (best == PENDING || self.pend[i].due < self.pend[best].due) {
                best = i;
            }
        }
        if best < PENDING {
            let a = self.pend[best];
            self.pend[best] = self.pend[self.npend as usize - 1];
            self.npend -= 1;
            return self.answer(a.msgid, a.peer, &a.pl[..usize::from(a.pln)]);
        }
        // the player's consumption: an E8/26 waiting is answered
        if let Some(a) = self.consume(now) {
            return Some(a);
        }
        // a recording: its groups of four frames; a word's ends with the recogniser's decision, then E8/2D
        if self.recording {
            if self.rec_last != NONE && self.rec_sent > self.rec_last {
                self.recording = false;
                if self.prompt {
                    self.prompt = false;
                    let peer = self.prompt_peer;
                    return self.answer(PROMPT_DONE, peer, &[]);
                }
                return None;
            }
            if now >= self.rec_due(self.rec_sent) {
                let mut pl = [0u8; DATA_BYTES];
                self.rec_chunk(&mut pl);
                self.rec_sent = self.rec_sent.wrapping_add(1);
                self.frames_out = self.frames_out.wrapping_add(SLOTS as u32);
                self.chunks = self.chunks.wrapping_add(1);
                let peer = self.rec_peer;
                return self.answer(RECORD_DATA, peer, &pl);
            }
        } else if self.prompt && self.decided {
            // a word decided with no recording running
            self.prompt = false;
            let peer = self.prompt_peer;
            return self.answer(PROMPT_DONE, peer, &[]);
        }
        None
    }

    /// Everything but the microphone port (wiring) and the clock (a fact). On load, more than 6 answers pending or one
    /// longer than its 4 bytes, a model's states past 25, or a recording's mode not 0, 16 or 32 are refused.
    pub fn visit_state(&mut self, v: &mut dyn Visitor) {
        v.field("s->machine_hz");
        v.fact(self.machine_hz, "the machine clock");
        v.field("s->frame_bytes");
        v.u8(&mut self.frame_bytes);
        v.field("s->recording");
        v.bool(&mut self.recording);
        v.field("s->rec_from");
        v.u64(&mut self.rec_from);
        v.field("s->rec_sent");
        v.u32(&mut self.rec_sent);
        v.field("s->rec_last");
        v.u32(&mut self.rec_last);
        visit_peer(v, "s->rec_peer", &mut self.rec_peer);
        v.field("s->prompt");
        v.bool(&mut self.prompt);
        visit_peer(v, "s->prompt_peer", &mut self.prompt_peer);
        v.field("s->train_open");
        v.bool(&mut self.train_open);
        v.field("s->listening");
        v.bool(&mut self.listening);
        v.field("s->listen_from");
        v.u64(&mut self.listen_from);
        v.field("s->frames");
        v.u32(&mut self.frames);
        v.field("s->floor");
        v.u64(&mut self.floor);
        v.field("s->region");
        v.u32(&mut self.region);
        v.field("s->run");
        v.u32(&mut self.run);
        v.field("s->onset");
        v.u32(&mut self.onset);
        v.field("s->last");
        v.u32(&mut self.last);
        v.field("s->decided");
        v.bool(&mut self.decided);
        v.field("s->decision");
        v.u32(&mut self.decision);
        v.field("s->start");
        v.u32(&mut self.start);
        v.field("s->len");
        v.u32(&mut self.len);
        v.field("s->cause");
        v.u8(&mut self.cause);
        v.field("s->info_owed");
        v.bool(&mut self.info_owed);
        visit_peer(v, "s->info_peer", &mut self.info_peer);
        v.field("s->recognising");
        v.bool(&mut self.recognising);
        v.field("s->n_models");
        v.u8(&mut self.n_models);
        for m in &mut self.model_lens {
            v.field("s->model_lens[k]");
            v.u16(m);
        }
        v.field("s->result_owed");
        v.bool(&mut self.result_owed);
        visit_peer(v, "s->result_peer", &mut self.result_peer);
        v.field("s->result");
        v.bytes(&mut self.result);
        v.field("s->states");
        v.u32(&mut self.states);
        v.field("s->model");
        v.bytes(&mut self.model);
        v.field("s->loud_sum");
        v.u64(&mut self.loud_sum);
        v.field("s->playing");
        v.bool(&mut self.playing);
        v.field("s->play_next");
        v.u64(&mut self.play_next);
        v.field("s->held");
        v.u32(&mut self.held);
        v.field("s->ack_owed");
        v.bool(&mut self.ack_owed);
        visit_peer(v, "s->ack_peer", &mut self.ack_peer);
        for a in &mut self.pend {
            v.field("s->pend[k].msgid");
            v.u8(&mut a.msgid);
            visit_peer(v, "s->pend[k].peer", &mut a.peer);
            v.field("s->pend[k].due");
            v.u64(&mut a.due);
            v.field("s->pend[k].pln");
            v.u8(&mut a.pln);
            v.field("s->pend[k].pl");
            v.bytes(&mut a.pl);
        }
        v.field("s->npend");
        v.u32(&mut self.npend);
        for (name, c) in [
            ("s->requests", &mut self.requests),
            ("s->answers", &mut self.answers),
            ("s->records", &mut self.records),
            ("s->frames_out", &mut self.frames_out),
            ("s->chunks", &mut self.chunks),
            ("s->plays", &mut self.plays),
            ("s->play_in", &mut self.play_in),
            ("s->trains", &mut self.trains),
            ("s->train_oks", &mut self.train_oks),
            ("s->train_fails", &mut self.train_fails),
            ("s->aborts", &mut self.aborts),
            ("s->refused", &mut self.refused),
            ("s->out_of_turn", &mut self.out_of_turn),
            ("s->unknown", &mut self.unknown),
            ("s->dropped", &mut self.dropped),
        ] {
            v.field(name);
            v.u32(c);
        }
        v.field("s->last_msg");
        v.u8(&mut self.last_msg);
        // the microphone: wiring
        if v.loading() && v.ok() {
            let npend = self.npend as usize;
            let bad_pln = self
                .pend
                .iter()
                .take(npend.min(PENDING))
                .any(|a| usize::from(a.pln) > a.pl.len());
            if npend > PENDING
                || bad_pln
                || self.states > 25
                || !matches!(self.frame_bytes, 0 | 16 | 32)
                || usize::from(self.n_models) > MAX_MODELS
            {
                let why = alloc::format!(
                    "section {}: the speech server holds {} answers (at most {PENDING}), a model of {} states (at \
                     most 25), a recording's frames of {} bytes, {} stored models (at most {MAX_MODELS}), or an answer \
                     longer than 4 bytes",
                    v.section(),
                    self.npend,
                    self.states,
                    self.frame_bytes,
                    self.n_models
                );
                v.fail(ResultCode::ErrFormat, why);
            }
        }
    }
}
