// SPDX-License-Identifier: MPL-2.0

//! CSR's BlueCore2 as Nokia's phones fit it, reached over a UART with Nokia's own link on it: the 7610's D190, ST's
//! TJA4 labelled "BC02 ROM", and the 6230's module ([`crate::bc213143a`]). The chip answers its link, its start and its
//! vendor commands here; the Bluetooth controller behind them is [`crate::controller`]. What is one phone's own is in
//! its [`Config`].
//!
//! The lines \[C: the 7610's schematics; C:fw: 7.0642.0's `BC02_UART1.pdd`\]: the chip's reset (low holds it), the host's
//! wake-up line to it, the host's RTS, and, driven by the chip, its CTS (low for "send") and its host wake-up line. The
//! driver sends a byte only with CTS low (`0x503ECCA0`). It raises its RTS at a packet's first bytes and lowers it once
//! it has made room (`0x503EBE34`, `0x503ED518`). It holds RTS high while the chip sleeps: once the chip's wake-up line
//! has risen it empties its port's rings, and only then lowers RTS (`0x503EC438`, `0x503EC988`), so what came before is
//! lost. The chip therefore begins a packet only with RTS low, [`ANSWER_US`] after the one before it, so that the host
//! has raised its RTS at that one's header; a packet begun goes whole whatever RTS says \[D; C:run: the driver raises
//! RTS at the first pair and lowers it after fourteen bytes, at its read's end or by a timer of 32 ms. With a chip that
//! stops up to twelve bytes behind the one under way, the 7610 waits for that timer at every pair, or its RTS stays
//! high, and Bluetooth never comes on\].
//!
//! # The link
//!
//! The specification's UART transport with two packet types more ([`kind`]). A packet to the host is padded to an even
//! length \[C:fw: `H4PlusHci.dll`'s receiver takes one byte more where a packet's length is odd\], one from it comes as
//! it is \[C:run\]. What the 7610's driver does, and what the chip answers:
//!
//! - The driver holds the reset, releases it and waits for CTS's fall (`0x503ED050`). It sends a packet of type 6, the
//!   link's configuration, and takes a packet of type 6 whose second byte is `0x20`. It moves its port to 1.18 Mbit/s and
//!   sends a packet of type 7, sleep; any packet of type 7 answers it. The chip answers the first with itself, byte 2
//!   set to `0x20`, the second with byte 2 set to `0xCC`: what the 6230's stack checks of the same two packets \[C:fw:
//!   05.50\]. The 7710's driver takes no other change in the first (`0x50412EA8`) \[C:fw: 4.10.0's `btchipman.dll`\].
//! - Then the chip says it is ready, a Command Status for opcode 0, which the driver awaits for 2 s.
//! - The driver writes the chip's persistent keys, each a CSR BCCMD SETREQ (descriptor `0xC2`, variable `0x7003`) in a
//!   vendor command (`0xFC00`), answered by the same message as a GETRESP whose status is 0. A warm reset (variable
//!   `0x4002`) has no answer: the chip restarts and says it is ready again. In between it asks the chip's version
//!   (parameters `F3 21 01`), and takes a Command Status and then a vendor event: `F3 . 21 00 01`, a count and as many
//!   characters (`0x508419C4`). 4.0421.4's driver needs the status: it reads 8 bytes for the answer and 14 more once they
//!   are a Command Status, and faults on a vendor event cut to 8 (`btchipman.dll`, `0x50833470`). 7.0642.0's passes it
//!   over (`0x508422E0`).
//! - The version chooses the table of keys the driver writes. Seven codes of four characters are known to it, any other
//!   ends the start with an error \[C:fw\]. Which one the 7610's chip gives is not read; [`Config::version`] names it.
//! - For some codes a driver reads the chip's memory after the warm reset (variable [`MEMORY`]: a word's address, a
//!   count, a word of 0 and the words): one word again and again until it is what the driver waits for, then a few
//!   words, which it writes to another place. [`Config::memory`] holds the words a chip answers with; a chip without
//!   any knows no such variable.
//!
//! # Busy, sleep and wake
//!
//! Once a packet is answered and the host has taken the answer, or at once with none, as for data, the chip raises CTS
//! 1 ms later and lowers it 1 ms after that, as a chip busy \[D: the times; the 7610's driver sends on after a packet
//! only at an edge of CTS (`0x503EC374`), unless that packet ended with a whole run of sixteen bytes, and the 6230's
//! stack waits for that pulse too\].
//!
//! A warm reset has that pulse as any packet, and 1 ms after it the chip restarts: its lines as the reset's hold leaves
//! them, then as at the end of its boot, and the ready event [`READY_US`] later. The 6230's stack counts on both falls
//! of CTS ([`crate::bc213143a`]). Whether the 7610's driver looks at its lines there is not read; its chip says no more
//! than that it is ready ([`Config::restart_shows`]) \[D\].
//!
//! Started, the chip sleeps while the host's wake-up line is low and it has nothing to send: CTS high, its host wake-up
//! line low. The driver lowers its line after 3 s without a packet and raises it before the next. The chip wakes
//! [`WAKE_US`] after that line's rise, or on its own with something to send: CTS low, its host wake-up line high. The
//! driver holds the phone's deep sleep off while that line is high (`0x503EC438`). The 6230's module stays awake a
//! while after its last byte ([`Config::stays_us`]).
//!
//! A chip that wakes a host at rest, its wake-up line low, gives it a while before the packet ([`Config::wakes_us`]).
//! The 7610's driver sets its port up afresh at the chip's line's rise, what the port held gone (4.0421.4's
//! `0x503E9CE8`, `0x503EA238`). It raises its RTS for that at the chip's falling asleep, but not at the first time after
//! it opened its port: it passes over the first edge of the line (`0x503E9CC0`), so a packet at once would be lost
//! \[C:fw, C:run\].
//!
//! Time is the node's step ([`Config::step_hz`]). The chip's state is [`SECTION`].

