// SPDX-License-Identifier: MPL-2.0

//! The field-evidence map of the DSP's MCU dialogue at the MDI: every record this HLE posts to the d2m ring, as a class
//! of `ngfxe-dsp`'s comparator ([`MAP`]). A class says which of its bytes the MCU reads with a measured meaning
//! (compared: \[C\], a cited reading of the MCU's code or a run), which the model guessed (\[S\], \[U\]: recorded as
//! learned when `Shadow` pairs them with the DSP's own), and how far from the predicted time the DSP's record may come
//! (the class's window, set **before any run**, each with its reason: the MCU's own timeout for the class, ±1 TDMA
//! frame for a frame-locked class, open where the MCU waits as long as it takes).
//!
//! **The sources**: the readings of the MCU's code (the MDI dialogue: the transport, the receive dispatch, the power-on
//! dialogue, the PhoNet routing; the model and its layouts; GPRS; the speech server) and what the DSP's own code posts,
//! measured in LLE mode. A row cites them; a tag says what the model's value rests on, not the DSP's.
//!
//! **What the ISI header's bytes rest on** (4–5 are the length, the payload starts at 10):
//!
//! - byte 0, the media, is overwritten with `0x12` by the MCU's receive path (`0x01356D62`) \[C\]: whatever the DSP
//!   writes is never seen, so it is learned;
//! - byte 1, the MCU's own device `0x00` (and a receiving object's bits 8..9), and byte 2, the DSP's device `0x7C`,
//!   route the record \[C\];
//! - byte 6, the receiving object, is how the MCU delivers a record with `robj != 0` (the object→task table) \[C\]; an
//!   answer's is the request's sending object;
//! - byte 7, the DSP's own object, and byte 8, the transaction id, are the model's choice (the request's receiving
//!   object, and 0 or the request's tid) \[S\]; the DSP's objects differ (`0x08` for layer 1, `0x0C` for the MIDI
//!   player) \[C\];
//! - byte 9, the message id, is the key the MCU's handlers switch on \[C\];
//! - byte 3, the resource: the time server, the MIDI player and the speech server key on it \[C\]. The model posts
//!   layer 1's answers on `0xF0`, the request's resource \[S\], where the DSP posts them on `0x3C` \[C\]; the MCU takes
//!   both (its next request follows, to the DSP's object `0x08`) \[C\], so a layer-1 class keys on both and learns the
//!   resource.

use ngfxe_dsp::shadow::{Class, Field, Key, Rule, Tag, Tolerance};
use ngfxe_mdi::msg::{audio, ctrl, gprs, l1, midi, res, speech};

/// Machine ticks a second (the node's step clock, 26 MHz).
const SEC: u64 = 26_000_000;
/// Machine ticks a TDMA frame: 60/13 ms at 26 MHz (45.002 §5.2.1) \[C\], 120,000.
pub const FRAME_TICKS: u64 = ngfxe_gsm::tdma::ticks_per_frame(SEC);
const _: () = assert!(FRAME_TICKS == 120_000);

// --- the windows ---------------------------------------------------------------------------------------------------

/// The announcement: the MCU's `MTC_DevSyncTimer`, 1,000 OS ticks, measured 4.877 s on 04.08: a first record later than
/// it resets the phone (`0x18`) \[C\].
pub const W_DEVSYNC: Tolerance = Tolerance {
    ticks: 4_877 * SEC / 1_000,
    label: "±4.877 s",
    why: "the MCU's DevSync timer (survey:dsp)",
};

/// A `PN_ALIVE` answer: the liveness watchdog's second silent window, 28.2 s measured \[C\].
pub const W_ALIVE: Tolerance = Tolerance {
    ticks: 282 * SEC / 10,
    label: "±28.2 s",
    why: "the MCU's second silent window (survey:dsp)",
};

/// `F2/04`: the time server asks again 60,000 ms after a value it rejects (`0x015B9628`) \[C\].
pub const W_CALIBRATION: Tolerance = Tolerance {
    ticks: 60 * SEC,
    label: "±60 s",
    why: "the time server's retry (survey:dsp)",
};

/// Layer 1's answers to a request PH waits on: PH has no layer-1 timeout — without an answer it waits for good (it
/// waited 45 s and more with no layer-1 answers) \[C\].
pub const W_PH_WAITS: Tolerance = Tolerance {
    ticks: u64::MAX,
    label: "open",
    why: "PH waits for good (survey:dsp)",
};

/// A frame-locked record: ±1 TDMA frame \[D\].
pub const W_FRAME: Tolerance = Tolerance {
    ticks: FRAME_TICKS,
    label: "±1 frame",
    why: "frame-locked (survey:dsp)",
};

/// The MIDI player's answers: the player waits in its state for them (06.34's audio server spun 2.4 s on an unanswered
/// `E9/05`) \[C\].
pub const W_PLAYER_WAITS: Tolerance = Tolerance {
    ticks: u64::MAX,
    label: "open",
    why: "the MIDI player waits in its state (survey:dsp)",
};

