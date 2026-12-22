// SPDX-License-Identifier: MPL-2.0

//! The 6600's Bluetooth module (N430: Nokia's LRB-5, BT202E, 0700101) as the phone's software reaches it: six
//! registers on the CBUS and one interrupt line, with the Bluetooth controller ([`crate::hci`]) behind them. The module
//! is a processor with its own program in its own flash \[C:fw: the 6600's packages carry that program for the service
//! tools to write\]; this is a model of what it does at its registers, taken from the phone's side.
//!
//! What the phone does \[C:fw: 5.53.0's `btldd.ldd` at `0x503E2664`, and `hci.dll` at `0x504838E4` above it\]. Every
//! register is 16 bits wide, at [`reg`]'s numbers.
//!
//! - The interrupt. The line's rise brings the driver to read [`reg::STATUS`] once and to serve every event it finds
//!   there (`0x503E2E84`), so the read clears the events and lets the line go \[D\]. Bits 2 and 3 are levels: both
//!   clear is a module asleep (`0x503E3338`), bit 2 set one awake (`0x503E33F4`).
//! - The start. The driver writes 0 and then 1 to `STATUS` and waits 1.5 s for [`event::RESET`]; [`reg::RESET_REASON`]
//!   must then have bit 3 set, or the start fails (`0x503E3098`). It writes `0x8000` to [`reg::BUFFER`] and waits up to
//!   1 s for [`event::TRANSMIT`], with the bytes the module takes at once in [`reg::TRANSMIT`] (`0x503E3AE8`,
//!   `0x503E3564`). Under 520, its own longest write, it asks before every write.
//! - A write to the module (`0x503E3BB8` on). It asks with `0x8000` and the length in `TRANSMIT`, and the module answers
//!   with the same length and no flag; it puts the bytes in [`reg::DATA`], two a word, the first in the high half, a
//!   last odd one alone there; it ends with `0xC000` and the length, which the module answers with `0x4000` and the
//!   length. Each answer comes with [`event::TRANSMIT`], within 1 s.
//! - A read (`0x503E38A8`, `0x503E38F0`). At [`event::RECEIVE`] it takes the count of bytes from
//!   [`reg::RECEIVE_COUNT`] once, then that many from `DATA` in the same order. The module names a next block only once
//!   the last is taken \[D: the driver reads a count that comes during a block at the block's end or not at all\].
//! - Sleep. After [`event::SLEEP`] the driver looks again one kernel tick later; the module asleep, it lets the phone
//!   sleep deeply (`0x503E3338`). Before a write to a sleeping module it writes 0 and then 2 to `STATUS` and waits for
//!   [`event::WAKE`] (`0x503E3BF8`). A module with something for the phone wakes itself, with the same event.
//!
//! The bytes are the specification's UART transport with a zero after each packet's type: `hci.dll` writes the two
//! (`0x5048757C`), and reads the type as two bytes (`0x5048713E`, `0x50487992`), then a header and the rest. It takes
//! types 2 and 4 (`0x5048783C`), and a type 0 with five bytes of a use not read \[U\], which this module never sends.
//!
//! Chosen, for nothing in the phone's software tells \[S\]: every time here ([`BOOT_US`], [`ANSWER_US`], [`WAKE_US`],
//! [`IDLE_US`]), the buffer's size ([`BUFFER`]) and the module's address ([`ADDRESS`]).
//!
//! Time is the node's step: [`Lrb5::new`] takes the step rate. The module's state is [`SECTION`].

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

use crate::hci::{self, Controller, Event, NAME_LEN, kind, op};

/// The model's key, which the parts' descriptions name.
pub const MODEL_KEY: &str = "lrb5";

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The module's section leaf (`wd2.lrb5` on the WD2 node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lrb5", STATE_VERSION);

