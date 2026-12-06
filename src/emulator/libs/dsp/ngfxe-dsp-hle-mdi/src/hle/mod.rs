// SPDX-License-Identifier: MPL-2.0

//! The DSP as the MCU sees it: GSM layer 1 behind the MDI. Every entry point keeps the recorded semantics, order and
//! integer arithmetic, and the output lines are the recorded ones byte for byte, but for the departures below.
//! Addresses in comments are 04.08's.
//!
//! **What is modelled.** The Lead3 runs Nokia's GSM layer 1; the MCU talks to it through the MDI mailbox in ISI records
//! (resource `0xF0`, `PN_GSM_DSP_CS`, for layer 1; PhoNet's own resources for the rest). This model is that firmware's
//! MCU-facing behaviour, derived from the unmodified MCU image: which requests it takes, what it answers, in what
//! layout and when. The DSP reaches the radio through the radio boundary ([`AirL2`](ngfxe_um::AirL2)), which the
//! virtual network serves: every record it posts has the cause the real DSP would have. Nothing is sent on a timer for
//! its own sake.
//!
//! **What is not**: the DSP's instruction stream (LLE mode's), RF, speech coding, ciphering, neighbour cells, HSCSD and
//! EOTD; GPRS is partial (packet transfer on one PDCH timeslot). `docs/reference/known-limitations.md#the-table`
//! carries the row `dsp_l1` and the back doors' rows.
//!
//! **Where it runs**: the device phase, after the SoC blocks' ticks (`docs/architecture/machine.md#the-step`), through
//! [`MailboxModel`]; the DSPMIF write hook inside the MCU's register access; the CTSI's registered event from the
//! CTSI's tick.
//!
//! **Quirks kept as recorded** (each fixed only as a golden move):
//! - a re-arm keeps MIDI playing, pending configurations, packet queues and the search list;
//! - the speech server's later answers and the MIDI song's end are not in [`HleDsp::tick_due`], so they are serviced
//!   only at frame boundaries or ring activity (up to 4.6 ms late, as the DSP's own `E8/1D` come on TDMA frames);
//! - the d2m ring's refusals for space are counted as the window's `m2d_full_rejects`;
//! - the SACCH's logical-channel code is the TCH/F's ([`lc::SACCH_TCH`]) on an SDCCH too, posted and taken, where the
//!   builds code the SDCCH's own ([`lc::SACCH_SDCCH`]).
//!
//! **Departures from the recorded behaviour** (each a golden move, to what the DSP's own code does):
//! - a stop (`E9/08`) of a playing song is followed by the song's end (`E9/14`), which the MIDI player waits for before
//!   it closes the synthesiser and takes another tune (`on_midi_stop`); the notes the synthesiser sent the mixer ahead
//!   are withdrawn;
//! - the synthesiser and the sound after it are the DSP's ([`Midi`], [`crate::synth`], [`crate::audio`]): the phone's
//!   instruments rendered slice by slice, the song's end reported with the DSP's checksum, the light and vibra channel
//!   (`E9/17`) and SP-MIDI's polyphony overflow (`E9/18`) reported, pause and resume (`E9/0A`, `E9/0C`) obeyed;
//! - the speech server (`E8`, [`Speech`]): the recorder, its player, voice tags and voice dialling in the DSP's layouts
//!   and timing;
//! - `PD_CANCEL_CONFIG_REQ` (`0x26`) drops the configurations waiting for their starting time and is answered (`0xA3`):
//!   after a TBF's T3192 the MAC waits for the answer before it requests a PDP context (`HleDsp::on_cancel_config`);
//! - `PD_QUAL_MEAS_REQ` (`0x24`) is answered (`0x82`): family B's MAC builds a downlink TBF's final PACKET DOWNLINK
//!   ACK/NACK only on the answer (`HleDsp::on_qual_meas`);
//! - two-phase access's single block is asked for with one `PD_BLOCK_REQUEST` before the configuration's confirmation
//!   (`HleDsp::single_block`), and a packet assignment's configuration ends the access burst's retry;
//! - every PH control block sent on the PDCH is reported with `PD_CTRL_SENT_STATUS` (`0x90`), which family B's MAC
//!   waits for before it takes the PACKET UPLINK ASSIGNMENT;
//! - `NMEAS_INSTRUCTIONS` (`0x11`) naming the serving cell reads its SYSTEM INFORMATION 13 (the next TC 4 block,
//!   `HleDsp::on_nmeas`): the MCU asks for it when the BCCH it read after a dedicated connection held none, and
//!   without it the phone has no GPRS after a short message (the operator's settings);
//! - a configuration held for its starting time does not move layer 1 when a timeslot move came meanwhile
//!   (`HleDsp::apply_configure`).
//!
//! **Parts**: this file holds the vocabulary ([`Mode`], [`Out`], [`SleepWiring`], [`HleDsp`], the limits and durations)
//! and the model's construction and wiring; `outbox`, `radio`, `l1_requests`, `servers`, `l1_frames`, `surface`,
//! `report` and `state` each add an `impl HleDsp`.
//!
//! The records' vocabulary (resources, message ids, layer 1's channel types and logical-channel codes) is
//! [`ngfxe_mdi::msg`].