use ngfxe_bluetooth::hci::op;
use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::controller::{Controller, ControllerConfig};

/// The model's key, which the parts' descriptions name.
pub const MODEL_KEY: &str = "bluecore2";

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The chip's section leaf (`wd2.bluecore2` on the WD2 node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("bluecore2", STATE_VERSION);

/// Packet types on the link, the packet's first byte.
pub mod kind {
    pub use ngfxe_bluetooth::hci::kind::{ACL, COMMAND, EVENT};
    /// The link's configuration (Nokia's).
    pub const LINK: u8 = 6;
    /// The link's sleep (Nokia's).
    pub const SLEEP: u8 = 7;
}

/// What a board's chip is.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Config {
    /// The node's steps a second.
    pub step_hz: u64,
    /// The version code the chip answers, four characters.
    pub version: [u8; 4],
    /// Read Local Version Information's answer.
    pub local_version: [u8; 8],
    /// Read Local Supported Features' answer.
    pub features: [u8; 8],
    /// Words of the chip's memory, address and value, that a driver reads by [`MEMORY`]; any other reads 0. Empty: the
    /// chip knows no such variable.
    pub memory: &'static [(u16, u16)],
    /// The buffers Read Buffer Size answers: ACL data length, SCO data length, ACL packets, SCO packets.
    pub buffers: (u16, u8, u16, u16),
    /// Whether a search's end carries the number of its answers ([`ControllerConfig::counts_answers`]).
    pub counts_answers: bool,
    /// Whether its lines show the restart a warm reset asks for: CTS and the host wake-up line fall back and return.
    pub restart_shows: bool,
    /// How long it stays awake after a packet either way, in microseconds; 0: it sleeps as soon as it may.
    pub stays_us: u64,
    /// How long after it woke a host at rest its packet begins, in microseconds; 0: at once.
    pub wakes_us: u64,
}

impl Config {
    /// ST's TJA4, the 7610's chip, with the version code `version`.
    #[must_use]
    pub const fn tja4(step_hz: u64, version: [u8; 4]) -> Config {
        Config {
            step_hz,
            version,
            local_version: LOCAL_VERSION,
            features: FEATURES,
            memory: &[],
            buffers: BUFFERS,
            counts_answers: false,
            restart_shows: false,
            stays_us: 0,
            wakes_us: WAKES_US,
        }
    }
}

