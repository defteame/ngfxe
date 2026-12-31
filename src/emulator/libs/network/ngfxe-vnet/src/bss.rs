// SPDX-License-Identifier: MPL-2.0

//! The BTS and BSC: what the cell transmits and does with what it receives. Layer 3 is `msc.rs` and `cc.rs`, the
//! service centre `smsc.rs`, the packet side `gprs.rs` and `gprs/`.

mod access;
mod dedicated;
mod paging;
mod radio;
mod sysinfo;

pub(crate) use paging::is_paging_block;
use paging::{paging_fill, paging_imsi};

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_bts::speech::{Codec, Speech};
use ngfxe_gsm::csn1::CsnWriter;
use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::l3::{PD_RR, rr};
use ngfxe_gsm::lapdm::{self, L3_MAX, Lapdm, LapdmEvent};
use ngfxe_gsm::sms::ADDR_MAX;
use ngfxe_gsm::tdma;
use ngfxe_um::{AirClock, AirL2, BLOCK_BYTES, Cs, L2Block, NOISE_DBM, PdchBlock, UmBlock, UmChan};

use crate::clock::Given;
use crate::gprs::Gprs;
use crate::host::HostEv;
use crate::smsc::{FromPhone, HeldSms, SMS_Q};
use crate::{CStr, Effects, Hex, inc, vlog, vout};
use crate::{Internet, VnetCell};

/// **\[S\]** Frames between an access burst and its access grant on the CCCH: a BSC's processing time, well inside
/// T3126.
const BSC_ASSIGN_DELAY_FRAMES: i64 = 8;
/// Downlink blocks after which a released connection whose MS sends no DISC is freed (of the order of 44.018's
/// T3109).
const RELEASE_GUARD_BLOCKS: u32 = 20;
/// **\[S\]** Downlink blocks a request of the phone's waits at most for the end of the text on its way
/// ([`Dedicated::request_waits`]): 8.0 s, about half of the phone's own wait for the answer (24.008's T3230, 15 s).
const REQUEST_WAIT_BLOCKS: u32 = 34;
/// The same beside a call, in SACCH blocks (0.48 s each): 9.6 s, as a text takes longer there.
const BESIDE_REQUEST_BLOCKS: u32 = 20;
/// **\[S\]** SACCH blocks a text beside a call takes at most: 45 s, as long as a phone waits at most for the answer to
/// one of its own (24.011 §10, TR1M).
const BESIDE_TEXT_BLOCKS: u32 = 94;
/// [`Dedicated::sacch_n`]'s flag for a short message's frame in the SACCH's last downlink block.
const SACCH_SHORT_MESSAGE: u32 = 1 << 31;

/// The cell's CCCH, as its SI3 Control Channel Description says (44.018 10.5.2.11): one non-combined CCCH on TS0, nine
/// blocks a multiframe (45.002 §6.5.1), of which `BS_AG_BLKS_RES` are kept for access grants, and a paging cycle of
/// `BS_PA_MFRMS` multiframes.
const CELL_CCCH_BLOCKS: u32 = 9;
const CELL_AG_BLKS: u32 = 1;
const CELL_PA_MFRMS: u32 = 2;

/// Access grants waiting for a CCCH block.
pub(crate) const AGCH_Q: usize = 4;
/// SDCCH/8 subchannels.
pub const SUBCH: usize = 8;
/// Dedicated channels: the SDCCH/8 subchannels and the TCH/F.
pub const DED: usize = SUBCH + 1;
/// Host events in a script.
pub const HOST_MAX: usize = 16;
/// **\[S\]** Paging occasions used before a page for a message is given up (on a real network T3113 and the operator's
/// policy decide); eight covers a handset that misses a few, and the service centre tries again later.
pub const PAGE_TRIES: u32 = 8;
/// **\[S\]** The same for a call, which nobody tries again: as many as 15 s hold, one a paging cycle (a TDMA frame is
/// 60/13 ms). 44.018 §3.3.2.3 has the network repeat the page when T3113 expires and leaves the timer's value and the
/// number of attempts to it; the 15 s are the least that 23.018 §7.2.3.1 gives a network's paging where it comes before
/// the roaming number, the lower limit of 29.002 §17.1.2's timer m.
pub const CALL_PAGE_TRIES: u32 = 15_000 * 13 / (60 * 51 * CELL_PA_MFRMS);

