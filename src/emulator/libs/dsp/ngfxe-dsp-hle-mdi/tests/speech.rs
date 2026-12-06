// SPDX-License-Identifier: MPL-2.0

//! The speech server (the DSP's code's answers, `ngfxe-dsp-hle-mdi::speech`) on the layer-1 bench (`support/`): the
//! recorder, the player, the voice tag and voice dialling, and the server's state carried.

mod support;

use ngfxe_dsp_hle_mdi::speech as server;
use ngfxe_mdi::msg::speech;
use support::{Bench, FnMic, HZ, MS, TPF};

/// 04.08's voice recognition and recording server, the requester of every E8.
const VRR_OBJ: u8 = 0x24;

fn be16(p: &[u8]) -> u32 {
    u32::from(p[0]) << 8 | u32::from(p[1])
}

/// A word for the microphone: 700 ms of a 400 Hz square wave at about -12 dBFS, 300 ms into the listening.
fn mic_word(k: u32) -> i16 {
    if (2400..8000).contains(&k) {
        if (k / 10) % 2 == 1 { 8000 } else { -8000 }
    } else {
        0
    }
}

/// A sound too short to be a word: 100 ms, 500 ms in.
fn mic_click(k: u32) -> i16 {
    if (4000..4800).contains(&k) {
        if (k / 10) % 2 == 1 { 8000 } else { -8000 }
    } else {
        0
    }
}

/// One too long: 2 s from 300 ms in.
fn mic_long(k: u32) -> i16 {
    if (2400..18_400).contains(&k) {
        if (k / 10) % 2 == 1 { 8000 } else { -8000 }
    } else {
        0
    }
}

/// The answer the DSP's handler gives at once, at its next look at the mailbox — its TDMA frame's: within a frame of
/// the request, never in the tick that took it.
fn at_once(b: &mut Bench, msgid: u8) -> Vec<u8> {
    let sent = b.now;
    assert!(
        b.mcu_read().is_none(),
        "E8/{msgid:02X}: not before the DSP's next look at the mailbox"
    );
    let m = b.mcu_wait(0xE8, msgid, 1).expect("an answer at the DSP's next frame");
    assert_eq!((m[3], m[9]), (0xE8, msgid), "E8/{msgid:02X} at once");
    assert!(
        b.now > sent && b.now <= sent + TPF,
        "E8/{msgid:02X} within a frame: {}",
        b.now - sent
    );
    m
}

/// An acknowledgement as the DSP's handlers post it: the ISI length 4, no payload.
fn no_payload(m: &[u8]) {
    assert_eq!(m.len(), 10, "E8/{:02X}: no payload", m[9]);
    assert_eq!(be16(&m[4..]), 4, "E8/{:02X}'s ISI length", m[9]);
}