/// The module's registers on the CBUS \[C:fw: 5.53.0's table of the CBUS's registers, `0x50369034`, by which the kernel
/// turns the numbers its drivers use, `0x25` to `0x2A` for these six, into a device and a register of it\].
pub mod reg {
    /// The bytes both ways, two a word.
    pub const DATA: u8 = 0;
    /// The bytes that wait for the phone.
    pub const RECEIVE_COUNT: u8 = 1;
    /// Read: the events ([`super::event`]) and the levels; written: the reset and the wake.
    pub const STATUS: u8 = 6;
    /// A write's length and stage.
    pub const TRANSMIT: u8 = 8;
    /// Why the module was reset.
    pub const RESET_REASON: u8 = 9;
    /// The question for the buffer's size.
    pub const BUFFER: u8 = 10;
}

/// `STATUS`'s events, cleared by its read.
pub mod event {
    /// Bytes wait for the phone.
    pub const RECEIVE: u16 = 0x0010;
    /// The module falls asleep.
    pub const SLEEP: u16 = 0x0020;
    /// `TRANSMIT` has an answer.
    pub const TRANSMIT: u16 = 0x0040;
    /// The module has started.
    pub const RESET: u16 = 0x0080;
    /// The module has woken.
    pub const WAKE: u16 = 0x0100;
}

/// `STATUS`'s levels while the module is awake.
pub const AWAKE: u16 = 0x000C;
/// `STATUS` written: start afresh.
pub const COMMAND_RESET: u16 = 0x0001;
/// `STATUS` written: wake.
pub const COMMAND_WAKE: u16 = 0x0002;
/// `RESET_REASON` after a start the phone asked for.
pub const REASON: u16 = 0x0008;
/// `TRANSMIT`'s stage: the phone asks, or has put its bytes ([`SENT`] with it); the module's answer has it clear.
pub const ASK: u16 = 0x8000;
/// `TRANSMIT`'s stage: the bytes are in.
pub const SENT: u16 = 0x4000;
/// `TRANSMIT`'s length.
pub const LENGTH: u16 = 0x3FFF;

/// The bytes the module takes at once: the driver's own longest write \[S\].
pub const BUFFER: u16 = 520;
/// The buffers Read Buffer Size answers: ACL data length, SCO data length, ACL packets, SCO packets \[S\].
pub const BUFFERS: (u16, u8, u16, u16) = (339, 64, 8, 8);
/// Read Local Version Information's answer: Bluetooth 1.1 and Nokia as the maker, both revisions 0 \[S\].
pub const VERSION: [u8; 8] = [0x01, 0x00, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00];
/// Read Local Supported Features' answer: what Bluetooth 1.1 names but its paging schemes and its flow control lag
/// \[S\].
pub const FEATURES: [u8; 8] = [0xFF, 0xFF, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00];
/// The module's Bluetooth address, the LAP's low byte first: a locally administered one, no real module's \[S\].
pub const ADDRESS: [u8; 6] = [0x01, 0x00, 0x00, 0x00, 0x00, 0x02];

/// The reset to its event \[S\].
pub const BOOT_US: u64 = 20_000;
/// A question on `TRANSMIT` or `BUFFER` to its answer; a packet taken to its event \[S\].
pub const ANSWER_US: u64 = 200;
/// The wake to its event \[S\].
pub const WAKE_US: u64 = 5_000;
/// The time with nothing to do after which the module falls asleep \[S\].
pub const IDLE_US: u64 = 100_000;

/// The bytes the module may hold for the phone.
pub const TX_MAX: usize = 512;

/// Where the module is.
mod phase {
    /// Never started since power-on.
    pub(super) const OFF: u8 = 0;
    /// Starting after the reset.
    pub(super) const STARTING: u8 = 1;
    /// Awake.
    pub(super) const AWAKE: u8 = 2;
    /// Asleep.
    pub(super) const ASLEEP: u8 = 3;
    /// Waking.
    pub(super) const WAKING: u8 = 4;
}