/// The speech server's answers: its state machine waits for them \[C\].
pub const W_SPEECH_WAITS: Tolerance = Tolerance {
    ticks: u64::MAX,
    label: "open",
    why: "the speech server waits in its state (survey:dsp)",
};

/// `F3/02`: the MCU's audio server takes it and drops it unread (`0x0136C722`) — nothing waits for it \[C\].
pub const W_UNREAD: Tolerance = Tolerance {
    ticks: u64::MAX,
    label: "open",
    why: "the MCU's audio server drops it unread (survey:dsp)",
};

/// Listening or not (`E8/05`, `E8/06`, at once): the client gives up about 4.9 s after its listen \[C\].
pub const W_WORD: Tolerance = Tolerance {
    ticks: 49 * SEC / 10,
    label: "±4.9 s",
    why: "the voice-tag client gives up (survey:dsp)",
};

// --- the header's fields ---------------------------------------------------------------------------------------------

const MEDIA: Field = Field::one(
    "media",
    0,
    1,
    Rule::Learned,
    Tag::S,
    "survey:dsp (the MCU overwrites byte 0)",
);
const RDEV: Field = Field::one("receiving device", 1, 1, Rule::Equal, Tag::C, "survey:dsp");
const SDEV: Field = Field::one("sending device", 2, 1, Rule::Equal, Tag::C, "survey:dsp");
const RES: Field = Field::one("resource", 3, 1, Rule::Equal, Tag::C, "survey:dsp");
const RES_L1: Field = Field::one(
    "resource",
    3,
    1,
    Rule::Learned,
    Tag::S,
    "survey:dsp (the request's); the DSP's 0x3C, survey:dsp",
);
const LEN: Field = Field::one("length", 4, 2, Rule::Equal, Tag::C, "the layout the MCU's parser reads");
const LEN_GUESS: Field = Field::one("length", 4, 2, Rule::Learned, Tag::U, "survey:dsp");
const ROBJ: Field = Field::one("receiving object", 6, 1, Rule::Equal, Tag::C, "survey:dsp");
const SOBJ: Field = Field::one("sending object", 7, 1, Rule::Learned, Tag::S, "survey:dsp");
const TID: Field = Field::one("transaction id", 8, 1, Rule::Learned, Tag::S, "survey:dsp");
const ID: Field = Field::one("message id", 9, 1, Rule::Equal, Tag::C, "survey:dsp");

// --- the classes' fields ---------------------------------------------------------------------------------------------

/// The announcement: any record from device `0x7C` installs the MCU's route (`pn_route_add` looks only at bytes 0, 2
/// and 3, `0xD0` included) \[C\]; the rest is the model's choice, `PN_ALIVE_RESP` on `0xDA`, length 4 (the
/// announcement's real resource is \[U\]).
const F_FIRST: &[Field] = &[
    SDEV,
    Field::one("resource", 3, 1, Rule::Learned, Tag::S, "survey:dsp"),
    Field::one("length", 4, 2, Rule::Learned, Tag::S, "survey:dsp"),
    Field::one("objects", 6, 2, Rule::Learned, Tag::S, "survey:dsp"),
    Field::one("tid, message id and payload", 8, 0, Rule::Learned, Tag::S, "survey:dsp"),
];

/// `PN_ALIVE`'s answer: any record from `0x7C` keeps the phone alive \[C\]. The model answers `0xDA`/`0x01`, the
/// objects swapped, the tid echoed; the DSP's answer is two bytes on `0xDA`, the objects only \[C\]; so the class takes
/// any record on `0xDA` ([`Key::Resource`]).
const F_ALIVE: &[Field] = &[
    RDEV,
    SDEV,
    Field::one("objects", 6, 2, Rule::Learned, Tag::S, "survey:dsp"),
    TID,
    Field::one("payload", 10, 0, Rule::Learned, Tag::S, "survey:dsp"),
];

/// `F2/04`, the sleep-clock calibration's answer: the time server's key `0xF204`, the layout `[status][u32 BE]`
/// (`0x0137590C`) \[C\]. The status and the value are the measurement's: the model answers 0 and 26,000,000 after 2¹⁶
/// sleep clocks \[S\]; the DSP answers at once, status 1 until it has measured the sleep clock in its first deep sleep
/// \[C\], the value \[D, cost-model-dependent\].
const F_CAL: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("status", 10, 1, Rule::Learned, Tag::S, "survey:dsp"),
    Field::one("value", 11, 4, Rule::Learned, Tag::D, "survey:dsp"),
];

/// `NO_PSW_FOUND`: the ARFCN the search retired, read at payload bytes 0..1 (`0x015104F0` → `0x01506582`) \[C\];
/// bytes 2..3 \[U\] — the DSP posts none.
const F_NO_PSW: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN_GUESS,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("ARFCN", 10, 2, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("bytes 2..3", 12, 2, Rule::Learned, Tag::U, "survey:dsp"),
];