/// The recorder as the DSP's code answers (`0x83A61A`): E8/19 → E8/1A at once (at the DSP's next frame), no payload;
/// after E8/1C the frames in fours, the first ~45 ms after it, each E8/1D numbered by the frames sent before it, 80 ms
/// apart; E8/1E → E8/1F at once; a mode the recorder does not take refused with E8/1B [u16 10], back to the requester's
/// device.
#[test]
fn speech_recorder_answers_as_the_dsps_code() {
    let mut b = Bench::fresh(None);
    b.boot();
    b.tid = 0x31; // every answer carries its request's
    b.mcu_send(0xE8, speech::RECORD, VRR_OBJ, &[0x00, 0x01, 0x00, 0x05]);
    let m = at_once(&mut b, speech::RECORD_OK);
    no_payload(&m);
    assert!(m[6] == VRR_OBJ && m[7] == 0x01 && m[8] == 0x31 && m[1] == 0x00);

    b.tid = 0x32;
    b.mcu_send(0xE8, speech::RECORD_GO, VRR_OBJ, &[]);
    b.tid = 0x00;
    assert!(b.mcu_read().is_none(), "E8/1C has no answer");
    let go = b.now;
    let m = b.mcu_wait(0xE8, speech::RECORD_DATA, 40).unwrap();
    assert_eq!(m.len(), 10 + server::DATA_BYTES);
    assert_eq!(m[8], 0x32, "E8/1C's, the frames");
    // the first four frames ~45 ms after the MCU wrote E8/1C, within the frame the model is ticked in
    assert!(
        b.now >= go + 45 * MS && b.now < go + 45 * MS + 2 * TPF,
        "{}",
        b.now - go
    );
    assert_eq!(be16(&m[10..]), 0, "no frame sent before it");
    assert_eq!(be16(&m[12..]), 4, "four frames");
    for k in 0..4 {
        let slot = &m[14 + 36 * k..];
        assert_eq!(slot[0], 0x00);
        assert_eq!(slot[1], 0x14, "FT 2 (5.9), Q");
        assert_eq!(slot[2], 0x1D);
    }
    let t1 = b.now;
    let m = b.mcu_wait(0xE8, speech::RECORD_DATA, 40).unwrap();
    assert_eq!(be16(&m[10..]), 4, "the next, numbered by the frames sent before it");
    assert!(b.now >= t1 + 80 * MS - TPF && b.now <= t1 + 80 * MS + TPF);
    let m = b.mcu_wait(0xE8, speech::RECORD_DATA, 40).unwrap();
    assert_eq!(be16(&m[10..]), 8);
    b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
    no_payload(&at_once(&mut b, speech::RECORD_ENDED));
    b.run_frames(60);
    assert!(b.mcu_read().is_none(), "no more frames");

    // 12.2 kbit/s: a 32-byte frame, header 0x3C
    b.mcu_send(0xE8, speech::RECORD, VRR_OBJ, &[0x00, 0x01, 0x00, 0x0A]);
    no_payload(&at_once(&mut b, speech::RECORD_OK));
    b.mcu_send(0xE8, speech::RECORD_GO, VRR_OBJ, &[]);
    let m = b.mcu_wait(0xE8, speech::RECORD_DATA, 40).unwrap();
    assert_eq!(m.len(), 10 + server::DATA_BYTES);
    assert_eq!(m[15], 0x3C);
    b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
    no_payload(&at_once(&mut b, speech::RECORD_ENDED));

    b.sdev = 0x01; // an object above 0xFF: 0x124
    b.mcu_send(0xE8, speech::RECORD, VRR_OBJ, &[0x00, 0x01, 0x00, 0x07]);
    b.sdev = 0x00;
    let m = at_once(&mut b, speech::RECORD_FAIL);
    assert_eq!(m.len(), 12);
    assert_eq!(
        be16(&m[10..]),
        10,
        "the DSP's cause for a mode it does not record (0x83A6CB)"
    );
    assert!(m[1] == 0x01 && m[6] == VRR_OBJ, "back to 0x124");
    assert_eq!(b.dsp.speech.refused, 1);
    assert_eq!(b.dsp.unhandled, 0);
    b.roundtrip();
}

