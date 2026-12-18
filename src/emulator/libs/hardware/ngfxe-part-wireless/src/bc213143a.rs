// SPDX-License-Identifier: MPL-2.0

//! The Bluetooth module of the 6230's first boards (N130 below HWID 0720: CSR's BC213143A, BlueCore2, in Nokia's module
//! 4370975), as the phone's software reaches it: a UART on the accessory interface's third port, the chip's reset, a
//! wake line each way and its flow control. The boards from HWID 0720 carry ST's TJA4 on the same lines; nothing in the
//! firmware tells the two apart at this interface, so their node fits this model too \[D\].
//!
//! The lines \[C: the schematics, `ngfxe-products-tiku`'s RH-12\]: GENIO15 the chip's reset (low holds it), GENIO13 the
//! host's wake-up line to it, GENIO22 the host's RTS, GENIO16 the chip's CTS and GENIO12 its host wake-up line. CTS is
//! low for "send". The stack raises its RTS at each packet's header and lowers it once the packet is in (`0x549E54`),
//! so the module sends a packet whole whatever RTS says \[D: a chip that paused there would never finish one\].
//!
//! What the 6230's stack does \[C:fw: 05.50's Bluetooth task at `0x5333FC`, its link at `0x549CCE`, its start at
//! `0x54AF28`, its lines at `0x549EE0` and `0x549D96`\], and what the module answers:
//!
//! - The link. The stack holds the reset low 6 ms, releases it and queues a 10-byte packet of type 6 (its link's
//!   configuration). It sends what it has queued when CTS falls. The module answers the packet with itself, byte 2 set
//!   to `0x20` and byte 7 to `0x44`, the two bytes the stack checks. The stack then moves its port to 1.3 Mbit/s and
//!   queues a 4-byte packet of type 7 (sleep), which the module answers with byte 2 set to `0xCC`, the stack's check.
//! - Busy after each packet. Once a packet from the host is answered and the host has taken the answer (its port's ring
//!   empty; at once, with no answer), the module raises CTS 1 ms later and lowers it 1 ms after that, as a chip busy
//!   with what it took in would. Sooner, the fall would have the stack start its next receive over the answer's last
//!   word, which its receive timeout takes 13 ms on. The stack sends what it queued on that fall: its type 7 after the
//!   link's configuration, and the start's commands after it \[D: the times; the stack's queue, which only a fall
//!   empties, is the reason\].
//! - The start. Once the link is up the module says it is ready: an HCI Command Status for opcode 0 (no command, one
//!   allowed). The stack asks its version with a vendor command (`0xFC00`, parameters `F3 21 01`) and takes a vendor
//!   event: the parameters echoed (`F3 . 21 00 01 .`) and four characters. Six codes choose two tables of the chip's
//!   persistent keys, any other the stack's default table, the Bluetooth address alone. Nothing in the firmware or the
//!   board ties a code to a chip, so the module answers a code outside the six ([`VERSION`], \[D\]). Each key is a CSR
//!   BCCMD SETREQ (descriptor `0xC2`, variable `0x7003`), answered by the same message as a GETRESP with status 0. Then
//!   a BCCMD warm reset (variable `0x4002`), which the chip does not answer: it restarts and says it is ready again.
//!   The stack's start is then done.
//! - The transport. The stack's first HCI commands: Read Buffer Size, Host Buffer Size, Set Host Controller To Host
//!   Flow Control and Write Class of Device, each answered by a Command Complete with status 0 (the first with the
//!   buffers of [`BUFFERS`], \[D\]).
//! - The controller, with nobody around. What the phone's Bluetooth menus send, answered as the Bluetooth specification
//!   has a controller answer when no other device is in range: Read BD_ADDR (the address the stack wrote into
//!   persistent key 1), Write Local Name, Write Current IAC LAP and Write Scan Enable (status 0), and Inquiry: a
//!   Command Status, then, once the inquiry's own length has passed, an Inquiry Complete with no device found, its
//!   status and its count of responses (0) as Bluetooth 1.1 has them \[C:run: with the status alone 05.50's stack
//!   overruns a heap block, finds it freeing the block (`0x2A8AE8`, error -110) and resets the phone\] (Inquiry Cancel
//!   ends it at once, with no Inquiry Complete). Its host interface sleeps meanwhile as at any other time, and the
//!   inquiry's end wakes it, its host wake-up line rising, to send the event \[D: the stack checks the module every
//!   4.9 s and, finding it awake, waits for CTS to rise and fall before it sends its check; an inquiry is longer than
//!   that\]. Any other command is answered "Unknown HCI Command" (status `0x01`): the module has no links, no radio and
//!   no peers \[S\].
//! - Sleep and wake. Once started, the module sleeps while the host's wake-up line is low and it has nothing to send:
//!   CTS high, its host wake-up line low. The stack lowers its line once the start is done. While it uses the module it
//!   checks it with a type 7 after 4.9 s without a packet (`0x549C7C`): it reads CTS; high, it raises its line and
//!   waits for CTS's fall to send the packet, which the module answers as before; then it lowers its line again. With
//!   Bluetooth off it stops that timer once the transport's first commands are done. The module wakes 2 ms after the
//!   line rises: CTS low, its host wake-up line high \[D: the time\]. Its host wake-up line's fall is what lets the
//!   stack release its hold on the phone's deep sleep.
//!
//! Bytes: every packet on this link is padded to an even length both ways (the port moves half-words; the stack's
//! receive rounds a packet's length up \[C:fw: `0x549E54`\]), so a pad byte follows an odd one. The module sends only
//! awake.
//!
//! Time is the node's step: [`Bc213143a::new`] takes the step rate. The module's state is [`SECTION`].

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// The model's key, which the parts' descriptions name.
pub const MODEL_KEY: &str = "bc213143a";

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The module's section leaf (`tiku.bc213143a` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("bc213143a", STATE_VERSION);

