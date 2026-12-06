// SPDX-License-Identifier: MPL-2.0

//! **The DSP programs' message vocabulary**: the ISI resources and message ids the MCU and the DSP's code exchange on
//! the mailbox, and the codes inside layer 1's records: facts of the protocol, not of any model behind the mailbox. A
//! record's header is [`crate::isi`]'s; an id's payload is described beside it where it is known.

/// The resources: byte 3 of a record.
pub mod res {
    /// PhoNet's liveness resource (`PN_ALIVE`).
    pub const PN_ALIVE: u8 = 0xDA;
    /// `PN_GSM_DSP_CS`: layer 1, the MCU's requests.
    pub const GSM_DSP_CS: u8 = 0xF0;
    /// Layer 1's records as the DSP's own code posts them (`3Ch/8Ah`, `3Ch/8Bh`: its search's and its band scans'
    /// answers) \[C: the records' headers as the MDI tap decodes them\]; the MCU takes them as it takes those on
    /// [`GSM_DSP_CS`], its next request following to the DSP's object \[C\].
    pub const L1_DSP: u8 = 0x3C;
    /// The time server's sleep-clock calibration; the MTC's product configuration.
    pub const DSP_CTRL: u8 = 0xF2;
    /// The audio server: tones and paths.
    pub const DSP_AUDIO: u8 = 0xF3;
    /// The MIDI player.
    pub const DSP_MIDI: u8 = 0xE9;
    /// Voice recognition and recording.
    pub const DSP_SPEECH: u8 = 0xE8;
    /// `DSP_GPRS`: the RLC's own path.
    pub const DSP_GPRS: u8 = 0xFD;
}

/// PhoNet's liveness probe, on [`res::PN_ALIVE`].
pub mod alive {
    /// `PN_ALIVE_REQ`: the request.
    pub const REQ: u8 = 0x00;
    /// `PN_ALIVE_RESP`: its answer.
    pub const RESP: u8 = 0x01;
}

/// Layer 1's message ids, on [`res::GSM_DSP_CS`] (the MCU's requests) and [`res::L1_DSP`] (the DSP's records).
pub mod l1 {
    /// `CHANNEL_CONFIGURE`.
    pub const CHANNEL_CONFIGURE: u8 = 0x02;
    /// `DEACTIVATE`.
    pub const DEACTIVATE: u8 = 0x03;
    /// `IDLE_RA`.
    pub const IDLE_RA: u8 = 0x0C;
    /// `NEIGHBOUR_LIST`.
    pub const NEIGHBOUR_LIST: u8 = 0x0F;
    /// `NEXT_BCCH`.
    pub const NEXT_BCCH: u8 = 0x10;
    /// `NMEAS_INSTRUCTIONS`.
    pub const NMEAS_INSTRUCTIONS: u8 = 0x11;
    /// `CIPHER_PARAMETERS` — named, not modelled: the HLE counts it unhandled (no ciphering).
    pub const CIPHER_PARAMETERS: u8 = 0x14;
    /// `SEND_BLOCK`.
    pub const SEND_BLOCK: u8 = 0x1B;
    /// `TX_CONTROL`.
    pub const TX_CONTROL: u8 = 0x1F;
    /// `DTX_CONTROL`.
    pub const DTX_CONTROL: u8 = 0x3E;
    /// `OWN_BCCH`.
    pub const OWN_BCCH: u8 = 0x45;
    /// `MSI`.
    pub const MSI: u8 = 0x46;
    /// `MORE_RSSI` — named, not modelled: the HLE counts it unhandled.
    pub const MORE_RSSI: u8 = 0x4B;
    /// `SCAN_CHANNELS`.
    pub const SCAN_CHANNELS: u8 = 0x55;
    /// `SEARCH_LIST`.
    pub const SEARCH_LIST: u8 = 0x56;
    /// `SCAN_CHANNELS_2`.
    pub const SCAN_CHANNELS_2: u8 = 0x57;
    /// `RECEIVED_BLOCK`.
    pub const RECEIVED_BLOCK: u8 = 0x80;
    /// `RSSI_RESULTS`.
    pub const RSSI_RESULTS: u8 = 0x83;
    /// `RA_INFO`.
    pub const RA_INFO: u8 = 0x84;
    /// `BLOCK_REQUEST`.
    pub const BLOCK_REQUEST: u8 = 0x86;
    /// `NO_BCCH_LEFT` — named, never posted by the HLE.
    pub const NO_BCCH_LEFT: u8 = 0x87;
    /// `CHANNEL_CHANGED_CNF`.
    pub const CHANNEL_CHANGED_CNF: u8 = 0x89;
    /// `NO_PSW_FOUND`.
    pub const NO_PSW_FOUND: u8 = 0x8A;
    /// `ALL_RSSI_RESULTS`.
    pub const ALL_RSSI_RESULTS: u8 = 0x8B;
    /// `NO_PSW_LEFT` — named, never posted by the HLE.
    pub const NO_PSW_LEFT: u8 = 0x8F;
    /// `PD_BLOCK_REQUEST`: the MS's USF was seen, `[0][FN u24]`.
    pub const PD_BLOCK_REQUEST: u8 = 0xA1;
    /// `PD_CANCEL_CONFIG_REQ`, no payload: the configurations waiting for their starting time go.
    pub const PD_CANCEL_CONFIG_REQ: u8 = 0x26;
    /// `PD_CANCEL_CONFIG_CONF`, its answer (PH releases the TBF on it).
    pub const PD_CANCEL_CONFIG_CONF: u8 = 0xA3;
    /// `PD_CTRL_SENT_STATUS`, `[1][0][FN u16][the block's first two octets]`: PH's control block went on the PDCH.
    pub const PD_CTRL_SENT_STATUS: u8 = 0x90;
    /// `PD_QUAL_MEAS_REQ`, `[0][0]`: the packet channel's quality measurements asked for.
    pub const PD_QUAL_MEAS_REQ: u8 = 0x24;
    /// Its answer, 12 octets (the decoder's name \[U\]).
    pub const PD_QUAL_MEAS_RESULT: u8 = 0x82;