use core::fmt::{self, Write};

use ngfxe_dsp::ports::{AirL2 as _, SleepPort as _, Tone, VoicePort as _, wave};
use ngfxe_dsp::{DspPorts, MailboxModel, MdiPort, Wiring};
use ngfxe_emu_core::{DspImpl, Leaf, ResultCode, Stream, visit::visit_fact};
use ngfxe_emu_state::Visitor;
use ngfxe_gsm::band;
use ngfxe_gsm::tdma::{self, DedKind, Mf51Slot};
use ngfxe_mdi::dspmif;
use ngfxe_mdi::msg::{self, l1, lc, res};
use ngfxe_mdi::{self as mdi, MdiResult, isi};
use ngfxe_um::{BLOCK_BYTES, L2Block, NOISE_DBM, UmBlock, UmChan};

use crate::audio::AudioServer;
use crate::midi::{self, Midi};
use crate::speech::{self, Peer, Speech};

mod l1_frames;
mod l1_requests;
mod outbox;
mod radio;
mod report;
mod servers;
mod state;
mod surface;

// --- the handshake: DSPMIF's start and bank word (`ngfxe_mdi::dspmif`), the rings ready ------------------------------

/// CTSI system-select bit 0: set by the MCU's `hw_mdi_reset` (04.08 `0x013572A6`) right after it zeroes the four ring
/// cursors \[C\]; the DSP does not use the rings before it.
pub const SS_MDI_READY: u16 = 0x0001;

/// `ALL_RSSI_RESULTS` records.
const RSSI_RECORDS: usize = 40;
/// ARFCNs per `SEARCH_LIST`.
pub const SEARCH_MAX: usize = 80;
/// `F2/03`'s count: sleep clocks.
const CAL_PERIODS: u64 = 65_536;
/// The GSM system clock the time server calibrates against.
const SYSCLK_HZ: u64 = 13_000_000;
/// `F3/00`: bit 0 of byte 1 starts the tone.
const TONE_ON: u8 = 0x01;
/// `F3/00`: four frequencies.
const TONE_FREQS: usize = 4;
/// A tone's level at the mixer's input as a share of the record's level, in Q15: the start-up beep's (988 Hz, level
/// `0x5FFF`) amplitude in LLE mode's `dsp` source, 0.0890 of the record's on 04.08 and 0.0889 on 03.10 \[C\]. Applied
/// to every tone's components alike \[S: the DSP's tone path shapes them by frequency through the mode's downlink
/// filter (`5`'s DTMF at 1336 Hz 0.215 and at 770 Hz 0.034 of the level on 04.08); HLE mode's one-level voice does
/// not\].
const TONE_GAIN_Q15: u32 = 2916;
/// SCC and RET are 20 bits (the model's sleep port's and the predictor's private one's).
pub(crate) const SCC_MASK: u32 = 0xF_FFFF;

/// The outbox.
pub const OUTBOX: usize = 16;
/// A record's bytes at most.
pub const MSG_MAX: usize = 180;
/// FACCH frames PH queued ahead of the air.
const FACCH_Q: usize = 4;
/// Uplink radio blocks PH has handed.
const PDCH_Q: usize = 4;
/// RLC data blocks the RLC has handed.
const GPRS_Q: usize = 4;
/// Configurations awaiting their start.
const CFG_PEND: usize = 2;

// [S] durations: nothing in the MCU times these (20 ms and 250 ms both work).
/// Release to "ready for the MDI".
const BOOT_MS: u64 = 100;
/// PhoNet answers from a DSP task.
const PROBE_REPLY_MS: u64 = 5;
/// Power measurements per TDMA frame.
const MEAS_PER_FRAME: u64 = 6;
/// Greater than the 11-frame FCCH gap of a 51-multiframe.
const FCCH_WINDOW_FRAMES: u32 = 12;
/// `BLOCK_REQUEST` ahead of an uplink block.
const UL_REQ_LEAD_FRAMES: i64 = 8;