/// Packet types on the link, the packet's first byte \[C:fw: the receive's header callback `0x549E54`\].
pub mod kind {
    /// An HCI command (host to chip).
    pub const COMMAND: u8 = 1;
    /// HCI ACL data.
    pub const ACL: u8 = 2;
    /// An HCI event (chip to host).
    pub const EVENT: u8 = 4;
    /// The link's configuration (Nokia's).
    pub const LINK: u8 = 6;
    /// The link's sleep (Nokia's).
    pub const SLEEP: u8 = 7;
}

/// The version code the module answers: four characters outside the six the firmware knows, which take its default
/// table of keys \[D: the 6230's own chip's code is unknown; the six cannot be tied to a board\].
pub const VERSION: [u8; 4] = *b"0000";

/// The buffers Read Buffer Size answers: ACL data length, SCO data length, ACL packets, SCO packets \[D: CSR's
/// BlueCore chips' usual sizes; not read from this module\].
pub const BUFFERS: (u16, u8, u16, u16) = (310, 64, 10, 8);

/// The reset's release to CTS's fall: the chip's boot \[D\].
pub const BOOT_US: u64 = 2_000;
/// A packet's answer out to CTS's rise, and that rise to its fall \[D\].
pub const BUSY_US: u64 = 1_000;
/// The host's wake-up line's rise to CTS's fall \[D\].
pub const WAKE_US: u64 = 2_000;
/// A packet taken to its answer's first byte \[D: the stack starts its receive again just after it sends (its CTS
/// handler, `0x549EE0`, flushing the port's ring), so an answer sooner than that would be flushed\].
pub const ANSWER_US: u64 = 500;
/// The link's answer, or a restart, to the ready event \[D: after the stack has taken the type 7's answer, whose last
/// word its receive timeout takes 13 ms on (05.50's `0x54A974`); sooner, the event's first word lands in that answer\].
pub const READY_US: u64 = 50_000;

/// The longest packet the host sends that the module keeps: a command's header and 255 parameter bytes.
pub const RX_MAX: usize = 4 + 255;
/// The bytes the module may hold for the host.
pub const TX_MAX: usize = 512;