    /// `CHANNEL_CONFIGURE`'s byte 7: the channel's type.
    pub mod ch {
        /// The CCCH: 0x10 + the block (PH's table `0x015B67CE`) \[C\].
        pub const CCCH_BLOCK0: u8 = 0x10;
        /// The CCCH, every block \[C\].
        pub const CCCH_EVERY: u8 = 0x1A;
        /// A PDCH \[C\].
        pub const PDCH: u8 = 0x23;
        /// A TCH/F \[C\].
        pub const TCHF: u8 = 0x2F;
        /// An SDCCH/8 \[C\].
        pub const SDCCH8: u8 = 0x80;
    }
}

/// The logical-channel codes: `RECEIVED_BLOCK`'s and `BLOCK_REQUEST`'s first payload byte, `SEND_BLOCK`'s second,
/// `CHANNEL_CONFIGURE`'s byte 8, and `DSP_GPRS`'s block type.
///
/// The SACCH has two: the SDCCH's, as the six builds code it, and the TCH/F's. The HLE posts and takes
/// [`lc::SACCH_TCH`] for both as recorded; making it post the SDCCH's own would be a golden move.
pub mod lc {
    /// The SCH.
    pub const SCH: u8 = 0x40;
    /// The BCCH.
    pub const BCCH: u8 = 0x50;
    /// The CCCH.
    pub const CCCH: u8 = 0x60;
    /// The SDCCH's SACCH, as the six builds code it \[C\].
    pub const SACCH_SDCCH: u8 = 0x70;
    /// The SDCCH, as the six builds code it \[C\].
    pub const SDCCH: u8 = 0x80;
    /// A PDCH's radio block, CS-1.
    pub const PDTCH: u8 = 0x91;
    /// The TCH/F's SACCH (SACCH/TF).
    pub const SACCH_TCH: u8 = 0xA0;
    /// The FACCH/F.
    pub const FACCH: u8 = 0xB0;
    /// The FACCH/H.
    pub const FACCH_H: u8 = 0xB1;
}

