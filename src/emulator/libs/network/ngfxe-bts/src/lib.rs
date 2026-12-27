// SPDX-License-Identifier: MPL-2.0

//! LLE mode's burst front end: a BTS scheduler coding every channel onto bursts and decoding the phone's, over a seeded
//! air. It is the network one layer below its unchanged L2/L3 engine (`ngfxe-vnet`'s, through [`Engine`]), and where
//! LLE mode meets the phone: at the radio interface, each downlink burst sent as the complex baseband samples the
//! phone's MFI hands its DSP, on the carrier and at the gain the firmware sets in the RF chip, and the samples the DSP
//! transmits heard by a reference receiver. HLE mode never builds it: its layer-1 model pulls the engine's blocks
//! through [`AirL2`] directly.
//!
//! ```text
//!   the L2/L3 engine (Vnet: BSC, MSC, SMSC, SGSN) ── AirL2::{dl, ul, rach, clock}, unchanged
//!        │ 23-octet blocks                          ▲ decoded blocks, the RA of an access burst
//!   45.003 coding (ngfxe_gsm::coding) ── Bts: the 45.002 scheduler, pushing every channel every block period
//!        │ AirBurst per (TN, FN), at the cell's level  ▲ AirBurst from the handset: bits
//!   the seeded channel (ngfxe_um::modem) ── Bts::receive: a receive window's samples
//! ```
//!
//! **Push, not pull.** The scheduler codes and sends every channel every block period, whether a handset listens or
//! not, so the engine's reactions to being read (paging tries, access grants, LAPDm's T200, SI 5/SI 6 alternation,
//! GPRS block timers) run at the network's pace, as a BTS's do.
//!
//! | Timeslot ([`schedule`]) | Downlink | Uplink |
//! |---|---|---|
//! | 0 (combination IV) | FCCH, SCH (BSIC and reduced frame number, 45.003 §4.7), BCCH and nine CCCH blocks (xCCH coding, §4.1), a dummy burst in frame 50 | 8- or 11-bit access bursts, parity coloured with the BSIC ([`access`]); 8-bit ones to [`AirL2::rach`] |
//! | `sdcch_tn` (VII) | SDCCH/8 and SACCH/C8 blocks; dummy bursts for a subchannel with no block | blocks to [`AirL2::ul`] |
//! | `tch_tn` (I), while the TCH/F is up | FACCH/F blocks stealing traffic blocks, else the far end's speech ([`speech`]) as TCH/FS (§3.1), diagonally interleaved over eight bursts (§3.1.3) with stealing flags (§4.2.5); the SACCH/TF | deinterleaved: stolen blocks to [`AirL2::ul`], speech to the far end |
//! | `pdch_tn` (XIII, with GPRS), and the timeslots of `pdch_more` | radio blocks in CS-1 to CS-4 as the engine gives each ([`AirL2::pdch_dl`], 45.003 §5.1); dummy bursts in PTCCH frames | radio blocks in the scheme their stealing flags name, to [`AirL2::pdch_ul`] |
//! | the others | dummy bursts | — |
//!
//! Every normal burst carries the BCC's training sequence (45.002 §5.2.3; the network's assignments give TSC = BCC).
//!
//! **Up.** Uplink bursts come as bits, with no channel modelled \[S\], or as LLE mode's DSP's samples, whose bits the
//! reference receiver decides ([`uplink`]). A normal burst more than [`MAX_TSC_ERRORS`] bits off the BCC's training
//! sequence is dropped. A block is decoded at its last burst, or with erasures once its last frame has passed; only a
//! block that passes its check goes up.
//!
//! **The air.** Bursts go out at the cell's level, centred in its RXLEV class (`ngfxe_um::level`). [`Bts::receive`]
//! gives one window's burst through the seeded channel (`--net ber=`'s bit errors, the noise floor); [`Bts::hear`]
//! streams the carrier sample by sample for LLE mode's MFI ([`hear`]).
//!
//! **Time.** [`Bts::advance`] takes the machine tick; each frame boundary it passes sets the engine's clock
//! ([`AirL2::clock`], the network's only clock) and pushes that frame. [`Bts::next_due`] is when the next frame begins.
//!
//! **[`Network`]** is the port the assembly hands the handset's node in either mode: the engine, the call, the far end,
//! the network's sections and its report. The node reaches the world through the radio layer alone.
//!
//! `no_std` + `alloc`, integer arithmetic, no allocation on the steady path; the state is plain data, the channel's
//! generator in it ([`state`]).

#![no_std]

extern crate alloc;

pub mod access;
pub mod hear;
pub mod schedule;
pub mod speech;
pub mod state;
pub mod uplink;

pub use self::hear::Hearing;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::any::Any;
use core::fmt;

use ngfxe_emu_core::Leaf;
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_state::Visitor;
use ngfxe_gsm::burst::BITS;
use ngfxe_gsm::coding::interleave::{BURST, DiagonalRx, DiagonalTx, stolen};
use ngfxe_gsm::coding::pdtch::{self, Cs};
use ngfxe_gsm::coding::sch::{self, SchInfo};
use ngfxe_gsm::coding::{Soft, facch, tch_afs, tch_fs, xcch};
use ngfxe_gsm::tdma;
use ngfxe_um::burst::{AirBurst, Kind, Link, Slot};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::level;
use ngfxe_um::modem::channel::{Channel, flip_of_ppm};
use ngfxe_um::{AirL2, BLOCK_BYTES, L2Block, NOISE_DBM, PdchBlock, UmBlock, UmChan};

use ngfxe_emu_core::Effects;

use self::access::{Access, Refused};
use self::schedule::{Combination, Down, Up};
use self::speech::{Codec, FarEnd, FarForm, Frame, Plan, Speech};