/// The player as the DSP's code answers (`0x83A925`, `0x83AC4D`): E8/20 → E8/21 at once; each E8/26 → E8/27 [u16 1]
/// at once while fewer than three are held, else when the player has consumed two — ~110 ms after E8/24, then every
/// 160 ms; E8/2A stops it at once (E8/2B), what is held unplayed; a mode it does not play refused with E8/22 [u16 10].
#[test]
fn speech_player_answers_as_the_dsps_code() {
    let mut b = Bench::fresh(None);
    b.boot();
    let mut data = [0u8; server::DATA_BYTES];
    data[0] = 0xFF;
    data[1] = 0xFF;
    data[3] = 0x04;
    b.mcu_send(0xE8, speech::PLAY, VRR_OBJ, &[0x00, 0x02, 0x00, 0x0A]);
    no_payload(&at_once(&mut b, speech::PLAY_OK));
    b.mcu_send(0xE8, speech::PLAY_DATA, VRR_OBJ, &data);
    let m = at_once(&mut b, speech::PLAY_TAKEN);
    assert_eq!(m.len(), 12);
    assert_eq!(be16(&m[10..]), 1, "E8/27 [u16 1]");
    b.mcu_send(0xE8, speech::PLAY_GO, VRR_OBJ, &[]);
    assert!(b.mcu_read().is_none(), "E8/24 after the player's code loads");
    let m = b.mcu_wait(0xE8, speech::PLAY_MORE, 3).unwrap();
    no_payload(&m);
    let playing = b.now;
    b.mcu_send(0xE8, speech::PLAY_DATA, VRR_OBJ, &data);
    at_once(&mut b, speech::PLAY_TAKEN);
    // a third held: its answer waits for the player's first consumption
    b.mcu_send(0xE8, speech::PLAY_DATA, VRR_OBJ, &data);
    assert!(b.mcu_read().is_none(), "three held: the answer waits");
    b.mcu_wait(0xE8, speech::PLAY_TAKEN, 40).unwrap();
    assert!(
        b.now >= playing + 110 * MS - TPF && b.now < playing + 110 * MS + TPF,
        "{}",
        b.now - playing
    );
    let t1 = b.now;
    b.mcu_send(0xE8, speech::PLAY_DATA, VRR_OBJ, &data);
    at_once(&mut b, speech::PLAY_TAKEN);
    b.mcu_send(0xE8, speech::PLAY_DATA, VRR_OBJ, &data);
    assert!(b.mcu_read().is_none());
    b.mcu_wait(0xE8, speech::PLAY_TAKEN, 60).unwrap();
    assert!(
        b.now >= t1 + 160 * MS - TPF && b.now < t1 + 160 * MS + TPF,
        "{}",
        b.now - t1
    );
    // no more: stopped at once, the held messages unplayed
    b.mcu_send(0xE8, speech::PLAY_END, VRR_OBJ, &[]);
    no_payload(&at_once(&mut b, speech::PLAY_ENDED));
    assert_eq!(b.dsp.speech.play_in, 20);
    b.mcu_send(0xE8, speech::PLAY, VRR_OBJ, &[0x00, 0x02, 0x00, 0x0B]);
    let m = at_once(&mut b, speech::PLAY_FAIL);
    assert_eq!(
        be16(&m[10..]),
        10,
        "the DSP's cause for a mode it does not play (0x83A9D8)"
    );
    b.roundtrip();
}

/// Starts a voice tag as VRR does: E8/01 → E8/02 at once; E8/04 → E8/05 at once (a listening, not a word heard); the
/// word's sound asked for (E8/2C, E8/19 [1][10] → E8/1A, E8/1C). The step E8/04 was sent at: the listening's start.
fn tag_listen(b: &mut Bench) -> u64 {
    b.mcu_send(0xE8, speech::TRAIN, VRR_OBJ, &[]);
    no_payload(&at_once(b, speech::TRAIN_OK));
    b.mcu_send(0xE8, speech::TRAIN_LISTEN, VRR_OBJ, &[]);
    let listen = b.now;
    no_payload(&at_once(b, speech::TRAIN_OK2));
    b.mcu_send(0xE8, speech::PROMPT, VRR_OBJ, &[]);
    assert!(b.mcu_read().is_none(), "E8/2D when the word ends");
    b.mcu_send(0xE8, speech::RECORD, VRR_OBJ, &[0x00, 0x01, 0x00, 0x0A]);
    no_payload(&at_once(b, speech::RECORD_OK));
    b.mcu_send(0xE8, speech::RECORD_GO, VRR_OBJ, &[]);
    listen
}

/// The word's recording to its end: the E8/1D numbers, and the time of E8/2D; an E8/08 or E8/09 met on the way (an
/// E8/07 sent early) kept.
fn tag_frames(b: &mut Bench) -> (Vec<u32>, u64, Option<Vec<u8>>) {
    let (mut nums, mut info) = (Vec::new(), None);
    for _ in 0..2000 {
        match b.mcu_read() {
            Some(m) if m[9] == speech::RECORD_DATA => {
                assert_eq!(m[15], 0x3C);
                nums.push(be16(&m[10..]));
            }
            Some(m) if m[9] == speech::PROMPT_DONE => {
                no_payload(&m);
                return (nums, b.now, info);
            }
            Some(m) if m[9] == speech::MODEL_INFO_OK || m[9] == speech::MODEL_INFO_FAIL => info = Some(m),
            Some(m) => panic!("E8/{:02X} during the word", m[9]),
            None => b.run_frames(1),
        }
    }
    panic!("no E8/2D");
}