/// `ALL_RSSI_RESULTS`: 166 bytes, a 2-byte header and 40 records `{ARFCN u16, flags, level s8}` strongest first; PH
/// walks them to the first level below −104 dBm, each one above a candidate (`0x01505F0C`) \[C\], so a level compares
/// by its side of −104 dBm; the header and the flags are \[U\]; which carriers the noise puts first is the
/// measurement's \[S\].
const F_ALL_RSSI: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    Field::one("length", 4, 2, Rule::Equal, Tag::C, "survey:dsp"),
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("header", 10, 2, Rule::Learned, Tag::U, "survey:dsp"),
    Field {
        name: "ARFCN",
        at: 12,
        len: 2,
        times: 40,
        stride: 4,
        rule: Rule::Learned,
        tag: Tag::S,
        cite: "survey:dsp",
    },
    Field {
        name: "flags",
        at: 14,
        len: 1,
        times: 40,
        stride: 4,
        rule: Rule::Learned,
        tag: Tag::U,
        cite: "survey:dsp",
    },
    Field {
        name: "level",
        at: 15,
        len: 1,
        times: 40,
        stride: 4,
        rule: Rule::Below(-104),
        tag: Tag::C,
        cite: "survey:dsp",
    },
];

/// `CHANNEL_CHANGED_CNF`: payload bit 0 must equal the configure's toggle \[C\].
const F_CNF: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("toggle", 10, 1, Rule::Mask(0x01), Tag::C, "survey:dsp"),
    Field::one("other bits", 10, 1, Rule::Learned, Tag::U, "survey:dsp"),
];

/// `RECEIVED_BLOCK`: `[LC][BSIC][status][FN u24][ARFCN u16][timing s16][23-octet block]` (the FN the DSP's counter; the
/// status's bits 3..1 a PDCH's timeslot offset) \[C\]; the timing \[U\].
const F_BLOCK: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("LC, BSIC, status", 10, 3, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("FN, ARFCN", 13, 5, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("timing", 18, 2, Rule::Learned, Tag::U, "survey:dsp"),
    Field::one("block", 20, 0, Rule::Equal, Tag::C, "survey:dsp"),
];

/// `RSSI_RESULTS`: PH averages payload bytes 2 and 3 into the bars (`0x0151DD1C`) \[C\]; bytes 0, 1, 4, 5 \[U\].
const F_RSSI: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("bytes 0..1", 10, 2, Rule::Learned, Tag::U, "survey:dsp"),
    Field::one("levels", 12, 2, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("bytes 4..5", 14, 2, Rule::Learned, Tag::U, "survey:dsp"),
];

/// `RA_INFO`: `[RA][FN u24]`, PH deriving T1'/T3/T2 from the FN (`0x01516CFC`) \[C\].
const F_RA: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("RA, FN", 10, 4, Rule::Equal, Tag::C, "survey:dsp"),
];

/// `BLOCK_REQUEST`: `[LC]` (`0x0151856A`) \[C\].
const F_BLOCK_REQ: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("LC", 10, 1, Rule::Equal, Tag::C, "survey:dsp"),
];

/// `PD_BLOCK_REQUEST`: `[0][FN u24]`, both \[S\].
const F_PD_REQ: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES_L1,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("octet 0, FN", 10, 4, Rule::Learned, Tag::S, "survey:dsp"),
];

/// `DSP_GPRS_RECEIVED_BLOCK`: `RECEIVED_BLOCK`'s layout \[C\].
const F_GPRS_BLOCK: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("LC, BSIC, status", 10, 3, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("FN, ARFCN", 13, 5, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("timing", 18, 2, Rule::Learned, Tag::U, "survey:dsp"),
    Field::one("block", 20, 0, Rule::Equal, Tag::C, "survey:dsp"),
];

/// `DSP_GPRS_DATA_SENT_STATUS`: `[bit 6 Tm, bit 5 release, bit 4 Eb, bits 3..0 N][FN u24][unused][slots]`; the MAC
/// takes N and Eb (`0x01097C40`) \[C\]; the FN, the other bits and the slots are the model's \[S\].
const F_GPRS_SENT: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("N and Eb", 10, 1, Rule::Mask(0x1F), Tag::C, "survey:dsp"),
    Field::one("the rest", 10, 0, Rule::Learned, Tag::S, "survey:dsp"),
];

/// `DSP_GPRS_DL_CONF_CHANGE_NOTE`: the MAC takes message byte 15's bits 2..0 \[C\].
const F_GPRS_NOTE: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("slots", 15, 1, Rule::Mask(0x07), Tag::C, "survey:dsp"),
    Field::one("the rest", 10, 0, Rule::Learned, Tag::S, "survey:dsp"),
];