/// The most training-sequence bit errors a normal burst may have and still be taken: set 1's sequences are at least
/// five bits apart (a test holds it), so two errors cannot turn one into another \[D\].
pub const MAX_TSC_ERRORS: u32 = 2;

/// The holder of the TCH/F's SACCH/TF block, whose four bursts are 26 frames apart.
const SACCH_TF: usize = 8;

/// Uplink blocks kept in the diagnostic log of what went to the engine (transient) \[S\].
pub const UL_LOG: usize = 64;

/// The holder of timeslot `tn`'s blocks: [`SACCH_TF`] on a TCH/F's timeslot (combination I, whose traffic groups use
/// `tn`), else `tn`. The uplink's gatherers are indexed alike.
fn holder(comb: Combination, tn: u8) -> usize {
    if comb == Combination::I {
        SACCH_TF
    } else {
        usize::from(tn)
    }
}

/// Appends `x` to a log of at most [`UL_LOG`], dropping the oldest.
fn keep_last<T>(log: &mut Vec<T>, x: T) {
    if log.len() == UL_LOG {
        log.remove(0);
    }
    log.push(x);
}

/// `N` copies of `v` on the heap, never on the stack.
fn boxed<T: Copy, const N: usize>(v: T) -> Box<[T; N]> {
    let b: Box<[T]> = alloc::vec![v; N].into_boxed_slice();
    match b.try_into() {
        Ok(a) => a,
        Err(_) => unreachable!("the vector holds N elements"),
    }
}

/// The cell as the burst front end reads it (build facts).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Layout {
    /// The BCCH carrier.
    pub arfcn: u16,
    /// NCC << 3 | BCC.
    pub bsic: u8,
    /// The timeslot of the SDCCH/8 (combination VII).
    pub sdcch_tn: u8,
    /// The timeslot of the TCH/F (combination I).
    pub tch_tn: u8,
    /// The timeslot of the PDCH (combination XIII), when the cell offers GPRS.
    pub pdch_tn: Option<u8>,
    /// The timeslots of the cell's further PDCHs, a bit each (TN0 the lowest); 0 on a cell with one.
    pub pdch_more: u8,
    /// The level at the handset, dBm (`--net rxlev=`).
    pub rxlev_dbm: i32,
    /// Machine ticks in a TDMA frame.
    pub ticks_per_frame: u64,
}

impl Layout {
    /// The channel combination on timeslot `tn`; a timeslot named twice takes the first of TS0, SDCCH/8, TCH/F, PDCH.
    #[must_use]
    pub fn combination(&self, tn: u8) -> Combination {
        if tn == 0 {
            Combination::Iv
        } else if tn == self.sdcch_tn {
            Combination::Vii
        } else if tn == self.tch_tn {
            Combination::I
        } else if Some(tn) == self.pdch_tn || (self.pdch_more >> (tn & 7)) & 1 != 0 {
            Combination::Xiii
        } else {
            Combination::None
        }
    }

    /// The training sequence code of the carrier's normal bursts: the BCC.
    #[must_use]
    pub const fn tsc(&self) -> u8 {
        self.bsic & 7
    }
}

/// The network behind the burst front end: the radio boundary, the cell's layout, and whether the TCH/F is up, which
/// [`AirL2::dl`] cannot tell (an up TCH/F with no FACCH block carries speech, a down one nothing).
pub trait Engine: AirL2 {
    /// The cell's layout.
    fn layout(&self) -> Layout;
    /// Whether the TCH/F on the layout's `tch_tn` carries a connection.
    fn tch_active(&self) -> bool;
    /// The far end's next speech frame in `codec` by the call's number (`--net speech=number`; the dial plan,
    /// `ngfxe-vnet`'s `farend`). The default is idle.
    fn far_frame(&mut self, fx: &mut Effects, codec: Codec) -> FarFrame {
        let _ = (fx, codec);
        FarFrame::Idle
    }
}

/// A far-end frame from [`Engine::far_frame`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::large_enum_variant,
    reason = "one frame a traffic block, made and taken at once: boxing it would allocate fifty times a second"
)]
pub enum FarFrame {
    /// This frame, in the channel's form.
    Frame(Frame),
    /// The echo: the frame the phone sent [`speech::ECHO_DELAY`] blocks earlier.
    Echo,
    /// The idle frame.
    Idle,
}

/// The network as the handset's node holds it, for the machine's life: the radio boundary (HLE mode's DSP calls
/// [`AirL2`] inside the MCU's mailbox writes, LLE mode's burst front end calls [`Engine`] in the device phase), the
/// call, the far end's plan and sounds (which the node gets from the host and hands on, or plays with the stand-in),
/// the state the node registers, and the report. The node reaches the world through it alone and names no network
/// crate.
///
/// The host's side (the script, the pump, the internet port, the relay, push-to-talk, the MMSC, Java apps sent over
/// the air) belongs to the assembly, which takes its own type back through `Any`.
pub trait Network: Engine + Any + Send {
    /// Whether the cell is on the air: false for `--net off`, where the network is still built and saves its sections
    /// but the radio hears nothing.
    fn on_air(&self) -> bool;

    /// Whether the call is connected both ways (the node's run-control event `call-active`).
    fn call_active(&self) -> bool;

    /// The machine tick the call became active (the last call's while none is; 0 before any): where the far end's
    /// sound starts.
    fn call_active_at(&self) -> u64;

    /// The far end's plan while the call is active under `--net speech=number` (the default); else `None`.
    fn far_plan(&self) -> Option<Plan>;

    /// Pushes onto `out` the SHA-256 of each built-in sound the plan needs in `form` and the network lacks. Asked as
    /// soon as the call has a number, so the host has given them by activation.
    fn far_wants(&self, form: FarForm, out: &mut Vec<[u8; 32]>);

    /// The host's answer to [`Network::far_wants`]: the sound `sha256` is `content`.
    fn far_give(&mut self, sha256: [u8; 32], content: &SoundContent);