/// Quarter bits in a TDMA frame (45.002 §5.2.1; PH counts timeslot shifts in these, 625 a slot, `0x0151B524`).
const QB_PER_FRAME: u32 = 5000;
/// Quarter bits a timeslot (156.25 bits).
const QB_PER_TS: u32 = 625;

// The registered wake-ups: the paging rule [D], the other two [S].
/// Up a frame before a paging block.
const WAKE_LEAD_FRAMES: u32 = 1;
/// Busy: its 51-frame multiframe.
const BUSY_WAKE_FRAMES: u32 = 51;
/// Nothing asked: the longest paging cycle a cell can set (`BS_PA_MFRMS` = 9), 2.12 s.
const IDLE_WAKE_FRAMES: u32 = 9 * 51;

/// The starting time counts FN mod this.
const ST_MODULUS: u32 = 42_432;
/// 44.018 §10.5.2.38: within 32,024 frames ahead.
const ST_AHEAD_MAX: u32 = 32_024;

/// A band scan's carriers at most.
const SCAN_CAP: usize = 1100;

/// What layer 1 is doing, as the MCU asked for it (a 4-byte enum on the wire).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u32)]
pub enum Mode {
    /// Nothing asked.
    #[default]
    Idle = 0,
    /// FCCH/SCH search down a list.
    Search = 1,
    /// On a cell's TS0: BCCH, CCCH, RACH.
    Camp = 2,
    /// On an SDCCH/8 or a TCH/F, and its SACCH.
    Dedicated = 3,
    /// Packet transfer on a PDCH.
    Packet = 4,
}

impl ngfxe_emu_state::Wire<u32> for Mode {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Self> {
        Some(match w {
            0 => Mode::Idle,
            1 => Mode::Search,
            2 => Mode::Camp,
            3 => Mode::Dedicated,
            4 => Mode::Packet,
            _ => return None,
        })
    }
}

/// A record with the tick the DSP has it ready.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Out {
    /// Machine tick.
    pub due: u64,
    /// Bytes; 0 = a free slot.
    pub len: u32,
    /// Post order among equal `due`.
    pub seq: u32,
    /// The record; bytes past `len` keep what an earlier record left (saved whole, as recorded).
    pub msg: [u8; MSG_MAX],
}

impl Default for Out {
    fn default() -> Self {
        Out {
            due: 0,
            len: 0,
            seq: 0,
            msg: [0; MSG_MAX],
        }
    }
}

/// The CTSI sleep controller's ratio, as the sleep port carries it (machine ticks per sleep clock, exact —
/// 26,000,000 / 32,768 on the phones), and whether a controller is attached at all.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SleepWiring {
    /// The controller's `read_scc`/`write_ret` are wired.
    pub attached: bool,
    /// Machine ticks, the ratio's numerator.
    pub sc_ticks_num: u64,
    /// Sleep clocks, its denominator.
    pub sc_ticks_den: u32,
}