/// A dedicated channel's kind, saved as a `u8`: SDCCH/8 (combination VII).
pub const CHAN_SDCCH8: u8 = 0;
/// The TCH/F (combination I).
pub const CHAN_TCHF: u8 = 1;

/// Declares an enum saved as `u32` with its wire form ([`Wire`](ngfxe_emu_state::Wire)); a load refuses a value that
/// names no variant.
macro_rules! u32_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:expr,)* }) => {
        $(#[$m])*
        #[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
        #[repr(u32)]
        pub enum $name {
            #[default]
            $($(#[$vm])* $v = $n,)*
        }
        impl ngfxe_emu_state::Wire<u32> for $name {
            fn to_wire(&self) -> u32 {
                *self as u32
            }
            fn from_wire(w: u32) -> Option<Self> {
                match w {
                    $($n => Some(Self::$v),)*
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use u32_enum;

u32_enum! {
    /// What the MSC waits for on a connection.
    Wait {
        /// Nothing.
        None = 0,
        /// AUTHENTICATION REQUEST sent.
        AuthResp = 1,
        /// CHANNEL RELEASE queued: the MS disconnects.
        Release = 2,
    }
}

u32_enum! {
    /// Why the connection exists: what the MSC does once the MS is known.
    Purpose {
        /// An MS-originated request decides.
        None = 0,
        /// It answered paging for a short message.
        MtSms = 1,
        /// CM service request, short message.
        MoSms = 2,
        /// It answered paging for a call.
        MtCall = 3,
        /// CM service request, a call.
        MoCall = 4,
        /// CM service request, the subscriber's services (`services.rs`).
        MoService = 5,
        /// It answered paging for a service message.
        MtService = 6,
    }
}

u32_enum! {
    /// The call in the network's states (24.008 §5.1.2.2).
    CallState {
        /// N0.
        Null = 0,
        /// N1 call initiated: service accepted, the MS's SETUP to come.
        MoInitiated = 1,
        /// A call for the subscriber: paging.
        MtPaging = 2,
        /// N6 call present: SETUP sent.
        MtPresent = 3,
        /// N9 MT call confirmed.
        MtConfirmed = 4,
        /// N7 call received: the phone rings.
        MtReceived = 5,
        /// N3 MO call proceeding.
        MoProceeding = 6,
        /// N4 call delivered: the far end rings.
        MoDelivered = 7,
        /// N8 connect indication: CONNECT sent.
        ConnectInd = 8,
        /// N10.
        Active = 9,
        /// N12 disconnect indication: DISCONNECT sent.
        Disconnect = 10,
        /// N19 release request: RELEASE sent.
        Release = 11,
    }
}

u32_enum! {
    /// A short-message transaction on the connection, 24.011 CP and RP.
    SmsState {
        /// None.
        Idle = 0,
        /// The network's SAPI 3 SABM, waiting for the UA.
        MtLink = 1,
        /// CP-DATA (RP-DATA) sent: the MS's CP-ACK.
        MtCpAck = 2,
        /// Then its CP-DATA carrying RP-ACK.
        MtRpAck = 3,
        /// Service accepted: the MS's CP-DATA (RP-DATA).
        MoData = 4,
        /// CP-DATA (RP-ACK) sent: the MS's CP-ACK.
        MoCpAck = 5,
    }
}

impl From<CallState> for ngfxe_emu_core::surface::Call {
    /// The call as a person sees it (CONNECT sent counts as active).
    fn from(s: CallState) -> Self {
        use ngfxe_emu_core::surface::Call;
        match s {
            CallState::MtPaging | CallState::MtPresent | CallState::MtConfirmed | CallState::MtReceived => {
                Call::Ringing
            }
            CallState::MoInitiated | CallState::MoProceeding | CallState::MoDelivered => Call::Calling,
            CallState::ConnectInd | CallState::Active => Call::Active,
            CallState::Disconnect | CallState::Release => Call::Clearing,
            CallState::Null => Call::None,
        }
    }
}

/// One dedicated channel and the connection on it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Dedicated {
    /// In use.
    pub active: bool,
    /// [`CHAN_SDCCH8`] or [`CHAN_TCHF`] (a `u8` in the layout).
    pub chan: u8,
    /// The timeslot.
    pub tn: u8,
    /// The SDCCH/8 subchannel; 0 on a TCH/F.
    pub sub: u8,
    /// The TCH/F the connection is being assigned to (its index); −1 = none (0 in a new network).
    pub moving_to: i32,
    /// The access burst.
    pub ra: u8,
    /// Its frame.
    pub rach_fn: u32,
    /// Downlink blocks with nothing to say on a released connection, or those a request has waited for a text; beside a
    /// call, the SACCH's since the text or that request began.
    pub idle_blocks: u32,
    /// SI5 and SI6 sent on the SACCH, by turns; its top bit is up when a short message's frame went after the last.
    pub sacch_n: u32,
    /// SAPI 0, SAPI 3.
    pub l2: [Lapdm; 2],
    /// What the MSC waits for.
    pub wait: Wait,
    /// The MS sent DISC on SAPI 0.
    pub disconnected: bool,
    /// The RAND of the authentication.
    pub rand: [u8; 16],
    /// The SRES the AuC expects.
    pub sres: [u8; 4],
    /// The MS gave an IMSI.
    pub has_imsi: bool,
    /// The IMSI the MS gave, as digits (NUL-terminated).
    pub imsi: [u8; 16],
    /// Why the connection exists.
    pub purpose: Purpose,
    /// The short-message transaction.
    pub sms: SmsState,
    /// The CP transaction identifier, flag included.
    pub sms_ti: u8,
    /// The RP message reference.
    pub sms_mr: u8,
}

impl Dedicated {
    /// Clears in place, both links' buffers included: every field zero but `moving_to`, −1.
    pub fn clear(&mut self) {
        self.active = false;
        self.chan = 0;
        self.tn = 0;
        self.sub = 0;
        self.moving_to = -1;
        self.ra = 0;
        self.rach_fn = 0;
        self.idle_blocks = 0;
        self.sacch_n = 0;
        for l in &mut self.l2 {
            *l = Lapdm::default();
        }
        self.wait = Wait::None;
        self.disconnected = false;
        self.rand.fill(0);
        self.sres.fill(0);
        self.has_imsi = false;
        self.imsi.fill(0);
        self.purpose = Purpose::None;
        self.sms = SmsState::Idle;
        self.sms_ti = 0;
        self.sms_mr = 0;
    }

    /// A text is on its way to the phone: its RP-DATA is sent, and its RP-ACK still to come.
    pub(crate) fn takes_text(&self) -> bool {
        matches!(self.sms, SmsState::MtCpAck | SmsState::MtRpAck)
    }

    /// A request of the phone's waits until the text on its way is over; [`Self::purpose`] names it already.
    pub(crate) fn request_waits(&self) -> bool {
        self.takes_text() && matches!(self.purpose, Purpose::MoSms | Purpose::MoCall | Purpose::MoService)
    }
}

/// The call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Call {
    /// The network's state.
    pub state: CallState,
    /// Mobile terminated.
    pub mt: bool,
    /// Transaction identifier value (0..6).
    pub ti: u8,
    /// Caller (MT) or called (MO) number, NUL-terminated.
    pub peer: [u8; ADDR_MAX + 2],
    /// The connection carrying it; −1 = none.
    pub ded: i32,
    /// MO: the tick the far end answers; 0 = never. In [`CallState::Release`]: the tick RELEASE goes to the phone; 0 = it
    /// has gone.
    pub answer_at: u64,
    /// The tick it became active.
    pub active_at: u64,
    /// The far end cleared during an assignment.
    pub hangup_pending: bool,
}

impl Call {
    /// No call: every field zero but `ded`, −1 (no connection), as [`Vnet::new`] and every clearing leave it.
    pub(crate) const NONE: Call = Call {
        state: CallState::Null,
        mt: false,
        ti: 0,
        peer: [0; ADDR_MAX + 2],
        ded: -1,
        answer_at: 0,
        active_at: 0,
        hangup_pending: false,
    };
}

impl Default for Call {
    /// Every field zero: note `ded` 0, where `Call::NONE` has −1.
    fn default() -> Self {
        Call {
            state: CallState::Null,
            mt: false,
            ti: 0,
            peer: [0; ADDR_MAX + 2],
            ded: 0,
            answer_at: 0,
            active_at: 0,
            hangup_pending: false,
        }
    }
}

/// The subscriber the network has met.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Subscriber {
    /// It registered (LOCATION UPDATING ACCEPT).
    pub registered: bool,
    /// Its IMSI, NUL-terminated.
    pub imsi: [u8; 16],
    /// Location updates accepted.
    pub lu_count: u32,
}

/// The virtual network. Build it with [`Vnet::new`]; drive it through [`AirL2`] and the host's entry points; save it
/// as the `net` section ([`SECTION`](crate::SECTION)).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Vnet {
    /// The cell (a build fact).
    pub cell: VnetCell,
    /// The machine clock (a build fact).
    pub machine_hz: u64,
    /// Ticks per TDMA frame (a build fact).
    pub ticks_per_frame: u64,

    /// Access grants waiting for a CCCH block.
    pub agch: [L2Block; AGCH_Q],
    /// Each grant's earliest frame.
    pub agch_not_before: [u32; AGCH_Q],
    /// Grants waiting.
    pub agch_n: u32,

    /// The dedicated channels: SDCCH/8 subchannels on `sdcch_tn` and the TCH/F on `tch_tn` (boxed: 43 KB).
    pub ded: Box<[Dedicated; DED]>,
    /// The subscriber.
    pub sub: Subscriber,
    /// The call.
    pub call: Call,
    /// The packet side (boxed: 8 KB).
    pub gprs: Box<Gprs>,
    /// The user plane above the SGSN's GMM ([`crate::gprs::user`]), saved in `net.ip` with a GPRS cell, not in `net`.
    pub user_plane: Box<crate::gprs::user::UserPlane>,

    /// The operator's over-the-air settings, with the internet option on (section `net.ota`).
    pub ota: Option<Box<crate::ota::Ota>>,
    /// The subscriber's services, with that option on (section `net.services`).
    pub services: Option<Box<crate::services::Services>>,
    /// The cell's broadcast texts, with that option on (section `net.broadcast`).
    pub broadcast: Option<Box<crate::broadcast::Broadcast>>,

    /// The service centre's short messages for the subscriber.
    pub mt: [HeldSms; SMS_Q],
    /// Messages held.
    pub mt_n: u32,
    /// A text the phone is sending in parts, for its line; never saved.
    pub(crate) mo: FromPhone,
    /// Paging occasions left to use; 0 = not paging.
    pub page_left: u32,
    /// When the phone registered from off, in machine ticks ([`crate::mms`]); never saved.
    pub(crate) registered_at: Option<u64>,
    /// The next RP message reference.
    pub rp_ref: u8,
    /// Not reachable for what the service centre holds (TS 23.040's MNRF, the HLR's flag): its page went unanswered,
    /// and its next contact alerts the service centre, which pages again.
    pub mnrf: bool,
    /// When the service centre next retries, in machine ticks (0: none waiting; [`SC_RETRY_S`](crate::SC_RETRY_S)).
    pub sc_retry_at: u64,
    /// Service centre retries since the subscriber was marked not reachable (at most 3); while the phone's refusal keeps a
    /// message, those since then, with `smsc`'s flags (`TEXT_KEPT` and on); or `smsc::SETTLING`: the wait is no retry's.
    pub sc_tries: u32,
    /// The phone's [`Handset::port_wait_s`](crate::ota::Handset::port_wait_s) (a build fact).
    pub port_wait_s: u8,

    /// The far end's built-in sounds (from the host, never saved) and speech source (a build fact); [`crate::farend`].
    pub far: Box<crate::farend::FarSounds>,

    /// The host's script (the run's input, never saved).
    pub host: [HostEv; HOST_MAX],
    /// Events in the script.
    pub host_n: u32,
    /// The next event to fire (derived on load from `host_through`).
    pub host_i: u32,
    /// One past the step the script was last pumped at (0: never): events below it have fired, and a restore resumes
    /// from it.
    pub host_through: u64,
    /// The frame clock's last reading, in ticks.
    pub now: u64,
    /// The frame clock as the run began, in ticks: [`Vnet::now`] at its first reading (0 from a boot, the restored
    /// clock from a snapshot), from which a given clock counts ([`crate::VnetCell::start_given`]). The run's input,
    /// not saved.
    pub run_from: Option<u64>,
    /// The times the host gave while the phone ran, in their order (the run's input, never saved).
    pub given: Vec<Given>,

    /// BCCH blocks sent.
    pub n_bcch: u32,
    /// CCCH blocks sent.
    pub n_ccch: u32,
    /// Access bursts received.
    pub n_rach: u32,
    /// Uplink blocks received.
    pub n_ul: u32,
    /// Dedicated downlink blocks sent.
    pub n_dl_ded: u32,
    /// SDCCH assignments.
    pub n_assign: u32,
    /// Location updates accepted.
    pub n_lu_accept: u32,
    /// Channel releases.
    pub n_release: u32,
    /// Pages sent.
    pub n_page: u32,
    /// Short messages delivered to the phone.
    pub n_sms_mt: u32,
    /// Short messages from the phone.
    pub n_sms_mo: u32,
    /// TCH/F assignments.
    pub n_tch_assign: u32,
    /// FACCH blocks sent.
    pub n_facch_dl: u32,
    /// FACCH blocks received.
    pub n_facch_ul: u32,
    /// Calls that became active.
    pub n_calls_active: u32,
    /// Calls for the phone given up since the network began, their page unanswered; never saved.
    pub(crate) calls_lost: u32,

    /// The speech codec the TCH/F is assigned, as the ASSIGNMENT COMMAND's channel mode names it
    /// ([`Codec::channel_mode`], 44.018 §10.5.2.6): version 1 full rate (the default), 2 enhanced full rate, 3 adaptive
    /// multi-rate with one codec mode ([`Codec::amr_set`]). A build fact from LLE mode's air settings
    /// ([`NetConfig::codec`], from `ngfxe_bts::AirConfig::codec`), not in `net`; HLE mode always assigns version 1.
    pub codec: Codec,
    /// The coding scheme of the PDCH's RLC data blocks both ways (45.003 §5.1), commanded in uplink assignments
    /// (CHANNEL_CODING_COMMAND). A build fact from LLE mode's air settings ([`NetConfig::cs`], from
    /// `ngfxe_bts::AirConfig::cs`), not in `net`: after a load it is the scheme `net.air` holds
    /// ([`ngfxe_bts::Network::set_coding`]). HLE mode, whose layer 1 exchanges 23-octet blocks, keeps CS-1. Control
    /// blocks are always CS-1.
    pub pdch_cs: Cs,
    /// The cell is on the air for the handset's radio ([`NetConfig::on_air`]): a build fact, not in `net`. With
    /// `--net off` the network still runs and saves its sections; the radio hears none of it.
    pub on_air: bool,

    /// Print the `VNET …` protocol trace ([`Lines::trace`]).
    pub(crate) log: bool,
    /// Print the host's `NET  …` lines ([`Lines::host`]).
    pub(crate) out: bool,
}

/// The network as its host reads it between steps ([`Vnet::status`]); borrowed, no allocation.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct NetStatus<'a> {
    /// The subscriber registered (a location update accepted).
    pub registered: bool,
    /// The cell's level at the handset, dBm.
    pub rxlev_dbm: i32,
    /// The cell's long name, up to the NUL.
    pub name: &'a [u8],
    /// The call's network state (as a person sees it: `ngfxe_emu_core::surface::Call::from`).
    pub call: CallState,
    /// The caller's or called number, up to the NUL.
    pub peer: &'a [u8],
    /// The tick the call became active (with no call, the last call's; 0 before any).
    pub active_at: u64,
    /// Whether the phone has that call on hold.
    pub held: bool,
    /// The other call beside it, with the subscriber's services.
    pub other: Option<OtherCall<'a>>,
    /// Calls for the phone given up since the network began, their page unanswered; one that goes on to a divert's
    /// number is none.
    pub calls_lost: u32,
    /// Whether the phone takes a position request ([`Vnet::position_to_ms`]), as its classmark says; `None` until it
    /// gave one, false without the subscriber's services.
    pub takes_positions: Option<bool>,
    /// Whether what is sent for the phone's programs now waits until they are up ([`Vnet::programs_wait`]).
    pub programs_wait: bool,
    /// Whether the phone has yet to hear a time the host gave while it ran
    /// ([`HostKind::Time`](ngfxe_emu_core::surface::HostKind::Time)).
    pub time_due: bool,
    /// Whether the phone has a data connection: a PDP context.
    pub data: bool,
    /// What became of the last one.
    pub position: crate::position::Fate,
}

/// The other of two calls, in [`NetStatus`].
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct OtherCall<'a> {
    /// Its network state.
    pub call: CallState,
    /// The caller's or called number, up to the NUL.
    pub peer: &'a [u8],
    /// Whether the phone has it on hold.
    pub held: bool,
}

/// What a network is built from ([`Vnet::new`]). The far end's speech (`--net speech=`) applies in both modes; the
/// codec and coding scheme come from LLE mode's air settings (HLE mode keeps full rate and CS-1).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct NetConfig {
    /// The cell.
    pub cell: VnetCell,
    /// The machine clock (0: 26 MHz).
    pub machine_hz: u64,
    /// Which lines it prints.
    pub lines: Lines,
    /// What a call's far end plays.
    pub speech: Speech,
    /// The speech codec a TCH/F is assigned ([`Vnet::codec`]).
    pub codec: Codec,
    /// The coding scheme of the PDCH's data blocks ([`Vnet::pdch_cs`]).
    pub cs: Cs,
    /// The cell is on the air ([`Vnet::on_air`]); false for `--net off`.
    pub on_air: bool,
    /// What the operator knows of the phone, for the settings it sends ([`crate::ota::Handset`]).
    pub handset: crate::ota::Handset,
}