/// The 7610's chip's version code: of the seven its driver knows, the one whose table of keys it writes without
/// reading the chip's memory first (`06cc`) \[D: the chip's own code is not read, and the driver goes on with each of
/// the seven\].
pub const VERSION_TJA4: [u8; 4] = *b"06cc";

/// The 7610's chip's buffers ([`Config::buffers`]) \[D: CSR's BlueCore chips' usual counts; the ACL length is the
/// largest packet of five slots\].
pub const BUFFERS: (u16, u8, u16, u16) = (339, 64, 8, 8);
/// Read Local Version Information's answer: Bluetooth 1.1, the link manager's too, CSR as its maker, both revisions 0
/// \[S\].
pub const LOCAL_VERSION: [u8; 8] = [0x01, 0x00, 0x00, 0x01, 0x0A, 0x00, 0x00, 0x00];
/// Read Local Supported Features' answer: what Bluetooth 1.1 names but its paging schemes and its flow control lag
/// \[S\].
pub const FEATURES: [u8; 8] = [0xFF, 0xFF, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00];

/// The BCCMD variable of the chip's memory: an address, a count of words, a word that is 0, and the words \[C:fw: the
/// requests of the 9500's `H4PlusHci.dll` at `0x50246BAF`, `0x50246BC6` and `0x50246BEB`, the last with its eight words
/// put behind that 0\].
pub const MEMORY: u16 = 0x1001;

/// The reset's release to CTS's fall: the chip's boot. The family's next chip waits 5 ms in hardware after it has asked
/// for its clock, before any of its firmware runs \[S: CSR's BC417143B-ds-001P, 11.2.4\]; this one is taken to do the
/// same, after a warm reset too, and what its firmware needs after that is left out \[D\].
pub const BOOT_US: u64 = 5_000;
/// A packet's answer out to CTS's rise, that rise to its fall, and that fall to a restart \[D\].
pub const BUSY_US: u64 = 1_000;
/// The 7610's chip's host wake-up line's rise to the packet it woke its host for ([`Config::wakes_us`]) \[D: a chosen
/// value. The driver's code only bounds it from below: the packet comes after the port is set up, a fraction of a
/// millisecond. What the chip's datasheet gives between the two, or both lines measured on a real 7610, replaces it\].
pub const WAKES_US: u64 = 5_000;
/// The host's wake-up line's rise to CTS's fall: the chip asleep has let its clock go, and the same wait is behind its
/// request for it ([`BOOT_US`]).
pub const WAKE_US: u64 = 5_000;
/// A packet taken to its answer's first byte \[D: the 6230's stack flushes its port's ring just after it sends\].
pub const ANSWER_US: u64 = 500;
/// The link's answer, or a restart, to the ready event \[D: after the host has taken the answer to its type 7\].
pub const READY_US: u64 = 50_000;

/// The longest packet from the host the chip keeps: data as long as any of the chips' buffers take, and its header.
pub const RX_MAX: usize = 5 + BUFFERS.0 as usize;
/// The bytes on their way to the host: a packet, whole.
pub const TX_MAX: usize = 512;

/// Where the chip is.
mod phase {
    /// Held in reset.
    pub(super) const RESET: u8 = 0;
    /// Booting after the reset's release, or waking.
    pub(super) const BOOTING: u8 = 1;
    /// Awake.
    pub(super) const AWAKE: u8 = 2;
    /// Asleep.
    pub(super) const ASLEEP: u8 = 3;
}

/// The link's progress.
mod link {
    /// Not configured.
    pub(super) const NONE: u8 = 0;
    /// Configured: the type 6 answered.
    pub(super) const CONFIGURED: u8 = 1;
    /// Up: a type 7 answered.
    pub(super) const UP: u8 = 2;
    /// The start done: ready after the warm reset.
    pub(super) const STARTED: u8 = 3;
    /// The warm reset taken, the restart to come behind its busy pulse ([`super::Config::restart_shows`]).
    pub(super) const RESTARTS: u8 = 4;
}

/// The busy pulse of CTS behind a packet from the host.
mod busy {
    /// None to come.
    pub(super) const NONE: u8 = 0;
    /// It comes once the host has taken the next packet, the answer, which has not begun.
    pub(super) const ANSWER: u8 = 1;
    /// It comes once the host has taken the bytes on their way.
    pub(super) const NEXT: u8 = 2;
}