/// A MIDI player's answer with the song's handle: `[status][request id][handle]` — `0x01440FE8` accepts type n when the
/// request id is n − 1 and, for types 5..0xF, the handle its own \[C\]; the status is the model's (0; 1 for a song it
/// cannot read) \[S\]. The DSP's handlers write the request's id when their own check passes and the next when it fails
/// \[C\], so a mismatch here is the DSP refusing what the model accepts.
const F_MIDI_HANDLE: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("status", 10, 1, Rule::Learned, Tag::S, "survey:dsp"),
    Field::one("request id", 11, 1, Rule::Equal, Tag::C, "survey:dsp"),
    Field::one("handle", 12, 2, Rule::Equal, Tag::C, "survey:dsp"),
];

/// A MIDI player's answer without a handle (`E9/01`, `E9/13`): `[status][request id]` \[C\].
const F_MIDI: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("status", 10, 1, Rule::Learned, Tag::S, "survey:dsp"),
    Field::one("request id", 11, 1, Rule::Equal, Tag::C, "survey:dsp"),
];

/// `E9/14`, the song's end, the DSP's `[handle][u32 checksum]` (0x046D28): the key, the length and the descriptor's
/// handle \[C\]; the checksum is learned: at a stop it counts the slices rendered by then, which the model times on its
/// own schedule \[S\] (and LLE mode's scheduling moves). The player's playing state reads nothing of the payload.
const F_MIDI_END: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("handle", 10, 2, Rule::Equal, Tag::C, "survey:firmware: 0x046D28"),
    Field::one("checksum", 12, 4, Rule::Learned, Tag::S, "survey:firmware: 0x046D28"),
];

/// `E9/17`, the light and vibra channel's note, the DSP's `[u16 velocity or 0][u16 pitch / 250]` (0x046E36): the key
/// and the length \[C\]; the payload is learned: which note a report pairs with depends on how many each side sent by a
/// stop, which the model times on its own schedule \[S\].
const F_MIDI_LIGHT: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("note", 10, 4, Rule::Learned, Tag::S, "survey:firmware: 0x046E36"),
];

/// `E9/18`, SP-MIDI's polyphony overflow, the DSP's `[handle]` (phase 0, once a song) \[C\].
const F_MIDI_POLYPHONY: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ,
    TID,
    ID,
    Field::one("handle", 10, 2, Rule::Equal, Tag::C, "survey:firmware: phase 0"),
];

/// The speech server's answers (`crate::speech`): the keys, the objects, the transaction id (the request's, echoed;
/// `E8/0B`'s the piece it names) and the length \[C\].
const SOBJ_SPEECH: Field = Field::one(
    "sending object",
    7,
    1,
    Rule::Equal,
    Tag::C,
    "survey:firmware: the request's receiving object, 0x839B9D",
);
const TID_SPEECH: Field = Field::one(
    "transaction id",
    8,
    1,
    Rule::Equal,
    Tag::C,
    "survey:firmware: the request's, 0x839B9D; E8/0B's the piece it names, 0x83A081",
);

/// An acknowledgement: no payload (the ISI length 4) \[C\].
const F_SPEECH_ACK: &[Field] = &[MEDIA, RDEV, SDEV, RES, LEN, ROBJ, SOBJ_SPEECH, TID_SPEECH, ID];

/// A refusal the DSP's code gives for a request it cannot take: `[u16 cause]` — 10 for a mode the recorder or the
/// player does not take (`0x83A6CB`, `0x83A9D8`), 1 for its code not loaded, 4 and 5 for the DSP busy (`0x839D17`,
/// `0x839EA4`) \[C\].
const F_SPEECH_CAUSE: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one(
        "cause",
        10,
        2,
        Rule::Equal,
        Tag::C,
        "survey:firmware: 0x83A6CB, 0x83A9D8, 0x839D17",
    ),
];

/// `E8/08`, the word's bounds `[u16 start][u16 end]` in 20 ms frames from the listening's start (`0x839F29`) \[C\]; the
/// values the recogniser's, which this model approximates (its detector, its microphone's timeline) \[S\].
const F_SPEECH_BOUNDS: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one(
        "bounds",
        10,
        4,
        Rule::Learned,
        Tag::S,
        "survey:firmware: 0x839F29; the detector modelled",
    ),
];

/// `E8/09`, a word refused: `[u16 cause]` — 6 too short, 7 too long, 8 nothing heard (`0x839F61`) \[C\]; which one, the
/// recogniser's decision on the sound, this model's detector's \[S\].
const F_SPEECH_REFUSED: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one(
        "cause",
        10,
        2,
        Rule::Learned,
        Tag::S,
        "survey:firmware: 0x839F61; the detector modelled",
    ),
];