impl NetConfig {
    /// `cell` on a machine at `machine_hz` (0: 26 MHz), as HLE mode builds it.
    #[must_use]
    pub const fn new(cell: VnetCell, machine_hz: u64) -> NetConfig {
        NetConfig {
            cell,
            machine_hz,
            lines: Lines {
                trace: false,
                host: false,
            },
            speech: Speech::Number,
            codec: Codec::Fr,
            cs: Cs::Cs1,
            on_air: true,
            handset: crate::ota::Handset {
                takes: None,
                poc: false,
                mail: false,
                stream: false,
                port_wait_s: 0,
                first_settings_s: 0,
                sync: false,
                sync_alone: false,
            },
        }
    }
}

/// Which of the network's lines are printed (wiring, never state).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Lines {
    /// The `VNET …` protocol trace and the IP network's trace (`--dsp-log`).
    pub trace: bool,
    /// The host's `NET  …` lines and the IP network's notes (unless `--quiet`).
    pub host: bool,
}

/// The services the operator's IP network offers, from the cell's options.
fn ip_services(cell: &VnetCell) -> ngfxe_ipnet::Services {
    ngfxe_ipnet::Services {
        internet: cell.internet == Internet::Host,
        content: cell.content,
        poc: cell.poc && cell.internet != Internet::Off,
        mms: cell.gprs && cell.internet != Internet::Off,
        relay: cell.relay && cell.gprs && cell.internet == Internet::Host,
        stream: cell.stream && cell.gprs && cell.internet != Internet::Off,
        mail: cell.mail && cell.gprs && cell.internet != Internet::Off,
        sync: cell.sync && cell.gprs && cell.internet != Internet::Off,
    }
}