/// HCI opcodes the module knows \[S: the Bluetooth specification's\].
pub mod op {
    /// The vendor command (CSR's extensions and Nokia's channel).
    pub const VENDOR: u16 = 0xFC00;
    /// Read Buffer Size.
    pub const READ_BUFFER_SIZE: u16 = 0x1005;
    /// Host Buffer Size.
    pub const HOST_BUFFER_SIZE: u16 = 0x0C33;
    /// Set Host Controller To Host Flow Control.
    pub const HOST_FLOW_CONTROL: u16 = 0x0C31;
    /// Write Class of Device.
    pub const WRITE_CLASS_OF_DEVICE: u16 = 0x0C24;
    /// Read BD_ADDR.
    pub const READ_BD_ADDR: u16 = 0x1009;
    /// Inquiry.
    pub const INQUIRY: u16 = 0x0401;
    /// Inquiry Cancel.
    pub const INQUIRY_CANCEL: u16 = 0x0402;
    /// Write Local Name.
    pub const WRITE_LOCAL_NAME: u16 = 0x0C13;
    /// Write Scan Enable.
    pub const WRITE_SCAN_ENABLE: u16 = 0x0C1A;
    /// Write Current IAC LAP.
    pub const WRITE_CURRENT_IAC_LAP: u16 = 0x0C3A;
}

/// An inquiry's length unit: 1.28 s \[S: the Bluetooth specification's Inquiry_Length\].
pub const INQUIRY_UNIT_US: u64 = 1_280_000;

/// Where the module is.
mod phase {
    /// Held in reset.
    pub(super) const RESET: u8 = 0;
    /// Booting after the reset's release, or restarting after a warm reset.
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
}

/// The module.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Bc213143a {
    /// The node's steps a second.
    #[fact("the node's steps a second")]
    pub step_hz: u64,
    /// Its version code.
    #[fact("the module's version code")]
    #[wire(bytes)]
    pub version: [u8; 4],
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
    /// The host's RTS as last seen (it holds nothing: the module docs).
    #[state]
    rts: bool,
    /// CTS as the module drives it (high: hold).
    #[state]
    cts: bool,
    /// Its host wake-up line as it drives it.
    #[state]
    host_wake: bool,
    /// The step its boot or wake ends, CTS falling; 0 when none waits.
    #[state]
    cts_low_at: u64,
    /// The step CTS rises, busy after a packet; 0 when none waits.
    #[state]
    busy_at: u64,
    /// The step it falls again; 0 when none waits.
    #[state]
    free_at: u64,
    /// The step the ready event goes; 0 when none waits.
    #[state]
    ready_at: u64,
    /// The step the inquiry under way ends, with no device found; 0 when none is under way.
    #[state]
    inquiry_done_at: u64,
    /// The scans the host last enabled (Write Scan Enable: bit 0 inquiry scan, bit 1 page scan).
    #[state]
    scan: u8,
    /// The name the host last wrote (Write Local Name), NUL-padded.
    #[state]
    name: [u8; 248],
    /// The step its answer's bytes may start; 0 when none waits.
    #[state]
    answer_at: u64,
    /// A packet from the host was taken: CTS goes busy once its answer is out.
    #[state]
    busy_after: bool,
    /// The host's packet so far.
    #[state]
    rx: [u8; RX_MAX],
    /// Its bytes.
    #[state]
    rx_n: u16,
    /// A pad byte comes next.
    #[state]
    rx_pad: bool,
    /// The bytes for the host, a ring.
    #[state]
    tx: [u8; TX_MAX],
    /// The ring's oldest.
    #[state]
    tx_head: u16,
    /// Its bytes.
    #[state]
    tx_n: u16,
    /// The Bluetooth address the host wrote (persistent key 1), which Read BD_ADDR would answer.
    #[state]
    bdaddr: [u8; 8],
    /// Packets taken from the host.
    #[state]
    pub n_packets: u64,
    /// Packets dropped: an unknown type, or too long.
    #[state]
    pub n_dropped: u64,
    /// Times it slept.
    #[state]
    pub n_sleeps: u64,
}