/// `E8/15`, voice dialling's name: `[u16 (model << 8) | match][u16 score]` (`0x83A536`) \[C\]; which model, whether it
/// matched and the score the recogniser's, this model's own rule \[S\].
const F_SPEECH_NAME: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one(
        "model, match and score",
        10,
        4,
        Rule::Learned,
        Tag::S,
        "survey:firmware: 0x83A536; the recognition modelled",
    ),
];

/// `E8/0B`, a piece of the model: `[u16 last][u16 n][n bytes]` (`0x839FFD`) \[C\]; the model's size (the word's length)
/// and its bytes (the DSP's recogniser's) this model's own \[S\].
const F_SPEECH_MODEL: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    Field::one(
        "length",
        4,
        2,
        Rule::Learned,
        Tag::S,
        "survey:firmware: the model's size, 0x8666D6",
    ),
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one(
        "last and n",
        10,
        4,
        Rule::Learned,
        Tag::S,
        "survey:firmware: 0x83A063, the model's size",
    ),
    Field::one(
        "model",
        14,
        0,
        Rule::Learned,
        Tag::S,
        "survey:firmware: the recogniser's, not modelled",
    ),
];

/// `E8/1D`, four frames of a recording: `[u16 frames sent before][u16 4]`, four 36-byte slots `[00][frame][0…]`, each
/// frame's first byte its mode's (RFC 4867 §5.3) \[C\]; the frames' bytes AMR's silence here, the DSP's encoder's there
/// \[S\].
const F_SPEECH_FRAMES: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one(
        "frames sent before",
        10,
        2,
        Rule::Equal,
        Tag::C,
        "survey:firmware; survey:dsp",
    ),
    Field::one("frames", 12, 2, Rule::Equal, Tag::C, "survey:firmware; survey:dsp"),
    Field {
        name: "slot's lead and the frame's header",
        at: 14,
        len: 2,
        times: 4,
        stride: 36,
        rule: Rule::Equal,
        tag: Tag::C,
        cite: "survey:dsp; RFC 4867 §5.3",
    },
    Field {
        name: "the frame",
        at: 16,
        len: 34,
        times: 4,
        stride: 36,
        rule: Rule::Learned,
        tag: Tag::S,
        cite: "survey:boards: AMR's silence, no encoder",
    },
];

/// `F3/02`, the audio server's set-up answered: the header alone, its length 4 (the DSP's one for one, LLE mode on the
/// six builds) \[C\].
const F_AUDIO_SETUP: &[Field] = &[MEDIA, RDEV, SDEV, RES, LEN, ROBJ, SOBJ, TID, ID];

/// `E8/27`, a player's message taken: `[u16 1]` (`0x83AD23`) \[C\].
const F_SPEECH_TAKEN: &[Field] = &[
    MEDIA,
    RDEV,
    SDEV,
    RES,
    LEN,
    ROBJ,
    SOBJ_SPEECH,
    TID_SPEECH,
    ID,
    Field::one("taken", 10, 2, Rule::Equal, Tag::C, "survey:firmware: 0x83AD23"),
];

// --- the map ---------------------------------------------------------------------------------------------------------

/// Layer 1's resources: the model's `PN_GSM_DSP_CS` (`0xF0`, the request's) \[S\], the DSP's `0x3C` \[C\].
const L1: &[u8] = &[res::GSM_DSP_CS, res::L1_DSP];

const fn on_l1(name: &'static str, msg: u8, window: Tolerance, fields: &'static [Field], cite: &'static str) -> Class {
    Class {
        name,
        key: Key::Msg { resources: L1, msg },
        window,
        fields,
        cite,
    }
}

const fn on(
    name: &'static str,
    resource: &'static [u8],
    msg: u8,
    window: Tolerance,
    fields: &'static [Field],
    cite: &'static str,
) -> Class {
    Class {
        name,
        key: Key::Msg {
            resources: resource,
            msg,
        },
        window,
        fields,
        cite,
    }
}

const GPRS: &[u8] = &[res::DSP_GPRS];
const MIDI: &[u8] = &[res::DSP_MIDI];
const SPEECH: &[u8] = &[res::DSP_SPEECH];