/// Fills a B4-format block: the L2 pseudo length (44.006 §8.1.1, the L3 message's octets before its rest octets), the
/// message, then [`ngfxe_gsm::PAD`] padding.
pub(crate) fn b4(out: &mut L2Block, l3: &[u8], pseudo_len: u32) {
    out.fill(ngfxe_gsm::PAD);
    out[0] = ((pseudo_len << 2) | 0x01) as u8;
    out[1..1 + l3.len()].copy_from_slice(l3);
}

/// The fixed head of an IMMEDIATE ASSIGNMENT (44.018 §9.1.18), octets 0 to 10 of `m`: protocol discriminator and
/// message type; `mode`, the page mode with "dedicated mode or TBF"; the channel description (`chan`, the channel type
/// and timeslot, then TSC = BCC and the BCCH carrier, non-hopping); the request reference echoing an access burst
/// (`ra`, and its frame `fn_` as T1' T3 T2); timing advance 0; no mobile allocation. Each of the four assignments
/// (SDCCH, uplink TBF, single block, downlink TBF) writes its rest octets after it.
pub(crate) fn ia_head(m: &mut [u8], mode: u8, chan: u8, cell: &VnetCell, ra: u8, fn_: u32) {
    let (t1p, t3, t2) = ((fn_ / 1326) % 32, fn_ % 51, fn_ % 26);
    let a = cell.arfcn & 0x3FF;
    let tsc = cell.bsic & 7;
    m[..11].copy_from_slice(&[
        PD_RR,
        rr::IMMEDIATE_ASSIGNMENT,
        mode,
        chan,
        (tsc << 5) | (a >> 8) as u8,
        a as u8,
        ra,
        ((t1p << 3) | (t3 >> 3)) as u8,
        (((t3 & 7) << 5) | t2) as u8,
        0x00, // timing advance
        0x00, // mobile allocation: none
    ]);
}