    /// The content given as `sha256`, if it was.
    fn far_content(&self, sha256: &[u8; 32]) -> Option<&SoundContent>;

    /// Pushes onto `out` the sections the network has, in the order the node registers them: each a key for
    /// [`Network::visit_section`] and its leaf.
    fn sections(&self, out: &mut Vec<(u8, Leaf)>);

    /// Whether a snapshot may lack section `key`: one saved before the network had it restores with the section as a
    /// new network has it.
    fn may_lack(&self, key: u8) -> bool {
        let _ = key;
        false
    }

    /// Pushes onto `out` the sections of options the network is without that a snapshot may hold all the same: each a
    /// key for [`Network::visit_gone`] and its leaf. None by default.
    fn gone_sections(&self, out: &mut Vec<(u8, Leaf)>) {
        let _ = out;
    }

    /// A load gives the state of section `key` of [`Network::gone_sections`], every section the network has loaded: the
    /// network reads it to its end and ends what waits for the option.
    fn visit_gone(&mut self, key: u8, v: &mut dyn Visitor) {
        let _ = (key, v);
    }

    /// Visits the state of section `key`; an unknown key visits nothing.
    fn visit_section(&mut self, key: u8, v: &mut dyn Visitor);

    /// Goes on with the PDCH's data blocks in `cs`, the scheme of the snapshot just loaded ([`Bts::visit_with`]). The
    /// default does nothing: a network without packet data.
    fn set_coding(&mut self, cs: Cs) {
        let _ = cs;
    }

    /// The network as it stands, copied, for a radio that hears it ahead of the phone's; `None` where it cannot be.
    fn twin(&self) -> Option<Box<dyn Network>> {
        None
    }

    /// What the network is built of, as bytes, for a copy of it in a module of its own ([`Network::twin`] is one in
    /// this); its state follows by [`Network::visit_section`] and its sounds by [`Network::given`]. `None` where there
    /// can be none.
    fn facts(&self) -> Option<Vec<u8>> {
        None
    }

    /// Pushes onto `out` the sounds the host has given ([`Network::far_give`]).
    fn given(&self, out: &mut Vec<[u8; 32]>) {
        let _ = out;
    }

    /// Writes the report printed at the end of a run (the node's `vnet` part).
    ///
    /// # Errors
    ///
    /// The writer's.
    fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result;
}

/// The burst front end's settings, from the network options `ber`, `seed`, `speech`, `codec`, `cs` and `slots` (build
/// facts; a snapshot's `cs` and `slots` take their place when it is loaded, [`state`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AirConfig {
    /// Raw bit errors on the downlink's coded bits, parts per million (`--net ber=`, 0..=1,000,000); RXQUAL measures
    /// them.
    pub ber_ppm: u32,
    /// The channel's seed (`--net seed=`).
    pub seed: u64,
    /// The far end's speech (`--net speech=`).
    pub speech: Speech,
    /// The speech codec the network assigns (`--net codec=`); the node copies it to `ngfxe-vnet`'s `Vnet::codec`.
    pub codec: Codec,
    /// Thermal noise at the noise floor under every window (`ngfxe_um::level`'s model, item 4). Only tests turn it off.
    pub noise_floor: bool,
    /// The coding scheme of the PDCH's data blocks (`--net cs=`), for uplink assignments and downlink data blocks; the
    /// node copies it to `ngfxe-vnet`'s `Vnet::pdch_cs`.
    pub cs: Cs,
    /// The timeslots that carry packet data (`--net slots=`), 1 to 4; the assembly gives the cell of `ngfxe-vnet` as
    /// many, and the front end reads them from its [`Layout`].
    pub pdchs: u8,
}

impl Default for AirConfig {
    /// Each option's default, the noise floor on.
    fn default() -> Self {
        AirConfig {
            ber_ppm: 0,
            seed: 0,
            speech: Speech::Number,
            codec: Codec::Fr,
            noise_floor: true,
            cs: Cs::Cs1,
            pdchs: 1,
        }
    }
}

impl AirConfig {
    /// The settings as bytes, or from them, for a front end of the same in a module of its own ([`Network::facts`]).
    pub fn visit_facts(&mut self, v: &mut dyn Visitor) {
        v.u32(&mut self.ber_ppm);
        v.u64(&mut self.seed);
        let (mut speech, mut codec) = (self.speech as u8, self.codec.to_u8());
        let mut cs = Cs::ALL.iter().position(|c| *c == self.cs).unwrap_or(0) as u8;
        for b in [&mut speech, &mut codec, &mut cs] {
            v.u8(b);
        }
        v.bool(&mut self.noise_floor);
        match (
            Speech::from_u8(speech),
            Codec::from_u8(codec),
            Cs::ALL.get(usize::from(cs)),
        ) {
            (Some(s), Some(k), Some(c)) => (self.speech, self.codec, self.cs) = (s, k, *c),
            _ => v.fail(
                ngfxe_emu_core::ResultCode::ErrInval,
                alloc::format!("the air's speech {speech}, codec {codec}, coding {cs}"),
            ),
        }
    }
}

/// What a timeslot's bursts carry.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum Carried {
    /// Nothing: dummy bursts.
    #[default]
    Nothing = 0,
    /// An engine's block (a FACCH/F block, on a TCH/F).
    Block = 1,
    /// A speech frame (a TCH/F traffic group).
    Speech = 2,
}

/// A block on the air with its bursts' coded bits.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct OnAir {
    /// What the bursts carry.
    pub what: Carried,
    /// The block; its channel is `UmChan::None` for speech.
    pub block: UmBlock,
    /// The engine's octets (zero for speech and dummy bursts); a PDCH block's first 23.
    pub l2: L2Block,
    /// A PDCH block whole, in its coding scheme; the default on the other channels.
    pub pdch: PdchBlock,
    /// The four bursts' coded bits e(B, 0..115), stealing flags included.
    pub e: [[u8; BURST]; 4],
}