/// The chip.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BlueCore2 {
    /// The node's steps a second.
    #[fact("the node's steps a second")]
    pub step_hz: u64,
    /// Its version code.
    #[fact("the chip's version code")]
    #[wire(bytes)]
    pub version: [u8; 4],
    /// The words of its memory a driver reads.
    #[skip(wiring)]
    memory: &'static [(u16, u16)],
    /// Its lines show a restart.
    #[skip(wiring)]
    restart_shows: bool,
    /// How long it stays awake after a packet, in microseconds.
    #[skip(wiring)]
    stays_us: u64,
    /// How long after it woke a host at rest its packet begins, in microseconds.
    #[skip(wiring)]
    wakes_us: u64,
    /// Where it is ([`phase`]).
    #[state]
    phase: u8,
    /// The link's progress ([`link`]).
    #[state]
    link: u8,
    /// The reset line as last seen (high: running).
    #[state]
    reset: bool,
    /// The host's wake-up line as last seen.
    #[state]
    wake: bool,
    /// The host's RTS as last seen (high: hold); it stays high where nobody tells it ([`BlueCore2::set_rts`]).
    #[state]
    rts: bool,
    /// CTS as the chip drives it (high: hold).
    #[state]
    cts: bool,
    /// Its host wake-up line as it drives it.
    #[state]
    host_wake: bool,
    /// The step its boot or wake ends, CTS falling, or, awake, the step it restarts; 0 when none waits.
    #[state]
    up_at: u64,
    /// The step CTS rises, busy after a packet; 0 when none waits.
    #[state]
    busy_at: u64,
    /// The step it falls again; 0 when none waits.
    #[state]
    free_at: u64,
    /// The step the ready event goes; 0 when none waits.
    #[state]
    ready_at: u64,
    /// The step its next packet's bytes may start; 0 when at once.
    #[state]
    answer_at: u64,
    /// The busy pulse a packet from the host is still to have ([`busy`]).
    #[state]
    pulse: u8,
    /// The host's packet so far.
    #[state]
    rx: [u8; RX_MAX],
    /// Its bytes.
    #[state]
    rx_n: u16,
    /// The bytes for the host, a ring.
    #[state]
    tx: [u8; TX_MAX],
    /// The ring's oldest.
    #[state]
    tx_head: u16,
    /// Its bytes.
    #[state]
    tx_n: u16,
    /// Packets taken from the host.
    #[state]
    pub n_packets: u64,
    /// Packets dropped: an unknown type, too long, or an answer without room.
    #[state]
    pub n_dropped: u64,
    /// Times it slept.
    #[state]
    pub n_sleeps: u64,
    /// The controller behind the link.
    #[state]
    pub controller: Controller,
}

impl BlueCore2 {
    /// Its known-limitations row (`ngfxe-part-wireless::bluecore2`): its link, its start and its sleep as the drivers
    /// use them, its times chosen, its persistent keys kept nowhere but the address and the class
    /// of device.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "bluecore2",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The chip held in reset.
    #[must_use]
    pub const fn new(cfg: Config) -> BlueCore2 {
        assert!(5 + cfg.buffers.0 as usize <= RX_MAX, "the chip keeps the longest data");
        BlueCore2 {
            step_hz: cfg.step_hz,
            version: cfg.version,
            memory: cfg.memory,
            restart_shows: cfg.restart_shows,
            stays_us: cfg.stays_us,
            wakes_us: cfg.wakes_us,
            phase: phase::RESET,
            link: link::NONE,
            reset: false,
            wake: false,
            rts: true,
            cts: true,
            host_wake: false,
            up_at: 0,
            busy_at: 0,
            free_at: 0,
            ready_at: 0,
            answer_at: 0,
            pulse: busy::NONE,
            rx: [0; RX_MAX],
            rx_n: 0,
            tx: [0; TX_MAX],
            tx_head: 0,
            tx_n: 0,
            n_packets: 0,
            n_dropped: 0,
            n_sleeps: 0,
            controller: Controller::new(ControllerConfig {
                step_hz: cfg.step_hz,
                address: [0; 6],
                buffers: cfg.buffers,
                version: cfg.local_version,
                features: cfg.features,
                counts_answers: cfg.counts_answers,
            }),
        }
    }