impl Bc213143a {
    /// Its known-limitations row (`ngfxe-part-wireless::bc213143a`): the start, the transport's first commands and
    /// sleep, no controller beyond them.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "bc213143a",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The module held in reset, at `step_hz` steps a second.
    #[must_use]
    pub const fn new(step_hz: u64) -> Bc213143a {
        Bc213143a {
            step_hz,
            version: VERSION,
            phase: phase::RESET,
            link: link::NONE,
            reset: false,
            wake: false,
            rts: true,
            cts: true,
            host_wake: false,
            cts_low_at: 0,
            busy_at: 0,
            free_at: 0,
            answer_at: 0,
            ready_at: 0,
            inquiry_done_at: 0,
            scan: 0,
            name: [0; 248],
            busy_after: false,
            rx: [0; RX_MAX],
            rx_n: 0,
            rx_pad: false,
            tx: [0; TX_MAX],
            tx_head: 0,
            tx_n: 0,
            bdaddr: [0; 8],
            n_packets: 0,
            n_dropped: 0,
            n_sleeps: 0,
        }
    }

    /// `us` microseconds in steps.
    const fn steps(&self, us: u64) -> u64 {
        let s = us * self.step_hz / 1_000_000;
        if s == 0 { 1 } else { s }
    }

    /// The machine's reset: the module held in reset, its counts kept.
    pub const fn reset_state(&mut self) {
        let (step_hz, version) = (self.step_hz, self.version);
        let (p, d, s) = (self.n_packets, self.n_dropped, self.n_sleeps);
        *self = Bc213143a::new(step_hz);
        self.version = version;
        self.n_packets = p;
        self.n_dropped = d;
        self.n_sleeps = s;
    }

    /// CTS as the module drives it (high: hold).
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

    /// The host's lines as the module last saw them: the reset, the wake-up line, RTS.
    #[must_use]
    pub const fn saw(&self) -> (bool, bool, bool) {
        (self.reset, self.wake, self.rts)
    }

    /// The scans the host last enabled: bit 0 inquiry scan (seen by a search), bit 1 page scan.
    #[must_use]
    pub const fn scan_enable(&self) -> u8 {
        self.scan
    }

    /// The name the host last wrote, to its first NUL.
    #[must_use]
    pub fn local_name(&self) -> &[u8] {
        let n = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        &self.name[..n]
    }

    /// The Bluetooth address the host wrote, as its persistent key holds it (zeros before).
    #[must_use]
    pub const fn bdaddr(&self) -> [u8; 8] {
        self.bdaddr
    }

    /// The host's lines as they stand at `now`: the reset, the wake-up line and RTS.
    pub const fn lines(&mut self, reset: bool, wake: bool, rts: bool, now: u64) {
        self.rts = rts;
        if !reset {
            if self.reset {
                self.reset_state();
            }
            self.wake = wake;
            self.rts = rts;
            return;
        }
        if !self.reset {
            self.reset = true;
            self.phase = phase::BOOTING;
            self.cts_low_at = now + self.steps(BOOT_US);
        }
        if wake != self.wake {
            self.wake = wake;
            if wake && self.phase == phase::ASLEEP {
                self.phase = phase::BOOTING;
                self.cts_low_at = now + self.steps(WAKE_US);
            } else if !wake {
                self.sleep_if_idle();
            }
        }
    }

    /// Sleeps if started, the host's wake-up line low and nothing waits for the host; a busy CTS pending is dropped.
    const fn sleep_if_idle(&mut self) {
        if self.link == link::STARTED
            && !self.wake
            && self.phase == phase::AWAKE
            && self.tx_n == 0
            && self.ready_at == 0
        {
            self.phase = phase::ASLEEP;
            self.cts = true;
            self.host_wake = false;
            self.busy_after = false;
            self.busy_at = 0;
            self.free_at = 0;
            self.n_sleeps += 1;
        }
    }

    /// Something for the host while asleep: the module wakes as at the host's wake-up line, its own line rising.
    const fn wake_to_send(&mut self, now: u64) {
        if self.phase == phase::ASLEEP {
            self.phase = phase::BOOTING;
            self.cts_low_at = now + self.steps(WAKE_US);
        }
    }