impl Default for OnAir {
    fn default() -> Self {
        OnAir {
            what: Carried::Nothing,
            block: UmBlock::default(),
            l2: [0; BLOCK_BYTES],
            pdch: PdchBlock::default(),
            e: [[0; BURST]; 4],
        }
    }
}

/// An uplink block being gathered, burst by burst.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Gather {
    /// A block is being gathered.
    pub(crate) live: bool,
    /// The block.
    pub(crate) block: UmBlock,
    /// The frame of its last burst.
    pub(crate) last: u32,
    /// Bit b: burst b came.
    pub(crate) have: u8,
    /// The bursts' coded bits.
    pub(crate) e: [[u8; BURST]; 4],
}

impl Gather {
    /// Gathering nothing.
    const EMPTY: Gather = Gather {
        live: false,
        block: UmBlock {
            arfcn: 0,
            tn: 0,
            chan: UmChan::None,
            sub: 0,
            frame: 0,
        },
        last: 0,
        have: 0,
        e: [[0; BURST]; 4],
    };

    /// Gathering `block`, its last burst in frame `last`: no burst yet.
    const fn begin(block: UmBlock, last: u32) -> Gather {
        Gather {
            live: true,
            block,
            last,
            have: 0,
            e: [[0; BURST]; 4],
        }
    }

    /// Burst `pos` in; true when it is the block's last (burst 3).
    fn put(&mut self, pos: u8, e: &[u8; BURST]) -> bool {
        self.e[usize::from(pos & 3)] = *e;
        self.have |= 1 << (pos & 3);
        pos == 3
    }

    /// The four bursts as soft bits, the missing ones erased.
    fn soft(&self) -> [[Soft; BURST]; 4] {
        core::array::from_fn(|b| {
            if self.have & (1 << b) != 0 {
                core::array::from_fn(|k| Soft::from_bit(self.e[b][k]))
            } else {
                [Soft::ERASED; BURST]
            }
        })
    }
}

/// The TCH/F's state.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Tch {
    /// The engine's connection was up at the last traffic group.
    pub(crate) active: bool,
    /// The downlink's diagonal interleaver.
    pub(crate) tx: DiagonalTx,
    /// The uplink's.
    pub(crate) rx: DiagonalRx,
    /// The uplink group being gathered.
    pub(crate) group: Gather,
    /// The first frame of the last uplink group pushed into the deinterleaver, where the block the next group completes
    /// began; `None` while the deinterleaver holds no first half.
    pub(crate) prev: Option<u32>,
}

impl Tch {
    const fn new(active: bool) -> Tch {
        Tch {
            active,
            tx: DiagonalTx::new(),
            rx: DiagonalRx::new(),
            group: Gather::EMPTY,
            prev: None,
        }
    }
}

/// The burst front end's counts, for its report.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct AirStats {
    /// Frames pushed.
    pub frames: u32,
    /// Engine blocks coded onto the downlink.
    pub dl_blocks: u32,
    /// FACCH/F blocks among them, stealing traffic blocks.
    pub dl_facch: u32,
    /// Speech frames coded onto the downlink.
    pub dl_speech: u32,
    /// Dummy bursts sent.
    pub dl_dummy: u32,
    /// Uplink bursts received.
    pub ul_bursts: u32,
    /// Uplink blocks decoded and handed to the engine.
    pub ul_blocks: u32,
    /// Uplink blocks that failed their check.
    pub ul_bad: u32,
    /// Uplink bursts not taken: another carrier, an unscheduled frame, a wrong training sequence or no access burst
    /// where one belongs.
    pub ul_lost: u32,
    /// 8-bit access bursts handed to the engine.
    pub rach: u32,
    /// 11-bit access bursts decoded; not handed up ([`AirL2::rach`] takes 8 bits).
    pub rach_11: u32,
    /// Access bursts coloured for another BSIC.
    pub rach_colour: u32,
    /// Uplink speech frames decoded (to the far end).
    pub ul_speech: u32,
    /// Uplink speech frames that failed their check.
    pub ul_speech_bad: u32,
    /// Uplink PDCH blocks in CS-2 to CS-4, also counted in `ul_blocks`; handed to [`AirL2::pdch_ul`], which a
    /// CS-1-only network does not take.
    pub ul_pdch_cs: u32,
    /// Downlink PDCH blocks in CS-2 to CS-4 (among `dl_blocks`).
    pub dl_pdch_cs: u32,
}

/// The burst front end: a BTS scheduler over an [`Engine`], with its bursts, uplink gatherers, far end and seeded
/// channel.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Bts {
    /// The settings (build facts).
    pub(crate) cfg: AirConfig,
    /// The cell's layout (build facts).
    pub(crate) layout: Layout,
    /// A frame has been pushed.
    pub(crate) started: bool,
    /// The machine frame count (tick / ticks per frame) of the next frame to push.
    pub(crate) next: u64,
    /// The frame on the air (FN).
    pub(crate) frame: u32,
    /// The block each timeslot's bursts carry; [`SACCH_TF`] the TCH/F's SACCH/TF (boxed: 4 KB).
    pub(crate) held: Box<[OnAir; 9]>,
    /// What each timeslot transmits in the frame on the air.
    pub(crate) air: [AirBurst; 8],
    /// The TCH/F.
    pub(crate) tch: Tch,
    /// The codec of the call a load brought, where the network assigns another by now: this call keeps it to its end.
    pub(crate) call_codec: Option<Codec>,
    /// The uplink blocks being gathered, per timeslot; [`SACCH_TF`] the TCH/F's SACCH/TF (boxed: 4 KB).
    pub(crate) gather: Box<[Gather; 9]>,
    /// The far end (boxed: 3 KB).
    pub(crate) far: Box<FarEnd>,
    /// The downlink's channel.
    pub(crate) channel: Channel,
    /// The last access burst's verdict.
    pub(crate) last_access: Option<Result<access::Decoded, Refused>>,
    /// The last burst heard on the uplink as samples (transient, [`uplink`]).
    pub(crate) last_up: Option<uplink::Heard>,
    /// The earliest and latest timing τ of the bursts heard as samples and taken (transient, [`uplink`]).
    pub(crate) up_timing: Option<(i32, i32)>,
    /// The last [`UL_LOG`] uplink blocks handed to the engine, oldest first (transient).
    pub(crate) ul_log: Vec<(UmBlock, L2Block)>,
    /// The last [`UL_LOG`] uplink PDCH blocks in CS-2 to CS-4 handed to the engine, oldest first (transient).
    pub(crate) ul_pdch_log: Vec<(UmBlock, PdchBlock)>,
    /// The counts.
    pub(crate) stats: AirStats,
}