    /// `us` microseconds in steps.
    const fn steps(&self, us: u64) -> u64 {
        crate::steps(us, self.step_hz)
    }

    /// The chip held in reset, by its line or without its supply: everything afresh but the counts.
    pub fn hold(&mut self) {
        self.phase = phase::RESET;
        self.link = link::NONE;
        self.reset = false;
        self.cts = true;
        self.host_wake = false;
        (self.up_at, self.busy_at, self.free_at) = (0, 0, 0);
        (self.ready_at, self.answer_at, self.pulse) = (0, 0, busy::NONE);
        (self.rx_n, self.tx_n) = (0, 0);
        self.controller.reset();
    }

    /// CTS as the chip drives it (high: hold).
    #[must_use]
    pub const fn cts(&self) -> bool {
        self.cts
    }

    /// Its host wake-up line.
    #[must_use]
    pub const fn host_wake(&self) -> bool {
        self.host_wake
    }

    /// Whether it is awake.
    #[must_use]
    pub const fn awake(&self) -> bool {
        self.phase == phase::AWAKE
    }

    /// Whether its start is done.
    #[must_use]
    pub const fn started(&self) -> bool {
        self.link == link::STARTED
    }

    /// Whether a voice link is up, whose samples the chip's voice pins carry both ways.
    #[must_use]
    pub fn voice(&self) -> bool {
        self.controller.voice()
    }

    /// The host's lines as the chip last saw them: the reset and the wake-up line.
    #[must_use]
    pub const fn saw(&self) -> (bool, bool) {
        (self.reset, self.wake)
    }

    /// The host's RTS as the chip last saw it.
    #[must_use]
    pub const fn rts(&self) -> bool {
        self.rts
    }

    /// The host's RTS as it stands.
    pub const fn set_rts(&mut self, high: bool) {
        self.rts = high;
    }

    /// The host's lines as they stand at `now`: the reset and the wake-up line.
    pub fn lines(&mut self, reset: bool, wake: bool, now: u64) {
        if !reset {
            if self.reset {
                self.hold();
            }
            self.wake = wake;
            return;
        }
        if !self.reset {
            self.reset = true;
            self.phase = phase::BOOTING;
            self.up_at = now + self.steps(BOOT_US);
        }
        if wake != self.wake {
            self.wake = wake;
            if wake {
                self.rouse(now);
            } else {
                self.sleep_if_idle(now);
            }
        }
    }

    /// Asleep, it starts to wake: the host's wake-up line rose, or something waits for the host.
    const fn rouse(&mut self, now: u64) {
        if self.phase == phase::ASLEEP {
            self.phase = phase::BOOTING;
            self.up_at = now + self.steps(WAKE_US);
        }
    }

    /// Whether it is started and awake with the host's wake-up line low and nothing for the host.
    fn idle(&self) -> bool {
        let waits = self.tx_n != 0 || self.controller.next_len() != 0 || self.ready_at != 0;
        self.started() && !self.wake && self.awake() && !waits
    }

    /// The step until which the last packet keeps it awake ([`Config::stays_us`]); 0 for none.
    const fn stays_until(&self) -> u64 {
        if self.stays_us == 0 || self.answer_at == 0 {
            0
        } else {
            self.answer_at + self.steps(self.stays_us)
        }
    }

    /// Whether no busy pulse of CTS is under way or to come.
    const fn free(&self) -> bool {
        self.busy_at == 0 && self.free_at == 0 && self.pulse == busy::NONE
    }

    /// Sleeps if idle and no longer kept awake at `now`; a busy CTS pending is dropped.
    fn sleep_if_idle(&mut self, now: u64) {
        if self.idle() && now >= self.stays_until() {
            self.phase = phase::ASLEEP;
            self.cts = true;
            self.host_wake = false;
            self.pulse = busy::NONE;
            self.busy_at = 0;
            self.free_at = 0;
            self.n_sleeps += 1;
        }
    }