/// Every record this HLE posts, as a class of `Shadow`'s comparator, with its window; in the report's order.
pub static MAP: [Class; 51] = [
    Class {
        name: "announcement",
        key: Key::First,
        window: W_DEVSYNC,
        fields: F_FIRST,
        cite: "survey:dsp",
    },
    // any record on 0xDA: the DSP's own answer to the probe is a two-byte record there with no message id (the 200 s
    // runs) [C], which the MCU takes as it takes any record; the window is the one set before any run
    Class {
        name: "PN_ALIVE answer",
        key: Key::Resource {
            resources: &[res::PN_ALIVE],
        },
        window: W_ALIVE,
        fields: F_ALIVE,
        cite: "survey:dsp",
    },
    on(
        "F2/04 calibration",
        &[res::DSP_CTRL],
        ctrl::CAL_RESP,
        W_CALIBRATION,
        F_CAL,
        "survey:dsp",
    ),
    on_l1("NO_PSW_FOUND", l1::NO_PSW_FOUND, W_PH_WAITS, F_NO_PSW, "survey:dsp"),
    on_l1(
        "ALL_RSSI_RESULTS",
        l1::ALL_RSSI_RESULTS,
        W_PH_WAITS,
        F_ALL_RSSI,
        "survey:dsp",
    ),
    on_l1(
        "CHANNEL_CHANGED_CNF",
        l1::CHANNEL_CHANGED_CNF,
        W_FRAME,
        F_CNF,
        "survey:dsp",
    ),
    on_l1("RECEIVED_BLOCK", l1::RECEIVED_BLOCK, W_FRAME, F_BLOCK, "survey:dsp"),
    on_l1("RSSI_RESULTS", l1::RSSI_RESULTS, W_FRAME, F_RSSI, "survey:dsp"),
    on_l1("RA_INFO", l1::RA_INFO, W_FRAME, F_RA, "survey:dsp"),
    on_l1("BLOCK_REQUEST", l1::BLOCK_REQUEST, W_FRAME, F_BLOCK_REQ, "survey:dsp"),
    on_l1(
        "PD_BLOCK_REQUEST",
        l1::PD_BLOCK_REQUEST,
        W_FRAME,
        F_PD_REQ,
        "survey:dsp",
    ),
    on(
        "GPRS_RECEIVED_BLOCK",
        GPRS,
        gprs::RECEIVED_BLOCK,
        W_FRAME,
        F_GPRS_BLOCK,
        "survey:dsp",
    ),
    on(
        "GPRS_DATA_SENT_STATUS",
        GPRS,
        gprs::DATA_SENT_STATUS,
        W_FRAME,
        F_GPRS_SENT,
        "survey:dsp",
    ),
    on(
        "GPRS_DL_CONF_CHANGE",
        GPRS,
        gprs::DL_CONF_CHANGE_NOTE,
        W_FRAME,
        F_GPRS_NOTE,
        "survey:dsp",
    ),
    on(
        "E9/01 open",
        MIDI,
        midi::answer(midi::OPEN),
        W_PLAYER_WAITS,
        F_MIDI,
        "survey:dsp",
    ),
    on(
        "E9/05 load",
        MIDI,
        midi::answer(midi::LOAD),
        W_PLAYER_WAITS,
        F_MIDI_HANDLE,
        "survey:dsp",
    ),
    on(
        "E9/07 play",
        MIDI,
        midi::answer(midi::PLAY),
        W_PLAYER_WAITS,
        F_MIDI_HANDLE,
        "survey:dsp",
    ),
    on(
        "E9/09 stop",
        MIDI,
        midi::answer(midi::STOP),
        W_PLAYER_WAITS,
        F_MIDI_HANDLE,
        "survey:dsp",
    ),
    on(
        "E9/0B",
        MIDI,
        midi::answer(midi::PAUSE),
        W_PLAYER_WAITS,
        F_MIDI_HANDLE,
        "survey:dsp",
    ),
    on(
        "E9/0D",
        MIDI,
        midi::answer(midi::RESUME),
        W_PLAYER_WAITS,
        F_MIDI_HANDLE,
        "survey:dsp",
    ),
    on(
        "E9/13 close",
        MIDI,
        midi::answer(midi::CLOSE),
        W_PLAYER_WAITS,
        F_MIDI,
        "survey:dsp",
    ),
    on(
        "E9/14 song ended",
        MIDI,
        midi::ENDED,
        W_PLAYER_WAITS,
        F_MIDI_END,
        "survey:dsp",
    ),
    on(
        "E9/17 light and vibra",
        MIDI,
        midi::LIGHT,
        W_PLAYER_WAITS,
        F_MIDI_LIGHT,
        "survey:firmware: 0x046E36",
    ),
    on(
        "E9/18 polyphony",
        MIDI,
        midi::POLYPHONY,
        W_PLAYER_WAITS,
        F_MIDI_POLYPHONY,
        "survey:firmware: phase 0",
    ),
    on(
        "E8/02 ready",
        SPEECH,
        speech::TRAIN_OK,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/03 not ready",
        SPEECH,
        speech::TRAIN_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:dsp",
    ),
    on(
        "E8/05 listening",
        SPEECH,
        speech::TRAIN_OK2,
        W_WORD,
        F_SPEECH_ACK,
        "survey:firmware: 0x839DCB",
    ),
    on(
        "E8/06 not listening",
        SPEECH,
        speech::TRAIN_FAIL2,
        W_WORD,
        F_SPEECH_CAUSE,
        "survey:firmware: 0x839DCB",
    ),
    on(
        "E8/08 word's bounds",
        SPEECH,
        speech::MODEL_INFO_OK,
        W_SPEECH_WAITS,
        F_SPEECH_BOUNDS,
        "survey:firmware: 0x839EE1",
    ),
    on(
        "E8/09 word refused",
        SPEECH,
        speech::MODEL_INFO_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_REFUSED,
        "survey:firmware: 0x839EE1",
    ),
    on(
        "E8/0B model",
        SPEECH,
        speech::MODEL_DATA,
        W_SPEECH_WAITS,
        F_SPEECH_MODEL,
        "survey:firmware: 0x839FFD",
    ),
    on(
        "E8/0D aborted",
        SPEECH,
        speech::ABORTED,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/0F models loaded",
        SPEECH,
        speech::LOADED,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:firmware: 0x83A175; survey:dsp",
    ),
    on(
        "E8/10 models refused",
        SPEECH,
        speech::LOAD_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:firmware: 0x83A175",
    ),
    on(
        "E8/12 recognising",
        SPEECH,
        speech::RECOGNISING,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:firmware: 0x83A3AB",
    ),
    on(
        "E8/13 not recognising",
        SPEECH,
        speech::RECOGNISE_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:firmware: 0x83A3AB",
    ),
    on(
        "E8/15 name heard",
        SPEECH,
        speech::RESULT_OK,
        W_SPEECH_WAITS,
        F_SPEECH_NAME,
        "survey:firmware: 0x83A4C1",
    ),
    on(
        "E8/16 name refused",
        SPEECH,
        speech::RESULT_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:firmware: 0x83A594",
    ),
    on(
        "E8/18 recognition ended",
        SPEECH,
        speech::RECOGNISE_ENDED,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:firmware: 0x83A5DE",
    ),
    on(
        "E8/1A record open",
        SPEECH,
        speech::RECORD_OK,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/1B record refused",
        SPEECH,
        speech::RECORD_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:dsp",
    ),
    on(
        "E8/1D frames",
        SPEECH,
        speech::RECORD_DATA,
        W_SPEECH_WAITS,
        F_SPEECH_FRAMES,
        "survey:dsp",
    ),
    on(
        "E8/1F record ended",
        SPEECH,
        speech::RECORD_ENDED,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/21 play open",
        SPEECH,
        speech::PLAY_OK,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/22 play refused",
        SPEECH,
        speech::PLAY_FAIL,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:dsp",
    ),
    on(
        "E8/24 playing",
        SPEECH,
        speech::PLAY_MORE,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/25 play error",
        SPEECH,
        speech::PLAY_ERROR,
        W_SPEECH_WAITS,
        F_SPEECH_CAUSE,
        "survey:dsp",
    ),
    on(
        "E8/27 frames taken",
        SPEECH,
        speech::PLAY_TAKEN,
        W_SPEECH_WAITS,
        F_SPEECH_TAKEN,
        "survey:dsp",
    ),
    on(
        "E8/2B play ended",
        SPEECH,
        speech::PLAY_ENDED,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "E8/2D prompt done",
        SPEECH,
        speech::PROMPT_DONE,
        W_SPEECH_WAITS,
        F_SPEECH_ACK,
        "survey:dsp",
    ),
    on(
        "F3/02 set-up answered",
        &[res::DSP_AUDIO],
        audio::SETUP_ANSWER,
        W_UNREAD,
        F_AUDIO_SETUP,
        "survey:firmware; survey:dsp",
    ),
];