/// Voice tags as the DSP's code answers (`0x839DCB`, the recogniser `0x435255`, `0x839EE1`, `0x839FFD`): nothing heard
/// — the word's recording runs 100 frames (the recogniser's 200) and E8/07 is refused E8/09 [u16 8] (the phone: "Voice
/// too quiet, try again?"); a word — its recording ends with the group holding the recogniser's decision, E8/07 gives
/// its bounds E8/08 [u16 start][u16 end] (20 ms frames), the model is the DSP's size (`0x8666D6`) in pieces of 100
/// bytes the transaction id names, [u16 2] while full and [u16 1] the last; too short and too long refused 6 and 7;
/// E8/07 before the decision answered at it; E8/0C → E8/0D at once.
#[test]
fn speech_voice_tag_answers_as_the_dsps_code() {
    let mut b = Bench::fresh(None);
    b.boot();

    // nothing heard
    let t0 = tag_listen(&mut b);
    let (nums, done, _) = tag_frames(&mut b);
    assert_eq!(
        nums,
        (0..25).map(|k| 4 * k).collect::<Vec<_>>(),
        "100 frames, numbered by the frames before"
    );
    assert!(
        done >= t0 + 2000 * MS && done < t0 + 2000 * MS + 2 * TPF,
        "{}",
        done - t0
    );
    b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
    no_payload(&at_once(&mut b, speech::RECORD_ENDED));
    b.mcu_send(0xE8, speech::MODEL_INFO, VRR_OBJ, &[]);
    let m = at_once(&mut b, speech::MODEL_INFO_FAIL);
    assert_eq!(m.len(), 12);
    assert_eq!(be16(&m[10..]), u32::from(server::CAUSE_NONE));

    // a word, 300 ms to 1 s into the listening: its bounds, its model
    b.mic = Some(Box::new(FnMic(mic_word)));
    let _ = tag_listen(&mut b);
    let (nums, _, _) = tag_frames(&mut b);
    assert_eq!(nums.len(), 25, "the decision at frame 197: its group the 25th");
    b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
    at_once(&mut b, speech::RECORD_ENDED);
    b.mcu_send(0xE8, speech::MODEL_INFO, VRR_OBJ, &[]);
    let m = at_once(&mut b, speech::MODEL_INFO_OK);
    assert_eq!(m.len(), 14);
    // the onset at frame 30 (300 ms), its start 7 frames before; its end 3 after frame 99: [23 / 2][102 / 2]
    assert_eq!((be16(&m[10..]), be16(&m[12..])), (11, 51));
    let (mut got, mut lasts) = (0usize, Vec::new());
    for piece in 0..8u8 {
        b.tid = piece;
        b.mcu_send(0xE8, speech::MODEL_GET, VRR_OBJ, &[]);
        // none past the model's end
        let Some(m) = b.mcu_wait(0xE8, speech::MODEL_DATA, 1) else {
            break;
        };
        assert_eq!(m[9], speech::MODEL_DATA);
        assert_eq!(m[8], piece, "the piece its request's tid named");
        let k = be16(&m[12..]) as usize;
        assert_eq!(m.len(), 14 + k);
        got += k;
        lasts.push(be16(&m[10..]));
    }
    b.tid = 0;
    assert_eq!(
        got, 450,
        "a length of 79 frames: 16 states, 1 + 14 x 16 words (0x8666D6)"
    );
    assert_eq!(lasts, vec![2, 2, 2, 2, 1]);

    // E8/07 before the decision: answered at it
    let _ = tag_listen(&mut b);
    b.mcu_send(0xE8, speech::MODEL_INFO, VRR_OBJ, &[]);
    assert!(b.mcu_read().is_none(), "the recogniser has not decided");
    let (_, _, info) = tag_frames(&mut b);
    assert_eq!(info.map(|m| m[9]), Some(speech::MODEL_INFO_OK), "E8/08 at the decision");
    b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
    at_once(&mut b, speech::RECORD_ENDED);

    // too short, too long: the DSP's causes 6 and 7 (0x839FAA, 0x839FA5)
    for (mic, cause) in [(mic_click as fn(u32) -> i16, 6u8), (mic_long, 7)] {
        b.mic = Some(Box::new(FnMic(mic)));
        let _ = tag_listen(&mut b);
        tag_frames(&mut b);
        b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
        at_once(&mut b, speech::RECORD_ENDED);
        b.mcu_send(0xE8, speech::MODEL_INFO, VRR_OBJ, &[]);
        let m = at_once(&mut b, speech::MODEL_INFO_FAIL);
        assert_eq!(be16(&m[10..]), u32::from(cause));
    }

    // given up
    b.mcu_send(0xE8, speech::TRAIN, VRR_OBJ, &[]);
    at_once(&mut b, speech::TRAIN_OK);
    b.mcu_send(0xE8, speech::TRAIN_LISTEN, VRR_OBJ, &[]);
    at_once(&mut b, speech::TRAIN_OK2);
    b.mcu_send(0xE8, speech::ABORT, VRR_OBJ, &[]);
    no_payload(&at_once(&mut b, speech::ABORTED));
    assert_eq!(b.dsp.unhandled, 0);
    b.mic = None;
    b.roundtrip();
}