    /// The timed changes due by `now`, the controller's with them.
    pub fn advance(&mut self, now: u64) {
        self.controller.advance(now);
        if self.phase == phase::RESET {
            return;
        }
        if self.up_at != 0 && now >= self.up_at && self.awake() {
            self.phase = phase::BOOTING;
            self.link = link::STARTED;
            self.cts = true;
            self.host_wake = false;
            self.up_at = now + self.steps(BOOT_US);
            self.ready_at = self.up_at + self.steps(READY_US);
        }
        if self.up_at != 0 && now >= self.up_at {
            self.up_at = 0;
            self.phase = phase::AWAKE;
            self.cts = false;
            self.host_wake = true;
            if !self.wake && self.wakes_us != 0 {
                self.answer_at = now + self.steps(self.wakes_us);
            }
        }
        if self.busy_at != 0 && now >= self.busy_at && self.awake() {
            self.busy_at = 0;
            self.cts = true;
        }
        if self.free_at != 0 && now >= self.free_at && self.awake() {
            self.free_at = 0;
            self.cts = false;
            if self.link == link::RESTARTS {
                self.up_at = now + self.steps(BUSY_US);
            }
        }
        if self.ready_at != 0 && now >= self.ready_at && self.awake() {
            self.ready_at = 0;
            self.controller.tell(&status(0));
        }
        self.fetch(now);
        if self.free() {
            self.sleep_if_idle(now);
        }
    }

    /// The next step [`BlueCore2::advance`] has work at: 0 for now, `u64::MAX` when none.
    #[must_use]
    pub fn due(&self) -> u64 {
        if self.phase == phase::RESET {
            return self.controller.due();
        }
        let mut next = u64::MAX;
        if self.has_next() {
            // a sleeping chip starts to wake for it at once
            let asleep = self.phase == phase::ASLEEP;
            next = if asleep { 0 } else { self.begins_from().unwrap_or(next) };
            if next == 0 {
                return 0;
            }
        }
        let awake = |at: u64| if self.awake() { at } else { 0 };
        let sleeps = if self.idle() && self.free() {
            self.stays_until()
        } else {
            0
        };
        [
            self.up_at,
            awake(self.busy_at),
            awake(self.free_at),
            // the ready event waits for the chip to be awake, which `up_at` brings
            awake(self.ready_at),
            sleeps,
        ]
        .into_iter()
        .filter(|&at| at != 0)
        .fold(self.controller.due().min(next), u64::min)
    }

    /// Whether a packet waits for the host and the one before it is out.
    fn has_next(&self) -> bool {
        self.tx_n == 0 && self.controller.next_len() != 0
    }

    /// The step from which the chip may begin that packet, 0 for at once; `None` while a line holds it back.
    const fn begins_from(&self) -> Option<u64> {
        if self.awake() && !self.rts && self.pulse != busy::NEXT {
            Some(self.answer_at)
        } else {
            None
        }
    }

    /// The next packet for the host on its way, when it may begin; a sleeping chip wakes for it first.
    fn fetch(&mut self, now: u64) {
        if !self.has_next() {
            return;
        }
        self.rouse(now);
        if self.begins_from().is_some_and(|at| now >= at) {
            let mut p = [0u8; TX_MAX];
            let n = self.controller.to_host(&mut p);
            self.send(&p[..n]);
            if self.pulse == busy::ANSWER {
                self.pulse = busy::NEXT;
            }
        }
    }

    /// The step from which a byte may go to the host: `None` with none, or asleep.
    #[must_use]
    pub const fn sends_from(&self) -> Option<u64> {
        if self.tx_n != 0 && self.awake() {
            Some(self.answer_at)
        } else {
            None
        }
    }

    /// The next byte for the host at `now`, if one may go ([`BlueCore2::sends_from`]).
    pub fn take(&mut self, now: u64) -> Option<u8> {
        if self.sends_from().is_none_or(|at| now < at) {
            return None;
        }
        self.answer_at = 0;
        let b = self.tx[usize::from(self.tx_head) % TX_MAX];
        self.tx_head = ((usize::from(self.tx_head) + 1) % TX_MAX) as u16;
        self.tx_n -= 1;
        if self.tx_n == 0 {
            self.answer_at = now + self.steps(ANSWER_US);
        }
        self.fetch(now);
        if self.pulse == busy::NONE {
            self.sleep_if_idle(now);
        }
        Some(b)
    }