    /// The packet taken is answered by `now`: CTS busy 1 ms later, free 1 ms after that.
    const fn busy_from(&mut self, now: u64) {
        self.busy_after = false;
        self.busy_at = now + self.steps(BUSY_US);
        self.free_at = now + 2 * self.steps(BUSY_US);
    }

    /// The timed changes due by `now`.
    pub const fn advance(&mut self, now: u64) {
        if self.cts_low_at != 0 && now >= self.cts_low_at {
            self.cts_low_at = 0;
            self.phase = phase::AWAKE;
            self.cts = false;
            self.host_wake = true;
            self.sleep_if_idle();
        }
        if self.busy_at != 0 && now >= self.busy_at && self.phase == phase::AWAKE {
            self.busy_at = 0;
            self.cts = true;
        }
        if self.free_at != 0 && now >= self.free_at && self.phase == phase::AWAKE {
            self.free_at = 0;
            self.cts = false;
            self.sleep_if_idle();
        }
        if self.inquiry_done_at != 0 && now >= self.inquiry_done_at {
            self.inquiry_done_at = 0;
            // Inquiry Complete, status 0 and no responses: nobody answered
            self.send(&[kind::EVENT, 0x01, 2, 0x00, 0x00]);
            self.wake_to_send(now);
        }
        if self.ready_at != 0 && now >= self.ready_at && self.phase == phase::AWAKE {
            self.ready_at = 0;
            // Command Status: status 0, one command allowed, opcode 0
            self.send(&[kind::EVENT, 0x0F, 4, 0x00, 0x01, 0x00, 0x00]);
        }
    }

    /// The next step [`Bc213143a::advance`] has work at; `u64::MAX` when none.
    #[must_use]
    pub const fn due(&self) -> u64 {
        let mut d = u64::MAX;
        if self.cts_low_at != 0 && self.cts_low_at < d {
            d = self.cts_low_at;
        }
        if self.phase == phase::AWAKE {
            if self.busy_at != 0 && self.busy_at < d {
                d = self.busy_at;
            }
            if self.free_at != 0 && self.free_at < d {
                d = self.free_at;
            }
        }
        if self.inquiry_done_at != 0 && self.inquiry_done_at < d {
            d = self.inquiry_done_at;
        }
        // the ready event waits for the module to be awake, which `cts_low_at` brings
        if self.ready_at != 0 && self.phase == phase::AWAKE && self.ready_at < d {
            d = self.ready_at;
        }
        d
    }

    /// Whether a byte waits for the host and may go: awake (and its answer's time come, [`Bc213143a::answers_from`]).
    #[must_use]
    pub const fn sending(&self) -> bool {
        self.tx_n != 0 && self.phase == phase::AWAKE
    }

    /// The step a packet's answer may start ([`ANSWER_US`] after the packet); 0 when it may now.
    #[must_use]
    pub const fn answers_from(&self) -> u64 {
        self.answer_at
    }

    /// The next byte for the host, if one may go ([`Bc213143a::sending`]). The last one out of a packet's answer starts
    /// the busy CTS ([`BUSY_US`]).
    pub const fn take(&mut self, now: u64) -> Option<u8> {
        if !self.sending() || now < self.answer_at {
            return None;
        }
        self.answer_at = 0;
        let b = self.tx[self.tx_head as usize];
        self.tx_head = ((self.tx_head as usize + 1) % TX_MAX) as u16;
        self.tx_n -= 1;
        if self.tx_n == 0 && !self.busy_after {
            self.sleep_if_idle();
        }
        Some(b)
    }

    /// Whether the busy CTS waits for the host to take the module's last bytes.
    #[must_use]
    pub const fn waits_taken(&self) -> bool {
        self.busy_after && self.tx_n == 0
    }

    /// The host has taken the module's bytes by `now` (its port's ring empty): the busy CTS after a packet starts.
    pub const fn taken(&mut self, now: u64) {
        if self.waits_taken() {
            self.busy_from(now);
        }
    }