impl Vnet {
    /// A network built from `c`: everything zero, the call's connection −1, each dedicated channel's `moving_to` 0.
    #[must_use]
    pub fn new(c: &NetConfig) -> Vnet {
        let cell = &c.cell;
        let machine_hz = if c.machine_hz != 0 { c.machine_hz } else { 26_000_000 };
        let ded: Vec<Dedicated> = (0..DED).map(|_| Dedicated::default()).collect();
        let Ok(ded) = <Box<[Dedicated; DED]>>::try_from(ded.into_boxed_slice()) else {
            unreachable!("DED channels were made")
        };
        let mut user_plane = Box::new(crate::gprs::user::UserPlane::new(
            machine_hz,
            cstr(&cell.name_long),
            ip_services(cell),
        ));
        user_plane.ip.set_output(c.lines.trace, c.lines.host);
        user_plane.multi = (cell.pdchs > 1).then(crate::gprs::multislot::Multi::default);
        // the streaming server's clip, in the mode the PDCH's scheme carries (`crate::stream`)
        if let Some(s) = user_plane.ip.stream_mut() {
            s.clip = crate::stream::clip_for(c.cs);
        }
        if let Some(s) = user_plane.ip.sync_mut() {
            s.by_pc = cell.sync_by_pc;
        }
        Vnet {
            cell: *cell,
            machine_hz,
            ticks_per_frame: tdma::ticks_per_frame(machine_hz),
            agch: [[0; BLOCK_BYTES]; AGCH_Q],
            agch_not_before: [0; AGCH_Q],
            agch_n: 0,
            ded,
            sub: Subscriber::default(),
            call: Call::NONE,
            gprs: Box::default(),
            ota: (cell.internet != Internet::Off).then(|| {
                Box::new(crate::ota::Ota::new(
                    cell.internet,
                    crate::ota::FORMAT,
                    c.handset,
                    cell.settings,
                ))
            }),
            services: cell.services.then(Box::default),
            broadcast: cell.broadcast.then(Box::default),
            user_plane,
            mt: [HeldSms::default(); SMS_Q],
            mt_n: 0,
            mo: FromPhone::default(),
            page_left: 0,
            registered_at: None,
            rp_ref: 0,
            mnrf: false,
            sc_retry_at: 0,
            sc_tries: 0,
            port_wait_s: c.handset.port_wait_s,
            far: Box::new(crate::farend::FarSounds::new(c.speech)),
            host: core::array::from_fn(|_| HostEv::default()),
            host_n: 0,
            host_i: 0,
            host_through: 0,
            now: 0,
            run_from: None,
            given: Vec::new(),
            n_bcch: 0,
            n_ccch: 0,
            n_rach: 0,
            n_ul: 0,
            n_dl_ded: 0,
            n_assign: 0,
            n_lu_accept: 0,
            n_release: 0,
            n_page: 0,
            n_sms_mt: 0,
            n_sms_mo: 0,
            n_tch_assign: 0,
            n_facch_dl: 0,
            n_facch_ul: 0,
            n_calls_active: 0,
            calls_lost: 0,
            codec: c.codec,
            pdch_cs: c.cs,
            on_air: c.on_air,
            log: c.lines.trace,
            out: c.lines.host,
        }
    }