    /// Whether the busy CTS waits for the host to take the chip's last bytes.
    #[must_use]
    pub const fn waits_taken(&self) -> bool {
        self.pulse == busy::NEXT && self.tx_n == 0
    }

    /// The host has taken the chip's bytes by `now` (its port's ring empty): the busy CTS after a packet starts.
    pub const fn taken(&mut self, now: u64) {
        if self.waits_taken() {
            self.pulse = busy::NONE;
            self.busy_at = now + self.steps(BUSY_US);
            self.free_at = now + 2 * self.steps(BUSY_US);
        }
    }

    /// A packet for the host, padded to an even length; dropped whole when it does not fit.
    fn send(&mut self, bytes: &[u8]) {
        let n = bytes.len().next_multiple_of(2);
        if usize::from(self.tx_n) + n > TX_MAX {
            self.n_dropped += 1;
            return;
        }
        for k in 0..n {
            let at = (usize::from(self.tx_head) + usize::from(self.tx_n)) % TX_MAX;
            self.tx[at] = bytes.get(k).copied().unwrap_or(0);
            self.tx_n += 1;
        }
    }

    /// A byte from the host, at `now`. Ignored in reset.
    pub fn give(&mut self, b: u8, now: u64) {
        // no packet's type is 0: a pad byte after the last one
        if self.phase == phase::RESET || self.rx_n == 0 && b == 0 {
            return;
        }
        if let Some(at) = self.rx.get_mut(usize::from(self.rx_n)) {
            *at = b;
        }
        self.rx_n = self.rx_n.saturating_add(1);
        let Some(n) = self.whole() else { return };
        if usize::from(self.rx_n) < n {
            return;
        }
        self.rx_n = 0;
        if n > RX_MAX {
            self.n_dropped += 1;
            return;
        }
        let p = self.rx;
        self.packet(&p[..n], now);
    }

    /// The host's packet's whole length once its header is in.
    fn whole(&self) -> Option<usize> {
        let at = |i: usize| (i < usize::from(self.rx_n)).then(|| usize::from(self.rx[i]));
        match self.rx[0] {
            kind::LINK | kind::SLEEP => Some(2 + at(1)?),
            kind::COMMAND => Some(4 + at(3)?),
            kind::ACL => Some(5 + (at(3)? | at(4)? << 8)),
            // anything else is out of step: a byte, dropped
            _ => Some(1),
        }
    }

    /// The host's packet `p`, whole at `now`.
    fn packet(&mut self, p: &[u8], now: u64) {
        self.n_packets += 1;
        if self.tx_n == 0 {
            self.answer_at = now + self.steps(ANSWER_US);
        }
        match p[0] {
            kind::LINK if p.len() >= 8 => {
                self.echo(p, &[(2, 0x20)]);
                if self.link == link::NONE {
                    self.link = link::CONFIGURED;
                }
            }
            kind::SLEEP if p.len() >= 3 => {
                self.echo(p, &[(2, 0xCC)]);
                if self.link == link::CONFIGURED {
                    self.link = link::UP;
                    self.ready_at = now + self.steps(READY_US);
                }
            }
            kind::COMMAND if u16::from_le_bytes([p[1], p[2]]) == op::VENDOR => self.vendor(&p[4..], now),
            kind::COMMAND | kind::ACL => self.controller.from_host(p, now),
            _ => self.n_dropped += 1,
        }
        let answered = self.controller.next_len() != 0;
        self.pulse = if answered { busy::ANSWER } else { busy::NEXT };
    }

    /// The host's packet `p` back to it with `set`'s bytes in their places.
    fn echo(&mut self, p: &[u8], set: &[(usize, u8)]) {
        let mut a = [0u8; 2 + 255];
        a[..p.len()].copy_from_slice(p);
        for &(at, b) in set {
            a[at] = b;
        }
        self.controller.tell(&a[..p.len()]);
    }