    /// Bytes for the host, padded to an even length; dropped whole when they do not fit.
    const fn send(&mut self, bytes: &[u8]) {
        let n = bytes.len() + bytes.len() % 2;
        if self.tx_n as usize + n > TX_MAX {
            self.n_dropped += 1;
            return;
        }
        let mut k = 0;
        while k < n {
            let b = if k < bytes.len() { bytes[k] } else { 0 };
            self.tx[(self.tx_head as usize + self.tx_n as usize) % TX_MAX] = b;
            self.tx_n += 1;
            k += 1;
        }
    }

    /// A byte from the host, at `now`. Ignored in reset.
    pub fn give(&mut self, b: u8, now: u64) {
        if self.phase == phase::RESET {
            return;
        }
        if self.rx_pad {
            self.rx_pad = false;
            return;
        }
        if (self.rx_n as usize) < RX_MAX {
            self.rx[self.rx_n as usize] = b;
        }
        self.rx_n += 1;
        let Some(n) = self.whole() else { return };
        if (self.rx_n as usize) < n {
            return;
        }
        self.rx_pad = n % 2 == 1;
        self.rx_n = 0;
        if n > RX_MAX {
            self.n_dropped += 1;
            return;
        }
        self.n_packets += 1;
        self.busy_after = true;
        let mut p = [0u8; RX_MAX];
        p[..n].copy_from_slice(&self.rx[..n]);
        let before = self.tx_n;
        self.answer(&p[..n], now);
        if self.tx_n != before {
            self.answer_at = now + self.steps(ANSWER_US);
        }
    }

    /// The host's packet's whole length once its header is in.
    fn whole(&self) -> Option<usize> {
        let at = |i: usize| (i < self.rx_n as usize).then(|| usize::from(self.rx[i]));
        match self.rx[0] {
            kind::LINK | kind::SLEEP => Some(2 + at(1)?),
            kind::COMMAND => Some(4 + at(3)?),
            kind::ACL => Some(5 + (at(3)? | at(4)? << 8)),
            // anything else is out of step: one byte, dropped
            _ => Some(1),
        }
    }

    /// The module's answer to the host's packet `p`.
    fn answer(&mut self, p: &[u8], now: u64) {
        match p[0] {
            kind::LINK if p.len() >= 8 => {
                let mut a = [0u8; 2 + 255];
                a[..p.len()].copy_from_slice(p);
                a[2] = 0x20;
                a[7] = 0x44;
                self.send(&a[..p.len()]);
                if self.link == link::NONE {
                    self.link = link::CONFIGURED;
                }
            }
            kind::SLEEP if p.len() >= 3 => {
                let mut a = [0u8; 2 + 255];
                a[..p.len()].copy_from_slice(p);
                a[2] = 0xCC;
                self.send(&a[..p.len()]);
                if self.link == link::CONFIGURED {
                    self.link = link::UP;
                    self.ready_at = now + self.steps(READY_US);
                }
            }
            kind::COMMAND => self.command(p, now),
            // no link carries data \[S\]
            kind::ACL => {}
            _ => self.n_dropped += 1,
        }
    }

    /// An HCI command `p` (its type, opcode, length and parameters).
    fn command(&mut self, p: &[u8], now: u64) {
        let opcode = u16::from(p[1]) | u16::from(p[2]) << 8;
        let params = &p[4..];
        match opcode {
            op::VENDOR => self.vendor(params, now),
            op::READ_BUFFER_SIZE => {
                let (acl, sco, nacl, nsco) = BUFFERS;
                let [a0, a1] = acl.to_le_bytes();
                let [n0, n1] = nacl.to_le_bytes();
                let [s0, s1] = nsco.to_le_bytes();
                self.complete(opcode, &[0x00, a0, a1, sco, n0, n1, s0, s1]);
            }
            op::HOST_BUFFER_SIZE | op::HOST_FLOW_CONTROL | op::WRITE_CLASS_OF_DEVICE => self.complete(opcode, &[0x00]),
            _ if self.controller(opcode, params, now) => {}
            // Unknown HCI Command
            _ => self.complete(opcode, &[0x01]),
        }
    }