/// The module.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Lrb5 {
    /// The node's steps a second.
    #[fact("the node's steps a second")]
    pub step_hz: u64,
    /// Where it is ([`phase`]).
    #[state]
    phase: u8,
    /// `STATUS`'s events, not read yet: the interrupt line is high while one waits.
    #[state]
    events: u16,
    /// What `TRANSMIT` reads.
    #[state]
    transmit: u16,
    /// What it will read at [`Lrb5::answer_at`].
    #[state]
    answer: u16,
    /// The step the start or the wake ends; 0 when none is under way.
    #[state]
    up_at: u64,
    /// The step `TRANSMIT` gets its answer; 0 when none is due.
    #[state]
    answer_at: u64,
    /// The step the bytes that wait are named to the phone; 0 when none is due.
    #[state]
    name_at: u64,
    /// The step the module falls asleep if nothing comes; 0 while it is not awake.
    #[state]
    sleep_at: u64,
    /// The step the inquiry under way ends, with no device found; 0 when none is under way.
    #[state]
    inquiry_done_at: u64,
    /// The scans the phone last enabled (Write Scan Enable: bit 0 inquiry scan, bit 1 page scan).
    #[state]
    scan: u8,
    /// The name the phone last wrote (Write Local Name), NUL-padded.
    #[state]
    name: [u8; NAME_LEN],
    /// The phone's bytes of the write under way.
    #[state]
    rx: [u8; BUFFER as usize],
    /// How many.
    #[state]
    rx_n: u16,
    /// The bytes for the phone, a ring.
    #[state]
    tx: [u8; TX_MAX],
    /// The ring's oldest.
    #[state]
    tx_head: u16,
    /// Its bytes.
    #[state]
    tx_n: u16,
    /// Of them, those named to the phone and not taken yet.
    #[state]
    named: u16,
    /// Packets taken from the phone.
    #[state]
    pub n_packets: u64,
    /// Packets dropped: of a type no phone sends, cut short, or their answer too long for the ring.
    #[state]
    pub n_dropped: u64,
    /// Commands answered "Unknown HCI Command".
    #[state]
    pub n_unknown: u64,
    /// Times it slept.
    #[state]
    pub n_sleeps: u64,
}

impl Lrb5 {
    /// Its known-limitations row (`ngfxe-part-wireless::lrb5`): its registers as the phone's driver uses them, its times
    /// chosen, a controller with nobody around.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "lrb5",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The module at power-on, before the phone starts it, at `step_hz` steps a second.
    #[must_use]
    pub const fn new(step_hz: u64) -> Lrb5 {
        Lrb5 {
            step_hz,
            phase: phase::OFF,
            events: 0,
            transmit: 0,
            answer: 0,
            up_at: 0,
            answer_at: 0,
            name_at: 0,
            sleep_at: 0,
            inquiry_done_at: 0,
            scan: 0,
            name: [0; NAME_LEN],
            rx: [0; BUFFER as usize],
            rx_n: 0,
            tx: [0; TX_MAX],
            tx_head: 0,
            tx_n: 0,
            named: 0,
            n_packets: 0,
            n_dropped: 0,
            n_unknown: 0,
            n_sleeps: 0,
        }
    }

    /// `us` microseconds in steps.
    const fn steps(&self, us: u64) -> u64 {
        hci::steps(us, self.step_hz)
    }

    /// The interrupt line: high while an event waits for the phone's read \[D\].
    #[must_use]
    pub const fn interrupt(&self) -> bool {
        self.events != 0
    }

    /// Whether it is awake.
    #[must_use]
    pub const fn awake(&self) -> bool {
        self.phase == phase::AWAKE
    }

    /// Whether it is asleep.
    #[must_use]
    pub const fn asleep(&self) -> bool {
        self.phase == phase::ASLEEP
    }

    /// The scans the phone last enabled: bit 0 inquiry scan (seen by a search), bit 1 page scan.
    #[must_use]
    pub const fn scan_enable(&self) -> u8 {
        self.scan
    }

    /// The name the phone last wrote, to its first NUL.
    #[must_use]
    pub fn local_name(&self) -> &[u8] {
        let n = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        &self.name[..n]
    }

    /// The step the module falls asleep if nothing comes after `now`.
    const fn busy(&mut self, now: u64) {
        self.sleep_at = now + self.steps(IDLE_US);
    }