    /// A vendor command's parameters: Nokia's version query on descriptor `0xF3`, or a CSR BCCMD on `0xC2`.
    fn vendor(&mut self, params: &[u8], now: u64) {
        match *params {
            [0xF3, a, b, ..] => {
                let v = self.version;
                let n = v.len() as u8;
                self.controller.tell(&status(op::VENDOR));
                self.controller.tell(&[
                    kind::EVENT,
                    0xFF,
                    6 + n,
                    0xF3,
                    0x00,
                    a,
                    0x00,
                    b,
                    n,
                    v[0],
                    v[1],
                    v[2],
                    v[3],
                ]);
            }
            [0xC2, _, _, _, _, _, _, id0, id1, _, _, ..] => match u16::from_le_bytes([id0, id1]) {
                // the warm reset: no answer; the chip restarts and says it is ready again
                0x4002 => {
                    if self.restart_shows {
                        self.link = link::RESTARTS;
                    } else {
                        self.link = link::STARTED;
                        self.ready_at = now + self.steps(BOOT_US + READY_US);
                    }
                    // the keys written hold through it
                    let class = self.controller.class();
                    self.controller.reset();
                    self.controller.set_class(class);
                }
                0x7003 => {
                    self.key(params);
                    self.bccmd_answer(params, 0);
                }
                MEMORY if !self.memory.is_empty() => self.memory_answer(params),
                // any other variable: "no such variable"
                _ => self.bccmd_answer(params, 1),
            },
            _ => self.n_dropped += 1,
        }
    }

    /// A persistent key written: key 1 is the Bluetooth address, its four words the LAP's top byte, its low 16 bits, the
    /// UAP and the NAP, and key 3 the class of device, its high word first \[R: the keys' numbers, BlueZ's `csr.h`; W:
    /// this store sets both, CSR's data sheet of the later BlueCore4, BC419143B-ds-001Pe, 9.1.2, read 2026-12-29; C:hw:
    /// a real 7610 shows the class its driver writes here\]. Both count at once: no document read says when the chip
    /// takes a key \[S\]. The others are accepted and kept nowhere.
    const fn key(&mut self, params: &[u8]) {
        if params.len() < 21 || params[12] != 0 {
            return;
        }
        match params[11] {
            1 if params.len() >= 25 => {
                self.controller
                    .set_address([params[19], params[20], params[17], params[21], params[23], params[24]]);
            }
            3 => self.controller.set_class([params[19], params[20], params[17]]),
            _ => {}
        }
    }

    /// The answer to a request for the chip's memory: a read's words filled in, a write's as they came, kept nowhere.
    fn memory_answer(&mut self, params: &[u8]) {
        let mut a = [0u8; 255];
        let n = params.len().min(a.len());
        a[..n].copy_from_slice(&params[..n]);
        // a GETREQ's type is 0; the words lie behind the address, the count and the 0
        if n >= 17 && a[1] == 0 && a[2] == 0 {
            let first = u16::from_le_bytes([a[11], a[12]]);
            for (k, w) in a[17..n].chunks_exact_mut(2).enumerate() {
                let at = first.wrapping_add(k as u16);
                let v = self.memory.iter().find(|m| m.0 == at).map_or(0, |m| m.1);
                w.copy_from_slice(&v.to_le_bytes());
            }
        }
        self.bccmd_answer(&a[..n], 0);
    }

    /// A BCCMD's answer: the request back as a GETRESP with `status`.
    fn bccmd_answer(&mut self, params: &[u8], status: u16) {
        let mut a = [0u8; 3 + 255];
        let n = params.len().min(255);
        a[0] = kind::EVENT;
        a[1] = 0xFF;
        a[2] = n as u8;
        a[3..3 + n].copy_from_slice(&params[..n]);
        // the message's type: GETRESP
        a[4..6].copy_from_slice(&1u16.to_le_bytes());
        a[12..14].copy_from_slice(&status.to_le_bytes());
        self.controller.tell(&a[..3 + n]);
    }
}

/// A Command Status for `opcode`: status 0, one command allowed. For opcode 0 it says that the chip is ready.
const fn status(opcode: u16) -> [u8; 7] {
    let [lo, hi] = opcode.to_le_bytes();
    [kind::EVENT, 0x0F, 4, 0x00, 0x01, lo, hi]
}