/// Voice dialling as the DSP's code answers (`0x83A175`, `0x83A3AB`, `0x83A4C1`, `0x83A5DE`): the stored models loaded
/// (E8/0E → E8/0F), a name listened for (E8/11 → E8/12 at once), its result asked before the recogniser decides
/// (E8/14, answered at the decision: E8/15 [u16 (model << 8) | 1][u16 score] for the name, [.. | 2] for none within
/// 4 s and for a sound less than half the name's length), the listening ended (E8/17 → E8/18).
#[test]
fn speech_voice_dialling_answers_as_the_dsps_code() {
    let mut b = Bench::fresh(None);
    b.boot();
    // one stored model of 450 bytes (a word of 79 frames): [n][02][u32 address][u16 bytes], in the MCU's 94 bytes
    let mut load = vec![0x55u8; 94];
    load[..8].copy_from_slice(&[1, 2, 0x00, 0x40, 0x01, 0x00, 0x01, 0xC2]);
    b.mcu_send(0xE8, speech::LOAD_MODELS, VRR_OBJ, &load);
    no_payload(&at_once(&mut b, speech::LOADED));

    // the name said: mic_word's 700 ms, as long as the model's word
    b.mic = Some(Box::new(FnMic(mic_word)));
    b.mcu_send(0xE8, speech::RECOGNISE, VRR_OBJ, &[]);
    let listen = b.now;
    no_payload(&at_once(&mut b, speech::RECOGNISING));
    b.mcu_send(0xE8, speech::RESULT, VRR_OBJ, &[]);
    assert!(b.mcu_read().is_none(), "the recogniser has not decided");
    assert!(
        b.dsp.speech.hears(),
        "listening for a name: a live microphone is taken in"
    );
    let m = b.mcu_wait(0xE8, speech::RESULT_OK, 600).unwrap();
    assert_eq!(m.len(), 14);
    assert_eq!(be16(&m[10..]), 0x0001, "model 0, matched");
    // decided: nothing more is heard, though the MCU need not end the recognition (no E8/17 in any flow measured)
    assert!(
        !b.dsp.speech.hears(),
        "the name decided: the microphone no longer heard"
    );
    // decided at frame 197: the word's end (frame 102) and 86 more, not before 197
    assert!(
        b.now >= listen + 1970 * MS && b.now < listen + 1970 * MS + 2 * TPF,
        "{}",
        b.now - listen
    );
    b.mcu_send(0xE8, speech::RECOGNISE_END, VRR_OBJ, &[]);
    no_payload(&at_once(&mut b, speech::RECOGNISE_ENDED));

    // nothing said: no match after 4 s
    b.mic = None;
    b.mcu_send(0xE8, speech::RECOGNISE, VRR_OBJ, &[]);
    let listen = b.now;
    at_once(&mut b, speech::RECOGNISING);
    b.mcu_send(0xE8, speech::RESULT, VRR_OBJ, &[]);
    let m = b.mcu_wait(0xE8, speech::RESULT_OK, 1000).unwrap();
    assert_eq!(be16(&m[10..]), 0x0002, "no match");
    assert!(
        b.now >= listen + 4000 * MS && b.now < listen + 4000 * MS + 2 * TPF,
        "{}",
        b.now - listen
    );
    b.mcu_send(0xE8, speech::RECOGNISE_END, VRR_OBJ, &[]);
    at_once(&mut b, speech::RECOGNISE_ENDED);

    // a click, less than half the name's length: no match
    b.mic = Some(Box::new(FnMic(mic_click)));
    b.mcu_send(0xE8, speech::RECOGNISE, VRR_OBJ, &[]);
    at_once(&mut b, speech::RECOGNISING);
    b.mcu_send(0xE8, speech::RESULT, VRR_OBJ, &[]);
    let m = b.mcu_wait(0xE8, speech::RESULT_OK, 600).unwrap();
    assert_eq!(be16(&m[10..]), 0x0002, "too short for the name");
    b.mcu_send(0xE8, speech::RECOGNISE_END, VRR_OBJ, &[]);
    at_once(&mut b, speech::RECOGNISE_ENDED);
    assert_eq!(b.dsp.unhandled, 0);
    b.mic = None;
    b.roundtrip();
}