    /// A read of register `r` at `now`.
    pub fn read(&mut self, r: u8, now: u64) -> u16 {
        match r {
            reg::STATUS => {
                let level = if self.awake() { AWAKE } else { 0 };
                level | core::mem::take(&mut self.events)
            }
            reg::DATA if self.named > 0 => {
                self.busy(now);
                let hi = self.pop();
                let lo = if self.named > 0 { self.pop() } else { 0 };
                if self.named == 0 && self.tx_n > 0 {
                    self.name_at = now + self.steps(ANSWER_US);
                }
                u16::from_be_bytes([hi, lo])
            }
            reg::RECEIVE_COUNT => self.named,
            reg::TRANSMIT => self.transmit,
            reg::RESET_REASON if self.phase != phase::OFF => REASON,
            _ => 0,
        }
    }

    /// A write of `v` to register `r` at `now`.
    pub fn write(&mut self, r: u8, v: u16, now: u64) {
        // nothing but the reset reaches a module that has not started
        if matches!(self.phase, phase::OFF | phase::STARTING) && !(r == reg::STATUS && v & COMMAND_RESET != 0) {
            return;
        }
        match r {
            reg::STATUS if v & COMMAND_RESET != 0 => self.start(now),
            reg::STATUS if v & COMMAND_WAKE != 0 => self.wake(now),
            reg::BUFFER if v & ASK != 0 => self.reply(BUFFER, now),
            reg::DATA => {
                for b in v.to_be_bytes() {
                    if let Some(at) = self.rx.get_mut(usize::from(self.rx_n)) {
                        *at = b;
                        self.rx_n += 1;
                    }
                }
            }
            reg::TRANSMIT if v & (ASK | SENT) == ASK => {
                self.rx_n = 0;
                self.reply(v & LENGTH, now);
            }
            reg::TRANSMIT if v & (ASK | SENT) == ASK | SENT => {
                let n = usize::from((v & LENGTH).min(self.rx_n));
                self.rx_n = 0;
                self.reply(SENT | v & LENGTH, now);
                let rx = self.rx;
                self.take(&rx[..n], now);
            }
            _ => {}
        }
    }

    /// The reset the phone asks for: everything afresh but the counts.
    const fn start(&mut self, now: u64) {
        let (p, d, u, s) = (self.n_packets, self.n_dropped, self.n_unknown, self.n_sleeps);
        *self = Lrb5::new(self.step_hz);
        self.n_packets = p;
        self.n_dropped = d;
        self.n_unknown = u;
        self.n_sleeps = s;
        self.phase = phase::STARTING;
        self.up_at = now + self.steps(BOOT_US);
    }

    /// The wake the phone asks for, or a module with something for the phone. Its event comes to a phone that asks a
    /// module awake already too: the driver waits for it either way.
    const fn wake(&mut self, now: u64) {
        if self.asleep() {
            self.phase = phase::WAKING;
        }
        if self.up_at == 0 {
            self.up_at = now + self.steps(WAKE_US);
        }
        self.sleep_at = 0;
    }

    /// `TRANSMIT`'s answer. A module about to sleep stays awake for it, or wakes: the driver goes on with a write it
    /// has begun whatever [`event::SLEEP`] says \[C:fw: `0x503E2FE8`\].
    const fn reply(&mut self, answer: u16, now: u64) {
        self.answer = answer;
        self.answer_at = now + self.steps(ANSWER_US);
        if self.asleep() {
            self.phase = phase::AWAKE;
        }
        self.busy(now);
    }

    /// The changes due by `now`.
    pub fn advance(&mut self, now: u64) {
        if self.up_at != 0 && now >= self.up_at {
            self.up_at = 0;
            self.events |= if self.phase == phase::STARTING {
                event::RESET
            } else {
                event::WAKE
            };
            self.phase = phase::AWAKE;
            self.busy(now);
        }
        if self.answer_at != 0 && now >= self.answer_at {
            self.answer_at = 0;
            self.transmit = self.answer;
            self.events |= event::TRANSMIT;
        }
        if self.inquiry_done_at != 0 && now >= self.inquiry_done_at {
            self.inquiry_done_at = 0;
            self.send(&hci::INQUIRY_COMPLETE, now);
        }
        if self.name_at != 0 && now >= self.name_at && self.awake() {
            self.name_at = 0;
            self.named = self.tx_n;
            self.events |= event::RECEIVE;
            self.busy(now);
        }
        if self.awake() && self.sleep_at != 0 && now >= self.sleep_at && self.tx_n == 0 && self.answer_at == 0 {
            self.sleep_at = 0;
            self.phase = phase::ASLEEP;
            self.events |= event::SLEEP;
            self.n_sleeps += 1;
        }
    }