/// `DSP_GPRS`, on [`res::DSP_GPRS`]: the RLC's own path.
pub mod gprs {
    /// The MCU's object.
    pub const OBJ_MCU: u8 = 0x25;
    /// The DSP's object.
    pub const OBJ_DSP: u8 = 0x0A;
    /// MCU → DSP: `[flags][block type][block]`.
    pub const SEND_BLOCK: u8 = 0x01;
    /// The type test.
    pub const TYPE_TEST: u8 = 0x02;
    /// EGPRS.
    pub const EGPRS_DL_IR_SYNC: u8 = 0x03;
    /// EGPRS.
    pub const EGPRS_DL_TBF_END_IND: u8 = 0x04;
    /// DSP → MCU: downlink data blocks.
    pub const RECEIVED_BLOCK: u8 = 0x80;
    /// DSP → MCU: `[bit 6 Tm, bit 5 PDCH release, bit 4 Eb, bits 3..0 blocks][FN u24][0][slots]`.
    pub const DATA_SENT_STATUS: u8 = 0x81;
    /// DSP → MCU: a downlink TBF configured.
    pub const DL_CONF_CHANGE_NOTE: u8 = 0x82;
}

/// The time server, on [`res::DSP_CTRL`].
pub mod ctrl {
    /// `F2/03`: measure the sleep clock.
    pub const CAL_REQ: u8 = 0x03;
    /// `F2/04`: `[status][u32 BE]`.
    pub const CAL_RESP: u8 = 0x04;
}

/// The audio server, on [`res::DSP_AUDIO`].
pub mod audio {
    /// `F3/00`: a tone.
    pub const TONE: u8 = 0x00;
    /// `F3/01`: the set-up (its mode, its settings' masks).
    pub const SETUP: u8 = 0x01;
    /// `F3/02`: the set-up's answer, no payload \[C\].
    pub const SETUP_ANSWER: u8 = 0x02;
    /// `F3/13`: the profile (the compressor's curve set) \[C\].
    pub const PROFILE: u8 = 0x13;
}

/// The MIDI player, on [`res::DSP_MIDI`]: its requests, its reports, and its answers ([`midi::answer`]).
pub mod midi {
    /// `E9/00`: open.
    pub const OPEN: u8 = 0x00;
    /// `E9/04`: load `[handle][song descriptor, u32]`.
    pub const LOAD: u8 = 0x04;
    /// `E9/06`: play.
    pub const PLAY: u8 = 0x06;
    /// `E9/08`: stop; the end of the song it stops is reported ([`ENDED`]) \[C\], after the answer \[S\].
    pub const STOP: u8 = 0x08;
    /// `E9/0A`: pause (the DSP's 0x046525) \[C\].
    pub const PAUSE: u8 = 0x0A;
    /// `E9/0C`: resume (0x046542) \[C\].
    pub const RESUME: u8 = 0x0C;
    /// `E9/12`: close \[S\].
    pub const CLOSE: u8 = 0x12;
    /// `E9/14`: the song has ended, by itself or stopped: `[handle][u32 checksum]`.
    pub const ENDED: u8 = 0x14;
    /// `E9/17`: the light and vibra channel's note, `[u16 velocity (0 off)][u16 pitch / 250]` \[C\].
    pub const LIGHT: u8 = 0x17;
    /// `E9/18`: SP-MIDI's polyphony overflow, `[handle]` \[C\].
    pub const POLYPHONY: u8 = 0x18;

    /// The player's answer to `request`: its id + 1 (`E9/01` the open's, `E9/05` the load's, `E9/07` the play's).
    #[must_use]
    pub const fn answer(request: u8) -> u8 {
        request.wrapping_add(1)
    }
}