/// The class of `MAP` named `name`.
#[must_use]
pub fn class(name: &str) -> Option<usize> {
    MAP.iter().position(|c| c.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_mdi::msg::alive;

    /// Whether `key` takes a record of resource `resource` and message id `id`.
    fn takes(key: Key, resource: u8, id: u8) -> bool {
        match key {
            Key::Msg { resources, msg } => msg == id && resources.contains(&resource),
            Key::Resource { resources } => resources.contains(&resource),
            Key::First => false,
        }
    }

    /// Every (resource, message id) this HLE posts has one class: the header's constants and the handlers' answers.
    #[test]
    fn every_record_the_hle_posts_has_one_class() {
        let mut posts: alloc::vec::Vec<(u8, u8)> = alloc::vec![
            (res::PN_ALIVE, alive::RESP),
            (res::DSP_CTRL, ctrl::CAL_RESP),
            (res::DSP_MIDI, midi::ENDED),
            (res::DSP_MIDI, midi::LIGHT),
            (res::DSP_MIDI, midi::POLYPHONY),
            (res::DSP_AUDIO, audio::SETUP_ANSWER),
        ];
        for id in [
            l1::RECEIVED_BLOCK,
            l1::RSSI_RESULTS,
            l1::RA_INFO,
            l1::BLOCK_REQUEST,
            l1::CHANNEL_CHANGED_CNF,
            l1::NO_PSW_FOUND,
            l1::ALL_RSSI_RESULTS,
            l1::PD_BLOCK_REQUEST,
        ] {
            posts.push((res::GSM_DSP_CS, id));
        }
        for id in [gprs::RECEIVED_BLOCK, gprs::DATA_SENT_STATUS, gprs::DL_CONF_CHANGE_NOTE] {
            posts.push((res::DSP_GPRS, id));
        }
        // the MIDI player's answers: the request's id + 1
        for req in [
            midi::OPEN,
            midi::LOAD,
            midi::PLAY,
            midi::STOP,
            midi::PAUSE,
            midi::RESUME,
            midi::CLOSE,
        ] {
            posts.push((res::DSP_MIDI, midi::answer(req)));
        }
        for id in [
            speech::TRAIN_OK,
            speech::TRAIN_FAIL,
            speech::MODEL_INFO_OK,
            speech::MODEL_INFO_FAIL,
            speech::MODEL_DATA,
            speech::ABORTED,
            speech::PROMPT_DONE,
            speech::RECORD_OK,
            speech::RECORD_FAIL,
            speech::RECORD_DATA,
            speech::RECORD_ENDED,
            speech::PLAY_OK,
            speech::PLAY_FAIL,
            speech::PLAY_MORE,
            speech::PLAY_ERROR,
            speech::PLAY_TAKEN,
            speech::PLAY_ENDED,
            speech::TRAIN_OK2,
            speech::TRAIN_FAIL2,
            speech::LOADED,
            speech::LOAD_FAIL,
            speech::RECOGNISING,
            speech::RECOGNISE_FAIL,
            speech::RESULT_OK,
            speech::RESULT_FAIL,
            speech::RECOGNISE_ENDED,
        ] {
            posts.push((res::DSP_SPEECH, id));
        }
        for (resource, id) in posts {
            let n = MAP.iter().filter(|c| takes(c.key, resource, id)).count();
            assert_eq!(n, 1, "{resource:02X}/{id:02X}");
        }
        // three layer-1 posts have no class: `Shadow` counts the model's as unmapped and the DSP's as extras of no
        // class. One given a class (with its fields' evidence) moves into the posts above: this list fails once one has
        // a class.
        let todo = [
            (res::GSM_DSP_CS, l1::PD_QUAL_MEAS_RESULT),
            (res::GSM_DSP_CS, l1::PD_CTRL_SENT_STATUS),
            (res::GSM_DSP_CS, l1::PD_CANCEL_CONFIG_CONF),
        ];
        for (resource, id) in todo {
            let n = MAP.iter().filter(|c| takes(c.key, resource, id)).count();
            assert_eq!(
                n, 0,
                "{resource:02X}/{id:02X} has a class now: move it into the posts above"
            );
        }
    }

    /// The map's rows are well-formed: one first-record class, names unique, a key never in two classes, every field
    /// inside a record the MCU could take, every compared field \[C\] or \[D\], every window with its reason.
    #[test]
    fn the_map_is_well_formed() {
        assert_eq!(MAP.iter().filter(|c| c.key == Key::First).count(), 1);
        for (i, c) in MAP.iter().enumerate() {
            assert!(!c.cite.is_empty() && !c.window.why.is_empty(), "{}", c.name);
            assert!(MAP[..i].iter().all(|d| d.name != c.name), "{}", c.name);
            // no record two classes could take: a message id on a resource once, a resource keyed alone in no other key
            for d in &MAP[..i] {
                let clash = match (c.key, d.key) {
                    (Key::Msg { resources, msg }, Key::Msg { resources: r2, msg: m2 }) => {
                        m2 == msg && resources.iter().any(|r| r2.contains(r))
                    }
                    (
                        Key::Resource { resources } | Key::Msg { resources, .. },
                        Key::Resource { resources: r2 } | Key::Msg { resources: r2, .. },
                    ) => resources.iter().any(|r| r2.contains(r)),
                    _ => false,
                };
                assert!(!clash, "{} and {}", c.name, d.name);
            }
            for f in c.fields {
                let end = usize::from(f.at) + usize::from(f.times.max(1) - 1) * usize::from(f.stride);
                assert!(end + usize::from(f.len) <= 2 * 250, "{} {}", c.name, f.name);
                if f.rule.compares() {
                    assert!(
                        matches!(f.tag, Tag::C | Tag::D),
                        "{} {}: compared, so measured",
                        c.name,
                        f.name
                    );
                } else {
                    assert!(!matches!(f.tag, Tag::C), "{} {}: learned, so a guess", c.name, f.name);
                }
                assert!(!f.cite.is_empty(), "{} {}", c.name, f.name);
            }
        }
        // the windows, in ticks at 26 MHz
        assert_eq!(W_DEVSYNC.ticks, 126_802_000);
        assert_eq!(W_ALIVE.ticks, 733_200_000);
        assert_eq!(W_CALIBRATION.ticks, 1_560_000_000);
        assert_eq!(W_FRAME.ticks, 120_000);
        assert_eq!(W_WORD.ticks, 127_400_000);
    }
}