    /// Goes on with the PDCH's data blocks in `cs`, the streaming server's clip in the mode it carries.
    pub(crate) fn goes_on_in(&mut self, cs: Cs) {
        if cs == self.pdch_cs {
            return;
        }
        self.pdch_cs = cs;
        if let Some(s) = self.user_plane.ip.stream_mut() {
            s.clip = crate::stream::clip_for(cs);
        }
    }

    /// Which lines the network and its IP network print ([`NetConfig::lines`]).
    #[must_use]
    pub fn lines(&self) -> Lines {
        Lines {
            trace: self.log,
            host: self.out,
        }
    }

    /// The network pump, every 4,096 steps (the runner's network cadence, item 17 of
    /// `docs/architecture/machine.md#the-step`; never while off): the host script's events due at `steps`, then the far
    /// end's timed actions (call control, the subscriber's services, the operator's network, the GPRS downlink, MMSC notifications, SMSC retries).
    pub fn pump(&mut self, fx: &mut Effects, steps: u64) {
        self.fire_script(fx, steps);
        self.cc_tick(fx);
        self.services_tick(fx);
        self.ggsn_poll(fx);
        self.mms_pump(fx);
        self.sc_pump(fx, steps);
    }

    /// `VNET <what>: <octets>`.
    pub(crate) fn log_hex(&self, fx: &mut Effects, what: &str, p: &[u8]) {
        vlog!(self, fx, "VNET {what}:{}", Hex(p));
    }