/// The speech server, on [`res::DSP_SPEECH`], used by the MCU's voice recognition and recording server and the video
/// recorder's sound: each request, then an acknowledgement with no payload or a refusal `[u16 cause]`.
pub mod speech {
    /// A voice tag: get ready.
    pub const TRAIN: u8 = 0x01;
    /// Ready.
    pub const TRAIN_OK: u8 = 0x02;
    /// Not ready: `[u16 cause]` (4, 5: the DSP busy; never from the HLE).
    pub const TRAIN_FAIL: u8 = 0x03;
    /// The tone has sounded: listen.
    pub const TRAIN_LISTEN: u8 = 0x04;
    /// Listening (the recogniser runs) \[C\].
    pub const TRAIN_OK2: u8 = 0x05;
    /// Not listening: `[u16 cause]` (1: its code not loaded; 4, 5: busy; never from the HLE).
    pub const TRAIN_FAIL2: u8 = 0x06;
    /// The word's bounds, asked.
    pub const MODEL_INFO: u8 = 0x07;
    /// `[u16 start][u16 end]`, 20 ms frames from the listening's start.
    pub const MODEL_INFO_OK: u8 = 0x08;
    /// `[u16 cause]`: 6 too short, 7 too long, 8 nothing heard (and 2, 4, 5, never from the HLE).
    pub const MODEL_INFO_FAIL: u8 = 0x09;
    /// A piece of the model: the transaction id is its index.
    pub const MODEL_GET: u8 = 0x0A;
    /// `[u16 last: 2 more, 1 the last][u16 n][n bytes]`.
    pub const MODEL_DATA: u8 = 0x0B;
    /// Give up.
    pub const ABORT: u8 = 0x0C;
    /// Given up.
    pub const ABORTED: u8 = 0x0D;
    /// Voice dialling: the stored models, `[u8 n][u8 02][n × u32 address][n × u16 bytes]` (`0x83A175`).
    pub const LOAD_MODELS: u8 = 0x0E;
    /// Loaded.
    pub const LOADED: u8 = 0x0F;
    /// Not loaded: `[u16 cause]` (1, 4, 5; never from the HLE).
    pub const LOAD_FAIL: u8 = 0x10;
    /// Listen for a name (`0x83A3AB`).
    pub const RECOGNISE: u8 = 0x11;
    /// Listening.
    pub const RECOGNISING: u8 = 0x12;
    /// Not listening: `[u16 cause]` (1, 4, 5; never from the HLE).
    pub const RECOGNISE_FAIL: u8 = 0x13;
    /// The name heard, asked (`0x83A4C1`); answered when the recogniser has decided.
    pub const RESULT: u8 = 0x14;
    /// `[u16 (model << 8) | match][u16 score]`: the match 1 when a stored model matched, 2 when none did.
    pub const RESULT_OK: u8 = 0x15;
    /// `[u16 cause]` (3, 4, 5; never from the HLE).
    pub const RESULT_FAIL: u8 = 0x16;
    /// Stop listening (`0x83A5DE`).
    pub const RECOGNISE_END: u8 = 0x17;
    /// Stopped.
    pub const RECOGNISE_ENDED: u8 = 0x18;
    /// Open the recorder: `[u16 p1][u16 p2]`.
    pub const RECORD: u8 = 0x19;
    /// Open.
    pub const RECORD_OK: u8 = 0x1A;
    /// Not open: `[u16 cause]`.
    pub const RECORD_FAIL: u8 = 0x1B;
    /// Send the frames.
    pub const RECORD_GO: u8 = 0x1C;
    /// `[u16 frames sent before][u16 4][4 slots]`.
    pub const RECORD_DATA: u8 = 0x1D;
    /// Stop.
    pub const RECORD_END: u8 = 0x1E;
    /// Stopped.
    pub const RECORD_ENDED: u8 = 0x1F;
    /// Open the player: `[u16 p1][u16 p2]`.
    pub const PLAY: u8 = 0x20;
    /// Open.
    pub const PLAY_OK: u8 = 0x21;
    /// Not open: `[u16 cause]`.
    pub const PLAY_FAIL: u8 = 0x22;
    /// Play.
    pub const PLAY_GO: u8 = 0x23;
    /// Playing.
    pub const PLAY_MORE: u8 = 0x24;
    /// `[u16 cause]` (1: its code not loaded; never from the HLE).
    pub const PLAY_ERROR: u8 = 0x25;
    /// `[hdr][slots]`.
    pub const PLAY_DATA: u8 = 0x26;
    /// Taken: `[u16 1]`.
    pub const PLAY_TAKEN: u8 = 0x27;
    /// No more.
    pub const PLAY_END: u8 = 0x2A;
    /// Stopped.
    pub const PLAY_ENDED: u8 = 0x2B;
    /// The word's sound, in the recording that follows.
    pub const PROMPT: u8 = 0x2C;
    /// Its end.
    pub const PROMPT_DONE: u8 = 0x2D;
}