impl Bts {
    /// A front end for `layout` with settings `cfg`; nothing is on the air until the first [`Bts::advance`].
    #[must_use]
    pub fn new(layout: &Layout, cfg: &AirConfig) -> Bts {
        let mut channel = Channel::new(cfg.seed);
        channel.flip = flip_of_ppm(cfg.ber_ppm);
        channel.ebn0_cdb = cfg
            .noise_floor
            .then(|| level::centre_cdbm(layout.rxlev_dbm) - 100 * NOISE_DBM);
        let slot = Slot {
            arfcn: layout.arfcn,
            ..Slot::default()
        };
        Bts {
            cfg: *cfg,
            layout: *layout,
            started: false,
            next: 0,
            frame: 0,
            held: boxed(OnAir::default()),
            air: core::array::from_fn(|tn| AirBurst::dummy(Slot { tn: tn as u8, ..slot })),
            tch: Tch::new(false),
            call_codec: None,
            gather: boxed(Gather::EMPTY),
            far: Box::new(FarEnd::new()),
            channel,
            last_access: None,
            last_up: None,
            up_timing: None,
            ul_log: Vec::new(),
            ul_pdch_log: Vec::new(),
            stats: AirStats::default(),
        }
    }

    /// The settings.
    #[must_use]
    pub const fn config(&self) -> &AirConfig {
        &self.cfg
    }

    /// The codec speech goes in: the one the network assigns ([`AirConfig::codec`]), or that of a call a load brought.
    #[must_use]
    pub fn codec(&self) -> Codec {
        self.call_codec.unwrap_or(self.cfg.codec)
    }

    /// The cell's layout.
    #[must_use]
    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The counts.
    #[must_use]
    pub const fn stats(&self) -> &AirStats {
        &self.stats
    }

    /// The far end, for [`FarEnd::push`]: tests push sequences through the node (`tests/tests/lle_codecs.rs`); a run
    /// cannot.
    pub fn far_end(&mut self) -> &mut FarEnd {
        &mut self.far
    }

    /// The last access burst's verdict: its content, or why it was refused.
    #[must_use]
    pub const fn last_access(&self) -> Option<Result<access::Decoded, Refused>> {
        self.last_access
    }

    /// The last [`UL_LOG`] uplink blocks handed to the engine, oldest first, each with its block (transient).
    #[must_use]
    pub fn uplink_log(&self) -> &[(UmBlock, L2Block)] {
        &self.ul_log
    }

    /// An uplink block handed to the engine, kept for [`Bts::uplink_log`].
    fn log_up(&mut self, b: &UmBlock, l2: &L2Block) {
        keep_last(&mut self.ul_log, (*b, *l2));
    }

    /// The last [`UL_LOG`] uplink PDCH blocks in CS-2 to CS-4 handed to the engine, oldest first (transient; CS-1
    /// blocks are in [`Bts::uplink_log`]).
    #[must_use]
    pub fn uplink_pdch_log(&self) -> &[(UmBlock, PdchBlock)] {
        &self.ul_pdch_log
    }

    /// The frame on the air; `None` before the first push.
    #[must_use]
    pub const fn frame(&self) -> Option<u32> {
        if self.started { Some(self.frame) } else { None }
    }

    /// The machine tick at which the next frame begins and must be pushed (the network's due time in LLE mode);
    /// `None` before the first [`Bts::advance`].
    #[must_use]
    pub const fn next_due(&self) -> Option<u64> {
        if self.started {
            Some(self.next.wrapping_mul(self.layout.ticks_per_frame))
        } else {
            None
        }
    }

    /// What timeslot `tn` transmits in the frame on the air.
    #[must_use]
    pub fn burst(&self, tn: u8) -> &AirBurst {
        &self.air[usize::from(tn & 7)]
    }

    /// The block timeslot `tn`'s bursts carry (on a TCH/F's timeslot, its traffic group).
    #[must_use]
    pub fn on_air(&self, tn: u8) -> &OnAir {
        &self.held[usize::from(tn & 7)]
    }