/// The DSP's GSM layer 1 behind the MDI.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct HleDsp {
    // build facts
    machine_hz: u64,
    ticks_per_ms: u64,
    ticks_per_frame: u64,

    // boot and the PhoNet presence
    /// Released by `0x0AA9`.
    pub armed: bool,
    /// Its boot time has passed.
    booted: bool,
    /// Its presence was announced.
    pub announced: bool,
    armed_at: u64,
    expect_head: u16,
    /// The last bank-ownership word.
    pub bank: u16,
    /// Whether one was ever written.
    pub bank_written: bool,

    // the d2m outbox
    out: [Out; OUTBOX],
    out_seq: u32,
    /// Earliest work: outbox or frame.
    pub next_due: u64,

    // the TDMA timebase
    fn_k: u32,
    qb_pos: u32,
    frame_next: u64,

    // layer 1
    /// What layer 1 does.
    pub mode: Mode,
    l1_obj_mcu: u8,
    l1_obj_dsp: u8,
    search: [u16; SEARCH_MAX],
    search_n: u32,
    search_i: u32,
    search_frames: u32,
    /// The cell layer 1 is on.
    serv_arfcn: u16,
    serv_bsic: u8,
    /// Reading the BCCH, as configured.
    pub rx_bcch: bool,
    own_bcch: bool,
    /// The serving cell's SYSTEM INFORMATION 13 asked for (`NMEAS_INSTRUCTIONS`, [`Self::on_nmeas`]): the next BCCH
    /// norm block of TC 4 is read.
    si13_read: bool,
    /// Reading every CCCH block.
    rx_ccch_all: bool,
    rx_ccch_blk: i8,
    pag_period: u8,
    pag_phase: u8,
    rach_pending: bool,
    rach_from_fn: bool,
    rach_ra: u8,
    rach_fn16: u16,
    rach_wait: u32,
    /// The dedicated channel's type, CHANNEL_CONFIGURE byte 7: 0x80 an SDCCH/8, 0x2F a TCH/F.
    ded_type: u8,
    ded_tn: u8,
    ded_sub: u8,
    ul_buf: [L2Block; 2],
    ul_valid: [bool; 2],
    facch_q: [L2Block; FACCH_Q],
    facch_n: u32,
    /// The PDCH's timeslot.
    pub pdch_tn: u8,
    pdch_tfi: u8,
    /// Byte 29 while a downlink TBF is held, else 0.
    pdch_dl_tbf: u8,
    pdch_q: [L2Block; PDCH_Q],
    /// Uplink radio blocks PH handed, waiting.
    pdch_n: u32,
    gprs_q: [L2Block; GPRS_Q],
    /// RLC data blocks the RLC handed, waiting.
    gprs_n: u32,
    pdch_grant: bool,
    /// The RLC has been asked for its first block.
    pdch_primed: bool,
    /// PDCH blocks received.
    pub pdch_dl: u32,
    /// PDCH blocks sent.
    pub pdch_ul: u32,
    /// The MS's USF seen: `0xA1` posted.
    pdch_usf: u32,
    /// Data blocks up (`DSP_GPRS 0x80`).
    gprs_dl: u32,
    /// Data blocks the RLC handed (`0x01`).
    gprs_down: u32,
    /// `DATA_SENT_STATUS` posted.
    gprs_req: u32,
    /// `DL_CONF_CHANGE_NOTE` posted.
    gprs_dl_notes: u32,
    cfg_pend: [[u8; 50]; CFG_PEND],
    /// Configurations waiting for their starting time.
    pub cfg_pend_n: u32,
    /// Configurations that waited.
    cfg_deferred: u32,
    cfg: [u8; 50],

    // the registered wake-up
    sleep: SleepWiring,
    ev_armed: bool,
    ev_due: bool,
    /// Machine tick of the registered wake-up.
    pub ev_at: u64,
    /// Its RET.
    ev_ret: u32,
    /// Wake-ups registered.
    pub n_ev_registered: u64,
    /// Wake-ups arrived.
    pub n_ev_arrived: u64,

    // the other servers
    cal_value: u32,
    /// Calibrations answered.
    pub cals: u32,
    /// Calibrations never ending (no sleep clock).
    pub cals_stalled: u32,
    /// Audio set-ups taken.
    pub audio_setups: u32,
    /// MIDI opens.
    midi_opens: u32,

    // the DSP's sound
    /// The mixer is wired with both of the DSP's sources taken ([`HleDsp::attach_audio`]): the DSP sounds.
    voices_wired: bool,
    audio_src: i32,
    tone_on: bool,
    /// Tones started.
    pub tones: u32,
    /// Tones ended.
    pub tone_offs: u32,
    midi_src: i32,
    /// The MIDI synthesiser.
    pub midi: Midi,
    midi_handle: u16,
    midi_robj: u8,
    midi_sobj: u8,
    /// Songs loaded.
    midi_loads: u32,
    /// Songs played.
    midi_plays: u32,
    /// Songs stopped.
    pub midi_stops: u32,
    /// Songs ended (`E9/14` posted).
    pub midi_ends: u32,
    /// Other MIDI requests.
    midi_other: u32,
    /// The speech functions.
    pub speech: Speech,
    /// The sound after the synthesiser: the audio server's set-up, family A's stages, v4's music path.
    pub audio_server: AudioServer,

    log: bool,

    // counters
    /// Releases.
    pub arms: u32,
    /// Announcements.
    pub hellos: u32,
    /// m2d records drained.
    pub drained: u32,
    /// d2m records posted.
    pub posted: u32,
    /// Records dropped (outbox full, too long, queues full).
    pub dropped: u32,
    /// Requests no handler takes.
    pub unhandled: u32,
    /// Requests taken and dropped on purpose.
    pub consumed: u32,
    /// `PN_ALIVE` probes answered.
    pub probes: u32,
    /// Scans.
    pub scans: u32,
    /// Search lists.
    searches: u32,
    /// SCHs found.
    sch_found: u32,
    /// Carriers with no FCCH.
    pub no_psw: u32,
    /// Configurations.
    configures: u32,
    /// Blocks up.
    blocks_up: u32,
    /// Measurements.
    pub meas: u32,
    /// Access bursts.
    pub rachs: u32,
    /// Block requests.
    block_reqs: u32,
    /// Blocks PH sent.
    pub sends: u32,
    /// Blocks on the air.
    blocks_down: u32,
    /// FACCH blocks stolen, up.
    pub facch_up: u32,
    /// FACCH blocks stolen, down.
    pub facch_down: u32,
    /// The last request's resource.
    last_res: u32,
    /// The last request's message id.
    last_msg: u32,
}