    /// The controller, with nobody around: the commands the phone's Bluetooth menus send, answered as the specification
    /// has it when no other device is in range; `false` for any other command.
    fn controller(&mut self, opcode: u16, params: &[u8], now: u64) -> bool {
        match opcode {
            op::READ_BD_ADDR => {
                // the address the host wrote, from its persistent key's four words: the LAP's top byte, its low 16
                // bits, the UAP, the NAP [S: CSR's PSKEY_BDADDR]
                let w = |i: usize| u16::from_le_bytes([self.bdaddr[2 * i], self.bdaddr[2 * i + 1]]);
                let lap = u32::from(w(0)) << 16 | u32::from(w(1));
                let (uap, nap) = (w(2) as u8, w(3));
                let [l0, l1, l2, _] = lap.to_le_bytes();
                let [n0, n1] = nap.to_le_bytes();
                self.complete(opcode, &[0x00, l0, l1, l2, uap, n0, n1]);
            }
            op::WRITE_LOCAL_NAME => {
                let n = params.len().min(self.name.len());
                self.name = [0; 248];
                self.name[..n].copy_from_slice(&params[..n]);
                self.complete(opcode, &[0x00]);
            }
            op::WRITE_SCAN_ENABLE => {
                self.scan = params.first().copied().unwrap_or(0);
                self.complete(opcode, &[0x00]);
            }
            op::WRITE_CURRENT_IAC_LAP => self.complete(opcode, &[0x00]),
            op::INQUIRY => {
                // Command Status: status 0, one command allowed; its end once its length has passed
                let [o0, o1] = opcode.to_le_bytes();
                self.send(&[kind::EVENT, 0x0F, 4, 0x00, 0x01, o0, o1]);
                let units = u64::from(params.get(3).copied().unwrap_or(1).max(1));
                self.inquiry_done_at = now + self.steps(units * INQUIRY_UNIT_US);
            }
            op::INQUIRY_CANCEL => {
                self.inquiry_done_at = 0;
                self.complete(opcode, &[0x00]);
            }
            _ => return false,
        }
        true
    }

    /// A Command Complete for `opcode` with `ret` (its status first).
    fn complete(&mut self, opcode: u16, ret: &[u8]) {
        let mut a = [0u8; 7 + 32];
        let [o0, o1] = opcode.to_le_bytes();
        a[..6].copy_from_slice(&[kind::EVENT, 0x0E, (3 + ret.len()) as u8, 0x01, o0, o1]);
        a[6..6 + ret.len()].copy_from_slice(ret);
        self.send(&a[..6 + ret.len()]);
    }

    /// A vendor command's parameters: Nokia's version query on descriptor `0xF3`, or a CSR BCCMD on `0xC2`.
    fn vendor(&mut self, params: &[u8], now: u64) {
        match params.first() {
            Some(0xF3) if params.len() >= 3 => {
                let v = self.version;
                self.send(&[
                    kind::EVENT,
                    0xFF,
                    10,
                    0xF3,
                    0x00,
                    params[1],
                    0x00,
                    params[2],
                    0x00,
                    v[0],
                    v[1],
                    v[2],
                    v[3],
                ]);
            }
            Some(0xC2) if params.len() >= 11 => {
                let varid = u16::from(params[7]) | u16::from(params[8]) << 8;
                match varid {
                    // the warm reset: no answer; the chip restarts and says it is ready again
                    0x4002 => {
                        self.link = link::STARTED;
                        self.ready_at = now + self.steps(BOOT_US + READY_US);
                    }
                    // a persistent key: key 1 is the Bluetooth address
                    0x7003 => {
                        if params.len() > 17 && params[11] == 1 && params[12] == 0 {
                            let data = &params[17..];
                            let n = data.len().min(8);
                            self.bdaddr = [0; 8];
                            self.bdaddr[..n].copy_from_slice(&data[..n]);
                        }
                        self.bccmd_answer(params, 0);
                    }
                    // any other variable: "no such variable"
                    _ => self.bccmd_answer(params, 1),
                }
            }
            _ => self.n_dropped += 1,
        }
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
        a[4] = 0x01;
        a[5] = 0x00;
        let [s0, s1] = status.to_le_bytes();
        a[12] = s0;
        a[13] = s1;
        self.send(&a[..3 + n]);
    }
}