    /// Pushes every frame that begins at or before machine tick `now`: each sets the engine's clock to its start
    /// ([`AirL2::clock`]) and puts every timeslot's burst on the air, taking and coding a block at its first frame. The
    /// first call starts at the frame on the air at `now`.
    pub fn advance<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, now: u64) {
        let tpf = self.layout.ticks_per_frame.max(1);
        let k = now / tpf;
        if !self.started {
            self.next = k;
        }
        while self.next <= k {
            let c = net.clock(self.next.wrapping_mul(tpf));
            self.push(net, fx, c.frame);
            self.started = true;
            self.next += 1;
        }
    }

    /// Fills `out` with a receive window on carrier `arfcn`, timeslot `tn` of the frame on the air, in format `fmt`,
    /// its first sample `start` τ from the burst's nominal timing (`ngfxe_um::iq`): the burst through the channel, or
    /// on another carrier the noise floor alone. Returns the bits modulated (the burst's, with the injected errors), or
    /// `None` where there was no burst.
    pub fn receive(&mut self, arfcn: u16, tn: u8, fmt: &IqFormat, start: i32, out: &mut [Iq]) -> Option<[u8; BITS]> {
        if !self.started || arfcn != self.layout.arfcn {
            if self.cfg.noise_floor {
                self.channel.noise(fmt, 100 * NOISE_DBM, out);
            } else {
                out.fill(Iq::default());
            }
            return None;
        }
        let b = self.air[usize::from(tn & 7)];
        Some(self.channel.receive(&b, fmt, start, out))
    }

    /// Takes a burst the handset transmitted: an access burst is decoded at once, a block's burst gathered until the
    /// block's last, a traffic burst gathered into its group.
    pub fn uplink<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, b: &AirBurst) {
        inc(&mut self.stats.ul_bursts);
        let Slot { arfcn, tn, frame, .. } = b.slot;
        if !self.started || arfcn != self.layout.arfcn || tn > 7 {
            inc(&mut self.stats.ul_lost);
            return;
        }
        let comb = self.layout.combination(tn);
        match schedule::up(comb, tn, frame) {
            Up::Rach => self.on_access(net, fx, frame, &b.bits),
            Up::Block { chan, sub, pos, first } => {
                let Some(e) = self.normal_bits(&b.bits) else {
                    return;
                };
                let block = UmBlock {
                    arfcn,
                    tn,
                    chan,
                    sub,
                    frame: first,
                };
                self.gather_burst(net, fx, holder(comb, tn), comb, block, pos, &e);
            }
            Up::Traffic { pos, first } => {
                let Some(e) = self.normal_bits(&b.bits) else {
                    return;
                };
                self.traffic_burst(net, fx, tn, pos, first, &e);
            }
            Up::Ptcch | Up::Idle => inc(&mut self.stats.ul_lost),
        }
    }

    // --- the downlink ------------------------------------------------------------------------------------------------

    /// Frame `fn_`: decodes the uplink blocks whose time has passed, then puts every timeslot's burst on the air.
    fn push<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, fn_: u32) {
        self.frame = fn_;
        self.flush(net, fx, fn_);
        let (arfcn, tsc) = (self.layout.arfcn, self.layout.tsc());
        let power = level::centre_cdbm(self.layout.rxlev_dbm);
        for tn in 0..8u8 {
            let comb = self.layout.combination(tn);
            let slot = Slot {
                arfcn,
                tn,
                frame: fn_,
                link: Link::Downlink,
            };
            let down = schedule::down(comb, tn, fn_);
            // at a block's first burst, take the engine's block into its holder
            match down {
                Down::Block {
                    chan,
                    sub,
                    pos: 0,
                    first,
                } => {
                    let block = UmBlock {
                        arfcn,
                        tn,
                        chan,
                        sub,
                        frame: first,
                    };
                    self.load(net, fx, holder(comb, tn), block);
                }
                Down::Traffic { pos: 0, first } => self.load_traffic(net, fx, tn, first),
                _ => {}
            }
            let burst = self.burst_at(comb, tn, down, slot, tsc);
            if burst.kind == Kind::Dummy {
                inc(&mut self.stats.dl_dummy);
            }
            self.air[usize::from(tn)] = AirBurst {
                power_cdbm: power,
                ..burst
            };
        }
        inc(&mut self.stats.frames);
    }

    /// What timeslot `tn` transmits for the schedule's `down` in `slot`'s frame: FCCH, SCH, a burst of the held block,
    /// or a dummy burst. Reads only the holders, which [`Bts::push`] fills first.
    fn burst_at(&self, comb: Combination, tn: u8, down: Down, slot: Slot, tsc: u8) -> AirBurst {
        match down {
            Down::Fcch => AirBurst::frequency_correction(slot),
            Down::Sch => match SchInfo::at(self.layout.bsic, slot.frame) {
                Some(info) => AirBurst::synchronization(slot, &sch::encode(&info)),
                None => AirBurst::dummy(slot),
            },
            Down::Block { pos, first, .. } => self.burst_of(holder(comb, tn), pos, first, slot, tsc),
            Down::Traffic { pos, first } => self.burst_of(usize::from(tn), pos, first, slot, tsc),
            Down::Ptcch | Down::Idle => AirBurst::dummy(slot),
        }
    }

    /// Burst `pos` of the block in holder `h`, if that block began in `first`; a dummy burst otherwise.
    fn burst_of(&self, h: usize, pos: u8, first: u32, slot: Slot, tsc: u8) -> AirBurst {
        let o = &self.held[h];
        if o.what != Carried::Nothing && o.block.frame == first {
            AirBurst::normal(slot, &o.e[usize::from(pos & 3)], tsc)
        } else {
            AirBurst::dummy(slot)
        }
    }

    /// Takes the engine's block for `block` into holder `h`, coded as the SACCH (45.003 §4.1; the BCCH, CCCH and SDCCH
    /// alike, §4.4–§4.5, and a PDCH's CS-1 block with the same stealing flags, §5.1.1); a PDCH block in the scheme the
    /// engine gives it.
    fn load<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, h: usize, block: UmBlock) {
        if block.chan == UmChan::Pdch {
            return self.load_pdch(net, fx, h, block);
        }
        let mut l2 = [0u8; BLOCK_BYTES];
        let got = net.dl(fx, &block, &mut l2);
        let o = &mut self.held[h];
        o.block = block;
        if got {
            o.what = Carried::Block;
            o.l2 = l2;
            o.e = xcch::encode(&l2);
            inc(&mut self.stats.dl_blocks);
        } else {
            o.what = Carried::Nothing;
            o.l2 = [0; BLOCK_BYTES];
        }
    }

    /// [`Bts::load`] for a PDCH block, in the engine's scheme ([`AirL2::pdch_dl`]); CS-1 is coded as the SACCH.
    fn load_pdch<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, h: usize, block: UmBlock) {
        let mut blk = PdchBlock::default();
        let got = net.pdch_dl(fx, &block, &mut blk);
        let o = &mut self.held[h];
        o.block = block;
        if got {
            o.what = Carried::Block;
            o.l2.copy_from_slice(&blk.octets[..BLOCK_BYTES]);
            o.pdch = blk;
            if blk.cs == Cs::Cs1 {
                o.e = xcch::encode(&o.l2);
            } else {
                o.e = pdtch::encode(blk.cs, blk.as_slice());
                inc(&mut self.stats.dl_pdch_cs);
            }
            inc(&mut self.stats.dl_blocks);
        } else {
            o.what = Carried::Nothing;
            o.l2 = [0; BLOCK_BYTES];
            o.pdch = PdchBlock::default();
        }
    }

    /// Loads the TCH/F's traffic group beginning in `first`: while the TCH/F is up, the engine's FACCH/F block if it
    /// has one (stealing, 45.003 §4.2.5), else the far end's speech frame, through the diagonal interleaver; dummy
    /// bursts while it is down. The interleavers reset whenever the channel comes up or goes down.
    fn load_traffic<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, tn: u8, first: u32) {
        let active = net.tch_active();
        if active != self.tch.active {
            self.tch = Tch::new(active);
        }
        if !active {
            self.call_codec = None;
        }
        let block = UmBlock {
            arfcn: self.layout.arfcn,
            tn,
            chan: UmChan::Facch,
            sub: 0,
            frame: first,
        };
        let h = usize::from(tn);
        if !active {
            self.held[h] = OnAir {
                block,
                ..OnAir::default()
            };
            return;
        }
        let mut l2 = [0u8; BLOCK_BYTES];
        let stolen = net.dl(fx, &block, &mut l2);
        let c = if stolen {
            inc(&mut self.stats.dl_blocks);
            inc(&mut self.stats.dl_facch);
            facch::encode_coded(&l2)
        } else {
            inc(&mut self.stats.dl_speech);
            l2 = [0; BLOCK_BYTES];
            let index = schedule::group_index(first);
            // by the call's number: the engine's dial plan; an echo comes from the far end's ring
            let frame = if self.cfg.speech == Speech::Number {
                match net.far_frame(fx, self.codec()) {
                    FarFrame::Frame(f) => f,
                    FarFrame::Echo => self.far.echo(index),
                    FarFrame::Idle => speech::IDLE,
                }
            } else {
                self.far.next(self.cfg.speech, index)
            };
            match self.codec() {
                // TCH/AFS in the assignment's single codec mode, in-band data CODEC_MODE_1 (§3.9.4)
                Codec::Amr(mode) => tch_afs::encode_speech(mode, &frame[..mode.bits()], 0),
                Codec::Fr | Codec::Efr => tch_fs::encode(&frame),
            }
        };
        let e = self.tch.tx.push(&c, stolen);
        self.held[h] = OnAir {
            what: if stolen { Carried::Block } else { Carried::Speech },
            block: UmBlock {
                chan: if stolen { UmChan::Facch } else { UmChan::None },
                ..block
            },
            l2,
            pdch: PdchBlock::default(),
            e,
        };
    }

    // --- the uplink --------------------------------------------------------------------------------------------------

    /// A normal burst's 116 coded bits, if its training sequence is the BCC's to within [`MAX_TSC_ERRORS`].
    fn normal_bits(&mut self, bits: &[u8; BITS]) -> Option<[u8; BURST]> {
        let want = &ngfxe_gsm::burst::TSC[usize::from(self.layout.tsc())];
        let errors = bits[61..87].iter().zip(want).filter(|&(&a, &b)| a & 1 != b).count();
        if errors as u32 > MAX_TSC_ERRORS {
            inc(&mut self.stats.ul_lost);
            return None;
        }
        let mut e = [0u8; BURST];
        e[..58].copy_from_slice(&bits[3..61]);
        e[58..].copy_from_slice(&bits[87..145]);
        for b in &mut e {
            *b &= 1;
        }
        Some(e)
    }

    /// An access burst on TS0 in frame `fn_`; an 8-bit one coloured for this cell goes to the engine's RACH.
    fn on_access<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, fn_: u32, bits: &[u8; BITS]) {
        let verdict = access::decode(bits, self.layout.bsic);
        self.last_access = Some(verdict);
        match verdict {
            Ok(access::Decoded {
                access: Access::Eight(ra),
                ..
            }) => {
                inc(&mut self.stats.rach);
                net.rach(fx, self.layout.arfcn, fn_, ra);
            }
            Ok(access::Decoded {
                access: Access::Eleven(_),
                ..
            }) => inc(&mut self.stats.rach_11),
            Err(Refused::Colour { .. }) => inc(&mut self.stats.rach_colour),
            Err(Refused::NotAccess { .. }) => inc(&mut self.stats.ul_lost),
        }
    }

    /// Burst `pos` of uplink block `block` into gatherer `g`; a burst of another block first ends the one gathering.
    #[allow(clippy::too_many_arguments)]
    fn gather_burst<E: Engine + ?Sized>(
        &mut self,
        net: &mut E,
        fx: &mut Effects,
        g: usize,
        comb: Combination,
        block: UmBlock,
        pos: u8,
        e: &[u8; BURST],
    ) {
        if self.gather[g].live && self.gather[g].block != block {
            self.finish(net, fx, g);
        }
        let a = &mut self.gather[g];
        if !a.live {
            // a handset sends three timeslots after the downlink slot of the same number, so from timeslot 4 on a burst
            // ends no sooner than the next frame begins: such a block is given up a frame later
            let late = i64::from(u64::from(block.tn) + uplink::UPLINK_DELAY_SLOTS + 1 >= 8);
            let last = schedule::last_frame(comb, block.chan, block.frame);
            *a = Gather::begin(block, tdma::fn_add(last, late));
        }
        if a.put(pos, e) {
            self.finish(net, fx, g);
        }
    }

    /// Decodes gatherer `g`'s block, the missing bursts erased, and hands a good one to the engine.
    fn finish<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, g: usize) {
        let a = self.gather[g];
        self.gather[g].live = false;
        let rx = a.soft();
        let l2 = if a.block.chan == UmChan::Pdch {
            let d = pdtch::decode(&rx);
            match d.good() {
                Some(blk) if blk.cs == Cs::Cs1 => {
                    let mut l2 = [0u8; BLOCK_BYTES];
                    l2.copy_from_slice(&blk.octets[..BLOCK_BYTES]);
                    Some(l2)
                }
                Some(blk) => {
                    // CS-2 to CS-4: to the engine in its scheme
                    let pb = PdchBlock {
                        cs: blk.cs,
                        octets: blk.octets,
                    };
                    inc(&mut self.stats.ul_pdch_cs);
                    inc(&mut self.stats.ul_blocks);
                    keep_last(&mut self.ul_pdch_log, (a.block, pb));
                    net.pdch_ul(fx, &a.block, &pb);
                    return;
                }
                None => None,
            }
        } else {
            xcch::decode(&rx).good()
        };
        match l2 {
            Some(l2) => {
                inc(&mut self.stats.ul_blocks);
                self.log_up(&a.block, &l2);
                if a.block.chan == UmChan::Pdch {
                    net.pdch_ul(fx, &a.block, &PdchBlock::cs1(&l2));
                } else {
                    net.ul(fx, &a.block, &l2);
                }
            }
            None => inc(&mut self.stats.ul_bad),
        }
    }

    /// Burst `pos` of the uplink traffic group beginning in `first` on the TCH/F's timeslot `tn`.
    fn traffic_burst<E: Engine + ?Sized>(
        &mut self,
        net: &mut E,
        fx: &mut Effects,
        tn: u8,
        pos: u8,
        first: u32,
        e: &[u8; BURST],
    ) {
        if !self.tch.active {
            inc(&mut self.stats.ul_lost);
            return;
        }
        if self.tch.group.live && self.tch.group.block.frame != first {
            self.finish_group(net, fx);
        }
        let g = &mut self.tch.group;
        if !g.live {
            let block = UmBlock {
                arfcn: self.layout.arfcn,
                tn,
                chan: UmChan::Facch,
                sub: 0,
                frame: first,
            };
            *g = Gather::begin(block, tdma::fn_add(first, 3));
        }
        if g.put(pos, e) {
            self.finish_group(net, fx);
        }
    }

    /// Pushes the gathered traffic group into the diagonal deinterleaver. The block it completes (begun in the group
    /// before, if that was pushed) goes to the engine as a FACCH/F block when its stealing flags say so, else to the
    /// far end as speech. A group that does not follow the last one pushed resets the deinterleaver.
    fn finish_group<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects) {
        let g = self.tch.group;
        self.tch.group.live = false;
        let first = g.block.frame;
        let idx = schedule::group_index(first);
        let follows = self
            .tch
            .prev
            .is_some_and(|p| (schedule::group_index(p) + 1) % schedule::GROUPS == idx);
        if !follows {
            self.tch.rx = DiagonalRx::new();
            self.tch.prev = None;
        }
        let (c, flags) = self.tch.rx.push(&g.soft());
        let began = self.tch.prev.replace(first);
        let Some(began) = began else { return };
        if stolen(&flags) {
            match facch::decode_coded(&c).good() {
                Some(l2) => {
                    inc(&mut self.stats.ul_blocks);
                    let block = UmBlock {
                        frame: began,
                        ..g.block
                    };
                    self.log_up(&block, &l2);
                    net.ul(fx, &block, &l2);
                }
                None => inc(&mut self.stats.ul_bad),
            }
        } else {
            let (good, frame) = match self.codec() {
                Codec::Amr(mode) => {
                    let d = tch_afs::decode_speech(mode, &c);
                    let mut f = speech::IDLE;
                    f[..mode.bits()].copy_from_slice(d.raw().bits());
                    (d.is_good(), f)
                }
                // TCH/FS's CRC over class 1a, then EFR's over its 65 bits (45.003 §3.1.1.1); d(0..259) is rebuilt,
                // the repeated bits by majority
                Codec::Efr => {
                    let d = tch_fs::efr::decode(&c);
                    (d.is_good(), tch_fs::efr::d_of_w(&tch_fs::efr::w_of_s(d.raw())))
                }
                Codec::Fr => {
                    let d = tch_fs::decode(&c);
                    (d.is_good(), *d.raw())
                }
            };
            if good {
                inc(&mut self.stats.ul_speech);
            } else {
                inc(&mut self.stats.ul_speech_bad);
            }
            self.far.heard(schedule::group_index(began), good.then_some(&frame));
        }
    }

    /// Decodes the uplink blocks whose last frame is before `fn_` with the bursts that came.
    fn flush<E: Engine + ?Sized>(&mut self, net: &mut E, fx: &mut Effects, fn_: u32) {
        let past = |last: u32| {
            let d = tdma::fn_sub(fn_, last);
            d != 0 && d < tdma::HYPERFRAME / 2
        };
        for g in 0..self.gather.len() {
            if self.gather[g].live && past(self.gather[g].last) {
                self.finish(net, fx, g);
            }
        }
        if self.tch.group.live && past(self.tch.group.last) {
            self.finish_group(net, fx);
        }
    }
}

/// Adds one to a counter, wrapping at 2^32 (the counts are saved state).
pub(crate) fn inc(c: &mut u32) {
    *c = c.wrapping_add(1);
}