    /// The network as its host reads it ([`NetStatus`]).
    #[must_use]
    pub fn status(&self) -> NetStatus<'_> {
        NetStatus {
            registered: self.sub.registered,
            rxlev_dbm: self.cell.rxlev_dbm,
            name: cstr(&self.cell.name_long),
            call: self.call.state,
            peer: cstr(&self.call.peer),
            active_at: self.call.active_at,
            held: self.call_held(),
            other: self.other_status(),
            calls_lost: self.calls_lost,
            takes_positions: self.takes_positions(),
            programs_wait: self.programs_wait(),
            time_due: self.time_due(),
            data: self.user_plane.sm.any_active(),
            position: self
                .services
                .as_deref()
                .map_or_else(Default::default, |s| s.positions.fate),
        }
    }

    /// Writes the report lines the runner prints at the end of a run.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let c = &self.cell;
        writeln!(
            f,
            "vnet: cell {:03}-{:0w$} lac=0x{:04X} ci=0x{:04X} arfcn={} bsic={}  bcch={} ccch={} rach={} assign={} ul={} \
             dl-ded={} lu-accept={} release={}  subscriber {}{}",
            c.mcc,
            c.mnc,
            c.lac,
            c.ci,
            c.arfcn,
            c.bsic,
            self.n_bcch,
            self.n_ccch,
            self.n_rach,
            self.n_assign,
            self.n_ul,
            self.n_dl_ded,
            self.n_lu_accept,
            self.n_release,
            if self.sub.registered { "registered " } else { "none" },
            CStr(if self.sub.registered { &self.sub.imsi } else { b"" }),
            w = if c.mnc3 { 3 } else { 2 },
        )?;
        if self.n_page != 0 || self.n_sms_mt != 0 || self.n_sms_mo != 0 || self.mt_n != 0 {
            writeln!(
                f,
                "vnet: pages={} sms-to-phone={} (held {}) sms-from-phone={}",
                self.n_page, self.n_sms_mt, self.mt_n, self.n_sms_mo
            )?;
        }
        if self.n_tch_assign != 0 || self.call.state != CallState::Null {
            writeln!(
                f,
                "vnet: tch-assign={} facch dl={} ul={} calls-active={}  call state {}",
                self.n_tch_assign, self.n_facch_dl, self.n_facch_ul, self.n_calls_active, self.call.state as u32
            )?;
        }
        if c.gprs {
            self.gprs_report(f)?;
        }
        self.ota_report(f)?;
        self.broadcast_report(f)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_core::surface::Call as Seen;

    use super::*;

    /// Call states map to what a person sees; the status's texts end at their NULs.
    #[test]
    fn the_status_reads_as_the_host_sees_it() {
        assert_eq!(Seen::from(CallState::MtReceived), Seen::Ringing);
        assert_eq!(Seen::from(CallState::MoDelivered), Seen::Calling);
        assert_eq!(Seen::from(CallState::ConnectInd), Seen::Active);
        assert_eq!(Seen::from(CallState::Active), Seen::Active);
        assert_eq!(Seen::from(CallState::Release), Seen::Clearing);
        assert_eq!(Seen::from(CallState::Null), Seen::None);
        let mut n = Vnet::new(&NetConfig::new(VnetCell::default(), 26_000_000));
        n.call.peer[..9].copy_from_slice(b"Test\0junk");
        let s = n.status();
        assert_eq!((s.name, s.peer), (&b"ngfxe"[..], &b"Test"[..]));
        assert_eq!((s.registered, s.rxlev_dbm, s.call), (false, -62, CallState::Null));
    }
}