/// `x` truncated to a signed byte, as a `u8`.
const fn s8(x: i32) -> u8 {
    x as i8 as u8
}

/// A frame number as the records carry it: 24 bits, big-endian.
const fn fn24(f: u32) -> [u8; 3] {
    [(f >> 16) as u8, (f >> 8) as u8, f as u8]
}

/// A configuration's timeslots counted from its mask: at least 1.
const fn slot_count(mask: u8) -> u8 {
    match mask.count_ones() {
        0 => 1,
        n => n as u8,
    }
}

impl HleDsp {
    /// A DSP that has not been released, on a machine of `machine_hz` (0: 26 MHz); nothing attached. Boxed: the model
    /// is about 10 KiB.
    #[must_use]
    pub fn new(machine_hz: u64) -> alloc::boxed::Box<HleDsp> {
        let machine_hz = if machine_hz == 0 { 26_000_000 } else { machine_hz };
        let ticks_per_ms = if machine_hz / 1000 != 0 { machine_hz / 1000 } else { 1 };
        let ticks_per_frame = match tdma::ticks_per_frame(machine_hz) {
            0 => 1,
            t => t,
        };
        alloc::boxed::Box::new(HleDsp {
            machine_hz,
            ticks_per_ms,
            ticks_per_frame,
            armed: false,
            booted: false,
            announced: false,
            armed_at: 0,
            expect_head: 0,
            bank: 0,
            bank_written: false,
            out: [Out::default(); OUTBOX],
            out_seq: 0,
            next_due: u64::MAX,
            fn_k: 0,
            qb_pos: 0,
            frame_next: 0,
            mode: Mode::Idle,
            l1_obj_mcu: 0x03, // PH_TASK [C]
            l1_obj_dsp: 0x01,
            search: [0; SEARCH_MAX],
            search_n: 0,
            search_i: 0,
            search_frames: 0,
            serv_arfcn: 0,
            serv_bsic: 0,
            rx_bcch: false,
            own_bcch: false,
            si13_read: false,
            rx_ccch_all: false,
            rx_ccch_blk: -1,
            pag_period: 0,
            pag_phase: 0,
            rach_pending: false,
            rach_from_fn: false,
            rach_ra: 0,
            rach_fn16: 0,
            rach_wait: 0,
            ded_type: 0,
            ded_tn: 0,
            ded_sub: 0,
            ul_buf: [[0; BLOCK_BYTES]; 2],
            ul_valid: [false; 2],
            facch_q: [[0; BLOCK_BYTES]; FACCH_Q],
            facch_n: 0,
            pdch_tn: 0,
            pdch_tfi: 0,
            pdch_dl_tbf: 0,
            pdch_q: [[0; BLOCK_BYTES]; PDCH_Q],
            pdch_n: 0,
            gprs_q: [[0; BLOCK_BYTES]; GPRS_Q],
            gprs_n: 0,
            pdch_grant: false,
            pdch_primed: false,
            pdch_dl: 0,
            pdch_ul: 0,
            pdch_usf: 0,
            gprs_dl: 0,
            gprs_down: 0,
            gprs_req: 0,
            gprs_dl_notes: 0,
            cfg_pend: [[0; 50]; CFG_PEND],
            cfg_pend_n: 0,
            cfg_deferred: 0,
            cfg: [0; 50],
            sleep: SleepWiring::default(),
            ev_armed: false,
            ev_due: false,
            ev_at: 0,
            ev_ret: 0,
            n_ev_registered: 0,
            n_ev_arrived: 0,
            cal_value: 0,
            cals: 0,
            cals_stalled: 0,
            audio_setups: 0,
            midi_opens: 0,
            voices_wired: false,
            audio_src: 0,
            tone_on: false,
            tones: 0,
            tone_offs: 0,
            midi_src: 0,
            midi: Midi::open(3, midi::VOICES, 4, machine_hz),
            midi_handle: 0,
            midi_robj: 0,
            midi_sobj: 0,
            midi_loads: 0,
            midi_plays: 0,
            midi_stops: 0,
            midi_ends: 0,
            midi_other: 0,
            speech: Speech::new(machine_hz),
            audio_server: AudioServer::default(),
            log: false,
            arms: 0,
            hellos: 0,
            drained: 0,
            posted: 0,
            dropped: 0,
            unhandled: 0,
            consumed: 0,
            probes: 0,
            scans: 0,
            searches: 0,
            sch_found: 0,
            no_psw: 0,
            configures: 0,
            blocks_up: 0,
            meas: 0,
            rachs: 0,
            block_reqs: 0,
            sends: 0,
            blocks_down: 0,
            facch_up: 0,
            facch_down: 0,
            last_res: 0,
            last_msg: 0,
        })
    }