    /// The next step [`Lrb5::advance`] has work at; `u64::MAX` when none.
    #[must_use]
    pub fn due(&self) -> u64 {
        let awake = |at: u64, may: bool| if may { at } else { 0 };
        [
            self.up_at,
            self.answer_at,
            self.inquiry_done_at,
            awake(self.name_at, self.awake()),
            awake(self.sleep_at, self.awake() && self.tx_n == 0 && self.answer_at == 0),
        ]
        .into_iter()
        .filter(|&at| at != 0)
        .min()
        .unwrap_or(u64::MAX)
    }

    /// The oldest byte for the phone, of those named to it.
    const fn pop(&mut self) -> u8 {
        let b = self.tx[self.tx_head as usize];
        self.tx_head = ((self.tx_head as usize + 1) % TX_MAX) as u16;
        self.tx_n -= 1;
        self.named -= 1;
        b
    }

    /// A packet for the phone, its type first, named to it once those before it are taken; a sleeping module wakes.
    /// Dropped whole when it does not fit.
    fn send(&mut self, bytes: &[u8], now: u64) {
        let Some((&t, rest)) = bytes.split_first() else {
            return;
        };
        if usize::from(self.tx_n) + bytes.len() + 1 > TX_MAX {
            self.n_dropped += 1;
            return;
        }
        for &b in [t, 0].iter().chain(rest) {
            self.tx[(usize::from(self.tx_head) + usize::from(self.tx_n)) % TX_MAX] = b;
            self.tx_n += 1;
        }
        if self.named == 0 && self.name_at == 0 {
            self.name_at = now + self.steps(ANSWER_US);
        }
        if self.asleep() {
            self.wake(now);
        }
    }

    /// The packets of one write, each a type, a zero and the rest.
    fn take(&mut self, mut p: &[u8], now: u64) {
        while let Some(&t) = p.first() {
            let at = |i: usize| p.get(i).map(|&b| usize::from(b));
            let n = match t {
                kind::COMMAND => at(4).map(|n| 5 + n),
                kind::ACL => at(4).zip(at(5)).map(|(l, h)| 6 + (l | h << 8)),
                _ => None,
            };
            let Some((packet, rest)) = n.and_then(|n| p.split_at_checked(n)) else {
                self.n_dropped += 1;
                return;
            };
            self.n_packets += 1;
            // no link carries data [S]
            if t == kind::COMMAND {
                self.command(u16::from_le_bytes([packet[2], packet[3]]), &packet[5..], now);
            }
            p = rest;
        }
    }

    /// An HCI command: what the phone's stack sends at its start is answered here, the menus' by the controller.
    fn command(&mut self, opcode: u16, params: &[u8], now: u64) {
        let e = match opcode {
            op::READ_BUFFER_SIZE => Event::buffers(BUFFERS),
            op::READ_LOCAL_VERSION => Event::read(opcode, &VERSION),
            op::READ_LOCAL_FEATURES => Event::read(opcode, &FEATURES),
            op::READ_LOCAL_NAME => Event::read(opcode, &self.name),
            op::HOST_BUFFER_SIZE
            | op::HOST_FLOW_CONTROL
            | op::WRITE_ACCEPT_TIMEOUT
            | op::WRITE_PAGE_TIMEOUT
            | op::WRITE_CLASS_OF_DEVICE => Event::complete(opcode, &[0x00]),
            _ => {
                let step_hz = self.step_hz;
                let mut c = Controller {
                    scan: &mut self.scan,
                    name: &mut self.name,
                    inquiry_done_at: &mut self.inquiry_done_at,
                };
                c.answer(opcode, params, ADDRESS, now, step_hz).unwrap_or_else(|| {
                    self.n_unknown += 1;
                    Event::complete(opcode, &[0x01])
                })
            }
        };
        self.send(e.bytes(), now);
    }
}