/// A recording saved half way and restored into a twin: the twin sends the next frames at the same ticks, with the
/// same numbers, as the original.
#[test]
fn dsp_speech_state() {
    let mut b = Bench::fresh(None);
    b.boot();
    b.mcu_send(0xE8, speech::RECORD, VRR_OBJ, &[0x00, 0x01, 0x00, 0x05]);
    assert_eq!(b.mcu_wait(0xE8, speech::RECORD_OK, 10).map(|m| m.len()), Some(10));
    b.mcu_send(0xE8, speech::RECORD_GO, VRR_OBJ, &[]);
    assert_eq!(
        b.mcu_wait(0xE8, speech::RECORD_DATA, 40).map(|m| m.len()),
        Some(10 + server::DATA_BYTES)
    );

    // the speech server alone, into a twin built the same way
    let mut twin = server::Speech::new(HZ);
    let bytes = ngfxe_emu_state::save("dsp speech", &mut b.dsp.speech).unwrap();
    ngfxe_emu_state::load("dsp speech", &mut twin, &bytes).unwrap();
    assert_eq!(twin, b.dsp.speech, "every byte of the speech functions' state");
    assert_eq!(ngfxe_emu_state::save("dsp speech", &mut twin).unwrap(), bytes);

    let sd = b.save();
    let (ram, win, now, ss) = (b.ram.clone(), b.win.clone(), b.now, b.ss);
    let m = b.mcu_wait(0xE8, speech::RECORD_DATA, 40).unwrap();
    assert_eq!(m.len(), 10 + server::DATA_BYTES);
    let t_next = b.now;
    let seq = be16(&m[10..]);

    let mut c = Bench::fresh(None);
    ngfxe_emu_state::load("dsp", &mut *c.dsp, &sd).unwrap();
    c.ram = ram;
    c.win = win;
    c.now = now;
    c.ss = ss;
    let m = c.mcu_wait(0xE8, speech::RECORD_DATA, 40).unwrap();
    assert_eq!(m.len(), 10 + server::DATA_BYTES);
    assert_eq!(c.now, t_next);
    assert_eq!(be16(&m[10..]), seq);
    c.roundtrip();
}

/// A voice tag saved while the recogniser listens, half way through the word, and restored into a twin hearing the same
/// microphone: the twin's recording ends at the same tick, its word's bounds are the same.
#[test]
fn speech_state_mid_word() {
    let mut b = Bench::fresh(None);
    b.boot();
    b.mic = Some(Box::new(FnMic(mic_word)));
    let _ = tag_listen(&mut b);
    b.run_to(b.now + 600 * MS);
    let sd = b.save();
    let (ram, win, now, ss) = (b.ram.clone(), b.win.clone(), b.now, b.ss);
    let run = |b: &mut Bench| {
        let (nums, done, _) = tag_frames(b);
        b.mcu_send(0xE8, speech::RECORD_END, VRR_OBJ, &[]);
        at_once(b, speech::RECORD_ENDED);
        b.mcu_send(0xE8, speech::MODEL_INFO, VRR_OBJ, &[]);
        (nums.len(), done, at_once(b, speech::MODEL_INFO_OK))
    };
    let first = run(&mut b);
    let mut c = Bench::fresh(None);
    ngfxe_emu_state::load("dsp", &mut *c.dsp, &sd).unwrap();
    c.ram = ram;
    c.win = win;
    c.now = now;
    c.ss = ss;
    c.mic = Some(Box::new(FnMic(mic_word)));
    assert_eq!(run(&mut c), first);
    c.mic = None;
    c.roundtrip();
}