    /// Connects the CTSI's sleep controller by its ratio, machine ticks per sleep clock (`None`: a machine without one,
    /// so no registered events). Its operations are the ports' [`SleepPort`](ngfxe_dsp::ports::SleepPort).
    pub fn attach_sleep(&mut self, ratio: Option<(u64, u32)>) {
        self.sleep = match ratio {
            Some((num, den)) => SleepWiring {
                attached: true,
                sc_ticks_num: num,
                sc_ticks_den: den,
            },
            None => SleepWiring::default(),
        };
    }

    /// What the DSP plays through the mixer: its tones on the first source, its MIDI synthesiser on the second (the
    /// runner takes the sources once, so a reset keeps them); `None`: the DSP is silent. Forgets the tone in progress.
    pub fn attach_audio(&mut self, sources: Option<(u32, u32)>) {
        // the `dsp` section states the sources as the runner's i32s, -1 for none (`state`)
        let (src, midi_src) = sources.map_or((-1, -1), |(s, m)| (s.cast_signed(), m.cast_signed()));
        self.wire_audio(sources.is_some() && src >= 0 && midi_src >= 0, src, midi_src);
    }

    /// The wiring [`HleDsp::attach_audio`] sets, as the section states it.
    fn wire_audio(&mut self, present: bool, src: i32, midi_src: i32) {
        self.voices_wired = present;
        self.audio_src = src;
        self.midi_src = midi_src;
        self.tone_on = false;
    }

    /// Prints the MDI dialogue (`--dsp-log`): the `DSP m2d`/`DSP d2m` lines, on stdout through the ports' effects.
    pub fn set_log(&mut self, on: bool) {
        self.log = on;
    }

    /// The sleep controller's wiring.
    #[must_use]
    pub const fn sleep_wiring(&self) -> SleepWiring {
        self.sleep
    }

    /// The records waiting in the outbox, each with its due tick, in the order they will be posted (due, then queued).
    /// `Shadow`'s predictor hands them to its comparator when a run ends before they are due ([`crate::predict`]).
    #[must_use]
    pub fn queued(&self) -> alloc::vec::Vec<(u64, &[u8])> {
        let mut v: alloc::vec::Vec<&Out> = self.out.iter().filter(|o| o.len != 0).collect();
        v.sort_by_key(|o| (o.due, o.seq));
        v.into_iter().map(|o| (o.due, &o.msg[..o.len as usize])).collect()
    }

    /// The UPP's reset reaches the DSP: silence at `now`, then a fresh model with its wiring (the sleep controller's
    /// ratio, the mixer's sources, the log) attached again.
    pub fn power_reset<W: Wiring + ?Sized>(&mut self, now: u64, p: &mut DspPorts<'_, W>) {
        let (log, wired, src, midi_src, sleep) =
            (self.log, self.voices_wired, self.audio_src, self.midi_src, self.sleep);
        self.silence(now, p);
        *self = *HleDsp::new(self.machine_hz);
        self.sleep = sleep;
        self.wire_audio(wired, src, midi_src);
        self.log = log;
    }

    /// The model's sounds: the mixer's voices when the DSP has a mixer.
    fn voices<'p, W: Wiring + ?Sized>(&self, p: &'p mut DspPorts<'_, W>) -> Option<&'p mut W::Voices> {
        if self.voices_wired {
            p.voices.as_deref_mut()
        } else {
            None
        }
    }
}
