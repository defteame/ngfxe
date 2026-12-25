// SPDX-License-Identifier: MPL-2.0

//! The 7610's USB device controller (D440: Philips ISP1182, "KAEDE V1.0") as the phone's software reaches it: a command port and a
//! data port of eight bits on the flash bus, one interrupt line, and sixteen endpoints with buffers of their own.
//!
//! No data sheet of the ISP1182 was found. Its sibling's, the ISP1183's (rev. 01), names every command the 7610's
//! driver sends, with the same bytes and the same order \[C:doc\] \[C:fw: `eusbcc.dll` 4.0421.4 at `0x503F0BF0`\]; this
//! is that chip, on its eight-bit bus and without its DMA.
//!
//! What the driver does \[C:fw\]. A command goes to address A0 high, its data bytes to and from A0 low, the low byte
//! first (`0x503F67DC`, `0x503F68A8`). To start it pulses `RESET_N`, writes the endpoint configurations, enables the
//! interrupts of a reset, a resume, a suspend and endpoint 0 (`0x307`), and turns on the interrupt line and the pull-up
//! together (`Mode` 9, `0x503F5D80`). Its interrupt routine reads `Interrupt` once, then the status of each endpoint
//! that has its bit there (`0x503F6480`). A packet is read as two bytes of length and the data, a SETUP packet
//! acknowledged, the buffer cleared (`0x503F6974`); one is sent the same way round and validated (`0x503F6CEC`).
//!
//! Not modelled: DMA, the start-of-frame interrupts and the frame number (nothing of the driver uses them), the pulsed
//! interrupt line, isochronous packets of more than 64 bytes, the clock's own suspend. A command of those is counted
//! ([`Isp1182::n_unmodelled`]).

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;
use ngfxe_usb::bus::{Device, Given, Handshake, NUMBER, PACKET_MAX, SETUP_LEN, TO_HOST};

use crate::steps;

/// The model's key, which the parts' descriptions name.
pub const MODEL_KEY: &str = "isp1182";

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The controller's section leaf (`wd2.isp1182` on the WD2 node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("isp1182", STATE_VERSION);

/// The commands \[C:doc: table 13\]. Those of an endpoint have its index in the low four bits: 0 for control OUT, 1 for
/// control IN, `n + 1` for endpoint `n`.
pub mod command {
    /// Write an endpoint's buffer.
    pub const WRITE_BUFFER: u8 = 0x00;
    /// Read an endpoint's buffer.
    pub const READ_BUFFER: u8 = 0x10;
    /// Write an endpoint's configuration.
    pub const WRITE_CONFIG: u8 = 0x20;
    /// Read it.
    pub const READ_CONFIG: u8 = 0x30;
    /// Stall an endpoint.
    pub const STALL: u8 = 0x40;
    /// Read an endpoint's status, which clears its interrupt.
    pub const STATUS: u8 = 0x50;
    /// Send what an endpoint's buffer holds.
    pub const VALIDATE: u8 = 0x60;
    /// Free an endpoint's buffer.
    pub const CLEAR: u8 = 0x70;
    /// Unstall an endpoint.
    pub const UNSTALL: u8 = 0x80;
    /// Read how an endpoint's last transaction went.
    pub const ERROR: u8 = 0xA0;
    /// Let writes through again after a resume.
    pub const UNLOCK: u8 = 0xB0;
    /// Write the software's own two bytes.
    pub const WRITE_SCRATCH: u8 = 0xB2;
    /// Read them.
    pub const READ_SCRATCH: u8 = 0xB3;
    /// Read the chip's number.
    pub const CHIP_ID: u8 = 0xB5;
    /// Write the address.
    pub const WRITE_ADDRESS: u8 = 0xB6;
    /// Read it.
    pub const READ_ADDRESS: u8 = 0xB7;
    /// Write the mode.
    pub const WRITE_MODE: u8 = 0xB8;
    /// Read it.
    pub const READ_MODE: u8 = 0xB9;
    /// Write the hardware's configuration.
    pub const WRITE_HARDWARE: u8 = 0xBA;
    /// Read it.
    pub const READ_HARDWARE: u8 = 0xBB;
    /// Read the interrupts, which clears those of the bus.
    pub const INTERRUPT: u8 = 0xC0;
    /// Write the interrupts' enables.
    pub const WRITE_ENABLE: u8 = 0xC2;
    /// Read them.
    pub const READ_ENABLE: u8 = 0xC3;
    /// Read an endpoint's status, and clear nothing.
    pub const STATUS_IMAGE: u8 = 0xD0;
    /// The software has seen the SETUP packet.
    pub const ACKNOWLEDGE_SETUP: u8 = 0xF4;
    /// Reset the chip.
    pub const RESET: u8 = 0xF6;
}

/// `Mode`'s bits \[C:doc: table 19\].
pub mod mode {
    /// The pull-up on D+.
    pub const SOFTCT: u8 = 0x01;
    /// The interrupt line.
    pub const INTENA: u8 = 0x08;
    /// Its fall puts the chip to sleep.
    pub const GOSUSP: u8 = 0x20;
}

/// `Interrupt`'s and the enables' bits \[C:doc: table 47\].
pub mod interrupt {
    /// The bus was reset.
    pub const RESET: u32 = 0x01;
    /// The bus is in use again.
    pub const RESUME: u32 = 0x02;
    /// The bus has fallen idle.
    pub const SUSPEND: u32 = 0x04;
    /// The bus is idle: a level, not an event.
    pub const IDLE: u32 = 0x80;
    /// The first endpoint's (control OUT); the others follow.
    pub const ENDPOINT: u32 = 0x100;
}

/// An endpoint's status \[C:doc: table 27\].
pub mod status {
    /// The packet to read next is in the second buffer.
    pub const SECOND: u8 = 0x02;
    /// The buffer holds a SETUP packet.
    pub const SETUP: u8 = 0x04;
    /// A SETUP packet took the place of one not acknowledged.
    pub const OVERWRITTEN: u8 = 0x08;
    /// The next packet is DATA1.
    pub const DATA1: u8 = 0x10;
    /// The first buffer is full; the second one's bit follows.
    pub const FULL: u8 = 0x20;
    /// The endpoint is stalled.
    pub const STALLED: u8 = 0x80;
}

/// An endpoint's configuration \[C:doc: table 15\].
pub mod config {
    /// It exists.
    pub const ENABLED: u8 = 0x80;
    /// It is one to the host.
    pub const TO_HOST: u8 = 0x40;
    /// It has two buffers.
    pub const DOUBLE: u8 = 0x20;
    /// It is an isochronous one.
    pub const ISOCHRONOUS: u8 = 0x10;
    /// Its size, coded.
    pub const SIZE: u8 = 0x0F;
}

/// The code that unlocks the registers.
pub const UNLOCK_CODE: u16 = 0xAA37;
/// The chip's number, the ISP1183's: the ISP1182's own isn't known, and the 7610's driver doesn't read it \[S\].
pub const CHIP: u16 = 0x8211;
/// Control OUT's fixed configuration.
const CONTROL_OUT: u8 = 0x83;
/// Control IN's.
const CONTROL_IN: u8 = 0xC3;
/// `HardwareConfiguration` after a reset \[C:doc: table 20\].
const HARDWARE: u16 = 0x2344;
/// `HardwareConfiguration`: the pull-up is a resistor on the board.
const EXTERNAL_PULL_UP: u16 = 0x4000;
/// How an endpoint's last transaction went: well.
const WENT_WELL: u8 = 0x01;
/// The same: a packet with the wrong toggle, dropped.
const WRONG_TOGGLE: u8 = 0x1E;
/// The same: a packet too long for the buffer.
const TOO_LONG: u8 = 0x16;
/// The same: which toggle it had.
const HAD_DATA1: u8 = 0x40;
/// The same: the one before was not read.
const UNREAD: u8 = 0x80;

/// The time from the cable's voltage to the chip's own sign of it, `VBUSDET_N` \[C:doc: 8.9, 2.5 to 3.5 ms\].
pub const VBUS_US: u64 = 3_000;
/// The time from the order to sleep to the `SUSPEND` line \[C:doc: 12.1, 1.8 to 2.2 ms\].
pub const SLEEP_US: u64 = 2_000;

/// The endpoints: control OUT, control IN and 1 to 14.
pub const ENDPOINTS: usize = 16;
/// Control OUT's index.
const OUT0: usize = 0;
/// Control IN's.
const IN0: usize = 1;

/// One endpoint with its buffers.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
struct Endpoint {
    /// Its configuration register.
    #[state]
    config: u8,
    /// It is stalled.
    #[state]
    stalled: bool,
    /// Its full buffers, a bit each.
    #[state]
    full: u8,
    /// The buffer the software has.
    #[state]
    software: u8,
    /// The buffer the bus has.
    #[state]
    bus: u8,
    /// The next packet is DATA1.
    #[state]
    data1: bool,
    /// The buffer holds a SETUP packet.
    #[state]
    setup: bool,
    /// One took the place of another not acknowledged yet.
    #[state]
    overwritten: bool,
    /// The error register.
    #[state]
    error: u8,
    /// Its value was not read yet.
    #[state]
    unread: bool,
    /// The bytes of the packet in each buffer.
    #[state]
    len: [u16; 2],
    /// The buffers.
    #[state]
    fifo: [[u8; PACKET_MAX]; 2],
}

impl Endpoint {
    const fn new(config: u8) -> Endpoint {
        Endpoint {
            config,
            stalled: false,
            full: 0,
            software: 0,
            bus: 0,
            data1: false,
            setup: false,
            overwritten: false,
            error: 0,
            unread: false,
            len: [0; 2],
            fifo: [[0; PACKET_MAX]; 2],
        }
    }

    const fn enabled(&self) -> bool {
        self.config & config::ENABLED != 0
    }

    const fn sends(&self) -> bool {
        self.config & config::TO_HOST != 0
    }

    /// Its packet size \[C:doc: table 5\], an isochronous one's cut at what the model holds.
    const fn size(&self) -> usize {
        match self.config & config::SIZE {
            n @ 0..=3 if self.config & config::ISOCHRONOUS == 0 => 8 << n,
            0 if self.config & config::ISOCHRONOUS != 0 => 16,
            1 if self.config & config::ISOCHRONOUS != 0 => 32,
            2 if self.config & config::ISOCHRONOUS != 0 => 48,
            _ => PACKET_MAX,
        }
    }

    /// The other buffer's number, where it has two.
    const fn next(&self, buffer: u8) -> u8 {
        if self.config & config::DOUBLE != 0 {
            buffer ^ 1
        } else {
            0
        }
    }

    const fn is_full(&self, buffer: u8) -> bool {
        self.full & (1 << buffer) != 0
    }

    /// Its buffers empty, DATA0 next.
    const fn afresh(&mut self) {
        self.full = 0;
        self.software = 0;
        self.bus = 0;
        self.data1 = false;
        self.setup = false;
        self.overwritten = false;
    }

    /// The status register.
    const fn status(&self) -> u8 {
        let mut s = self.full << 5;
        if self.stalled {
            s |= status::STALLED;
        }
        if self.data1 {
            s |= status::DATA1;
        }
        if self.overwritten {
            s |= status::OVERWRITTEN;
        }
        if self.setup {
            s |= status::SETUP;
        }
        if self.software != 0 {
            s |= status::SECOND;
        }
        s
    }

    /// A transaction went as `how` says, with a packet of toggle `data1`.
    const fn went(&mut self, how: u8, data1: bool) {
        self.error = how | if data1 { HAD_DATA1 } else { 0 } | if self.unread { UNREAD } else { 0 };
        self.unread = true;
    }

    /// A packet of the host's into the bus's buffer.
    fn fill(&mut self, bytes: &[u8]) {
        let b = usize::from(self.bus);
        self.fifo[b][..bytes.len()].copy_from_slice(bytes);
        self.len[b] = bytes.len() as u16;
        self.full |= 1 << self.bus;
        self.bus = self.next(self.bus);
    }
}

/// The controller.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Isp1182 {
    /// The node's steps a second.
    #[fact("the node's steps a second")]
    pub step_hz: u64,
    /// The cable brings its voltage, the chip's supply.
    #[state]
    vbus: bool,
    /// The step the chip says so; 0 once it has, and without a cable.
    #[state]
    vbus_at: u64,
    /// `RESET_N` is low.
    #[state]
    held: bool,
    /// `WAKEUP` is high.
    #[state]
    wakeup: bool,
    /// The command under way.
    #[state]
    command: u8,
    /// Its data bytes so far.
    #[state]
    at: u16,
    /// The value its data bytes are of.
    #[state]
    value: u32,
    /// `Address`.
    #[state]
    address: u8,
    /// The address the bus knows: the one written once the request that gave it has ended.
    #[state]
    known: u8,
    /// The device answers at that address.
    #[state]
    enabled: bool,
    /// `Mode`.
    #[state]
    mode: u8,
    /// `HardwareConfiguration`.
    #[state]
    hardware: u16,
    /// `InterruptEnable`.
    #[state]
    enable: u32,
    /// `Interrupt`, without the bus's level.
    #[state]
    events: u32,
    /// The software's two bytes.
    #[state]
    scratch: u16,
    /// The bus is idle.
    #[state]
    idle: bool,
    /// The chip sleeps.
    #[state]
    asleep: bool,
    /// The step `SUSPEND` rises; 0 when none is due.
    #[state]
    asleep_at: u64,
    /// The registers take no writes until they are unlocked.
    #[state]
    locked: bool,
    /// A SETUP packet waits for its acknowledgement.
    #[state]
    unacknowledged: bool,
    /// The endpoints.
    #[state]
    endpoints: [Endpoint; ENDPOINTS],
    /// Packets taken from the host.
    #[state]
    pub n_in: u64,
    /// Packets sent to it.
    #[state]
    pub n_out: u64,
    /// Commands of a part of the chip that has no model, or of none.
    #[state]
    pub n_unmodelled: u64,
}

impl Isp1182 {
    /// Its known-limitations row (`ngfxe-part-usb::isp1182`).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "isp1182",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// The chip with no cable, at `step_hz` steps a second.
    #[must_use]
    pub const fn new(step_hz: u64) -> Isp1182 {
        let mut endpoints = [Endpoint::new(0); ENDPOINTS];
        endpoints[OUT0] = Endpoint::new(CONTROL_OUT);
        endpoints[IN0] = Endpoint::new(CONTROL_IN);
        Isp1182 {
            step_hz,
            vbus: false,
            vbus_at: 0,
            held: false,
            wakeup: false,
            command: 0,
            at: 0,
            value: 0,
            address: 0,
            known: 0,
            enabled: false,
            mode: 0,
            hardware: HARDWARE,
            enable: 0,
            events: 0,
            scratch: 0,
            idle: false,
            asleep: false,
            asleep_at: 0,
            locked: false,
            unacknowledged: false,
            endpoints,
            n_in: 0,
            n_out: 0,
            n_unmodelled: 0,
        }
    }

    /// The registers and buffers as a reset leaves them; the pins and the counts stay.
    const fn start(&mut self) {
        let was = Isp1182::new(self.step_hz);
        let (vbus, vbus_at, held, wakeup) = (self.vbus, self.vbus_at, self.held, self.wakeup);
        let (n_in, n_out, n_unmodelled) = (self.n_in, self.n_out, self.n_unmodelled);
        *self = was;
        self.vbus = vbus;
        self.vbus_at = vbus_at;
        self.held = held;
        self.wakeup = wakeup;
        self.n_in = n_in;
        self.n_out = n_out;
        self.n_unmodelled = n_unmodelled;
    }

    /// The chip runs: it has its supply and is not held in reset.
    const fn runs(&self) -> bool {
        self.vbus && !self.held
    }

    /// The cable put in or taken out at `now`. Its voltage is the chip's supply.
    pub const fn set_cable(&mut self, plugged: bool, now: u64) {
        if plugged == self.vbus {
            return;
        }
        self.vbus = plugged;
        self.start();
        self.vbus_at = if plugged {
            now + steps(VBUS_US * 1_000, self.step_hz)
        } else {
            0
        };
    }

    /// Whether a cable is in.
    #[must_use]
    pub const fn cable(&self) -> bool {
        self.vbus
    }

    /// `RESET_N` driven to `level`.
    pub const fn set_reset_n(&mut self, level: bool) {
        if !level && !self.held {
            self.start();
        }
        self.held = !level;
    }

    /// `WAKEUP` driven to `level`: its rise wakes a sleeping chip \[C:doc: table 2\]. The host is not woken.
    pub const fn set_wakeup(&mut self, level: bool) {
        if level && !self.wakeup && self.runs() {
            self.wake();
        }
        self.wakeup = level;
    }

    /// `VBUSDET_N`: low while the chip sees the cable's voltage.
    #[must_use]
    pub const fn vbus_n(&self) -> bool {
        !(self.vbus && self.vbus_at == 0)
    }

    /// `INT_N`: low while an enabled interrupt waits.
    #[must_use]
    pub const fn int_n(&self) -> bool {
        !(self.runs() && self.mode & mode::INTENA != 0 && self.events & self.enable != 0)
    }

    /// `SUSPEND`: high while the chip sleeps.
    #[must_use]
    pub const fn suspended(&self) -> bool {
        self.asleep && self.asleep_at == 0
    }

    /// The changes due by `now`.
    pub const fn advance(&mut self, now: u64) {
        if self.vbus_at != 0 && now >= self.vbus_at {
            self.vbus_at = 0;
        }
        if self.asleep_at != 0 && now >= self.asleep_at {
            self.asleep_at = 0;
        }
    }

    /// The next step [`Isp1182::advance`] has work at; `u64::MAX` when none.
    #[must_use]
    pub const fn due(&self) -> u64 {
        match (self.vbus_at, self.asleep_at) {
            (0, 0) => u64::MAX,
            (0, at) | (at, 0) => at,
            (a, b) => {
                if a < b {
                    a
                } else {
                    b
                }
            }
        }
    }

    /// A byte written: to the command port (`a0` high) or the data port, at `now`.
    pub fn write(&mut self, a0: bool, v: u8, now: u64) {
        if !self.runs() {
            return;
        }
        if a0 {
            self.begin(v);
        } else {
            self.data(v, now);
        }
    }

    /// A byte read from the command port (`a0` high, which holds nothing) or the data port.
    pub fn read(&mut self, a0: bool) -> u8 {
        if !self.runs() || a0 {
            return 0;
        }
        let b = self.byte(self.at);
        self.at = self.at.saturating_add(1);
        b
    }

    /// What [`Isp1182::read`] would give, with nothing moved.
    #[must_use]
    pub fn peek(&self, a0: bool) -> u8 {
        if !self.runs() || a0 { 0 } else { self.byte(self.at) }
    }

    /// The command's data byte `at`, one that is read.
    fn byte(&self, at: u16) -> u8 {
        let i = usize::from(self.command & 0x0F);
        if self.command & 0xF0 == command::READ_BUFFER {
            let e = &self.endpoints[i];
            let b = usize::from(e.software);
            return match at {
                0 | 1 => e.len[b].to_le_bytes()[usize::from(at)],
                _ => e.fifo[b].get(usize::from(at) - 2).copied().unwrap_or(0),
            };
        }
        self.value.to_le_bytes().get(usize::from(at)).copied().unwrap_or(0)
    }

    /// The command phase: what a command without data does, and what one that reads latches.
    fn begin(&mut self, c: u8) {
        self.command = c;
        self.at = 0;
        self.value = 0;
        // asleep, or awake and locked: only the unlocking gets through, and what only reads
        let writes = matches!(
            c & 0xF0,
            command::STALL | command::VALIDATE | command::CLEAR | command::UNSTALL
        );
        if self.locked && (writes || matches!(c, command::ACKNOWLEDGE_SETUP | command::RESET)) {
            return;
        }
        let i = usize::from(c & 0x0F);
        match c {
            command::ACKNOWLEDGE_SETUP => self.unacknowledged = false,
            command::RESET => self.start(),
            command::INTERRUPT => {
                self.value = self.events | if self.idle { interrupt::IDLE } else { 0 };
                self.events &= !(interrupt::ENDPOINT - 1);
            }
            command::READ_ENABLE => self.value = self.enable,
            command::READ_MODE => self.value = u32::from(self.mode),
            command::READ_HARDWARE => self.value = u32::from(self.hardware),
            command::READ_ADDRESS => self.value = u32::from(self.address),
            command::READ_SCRATCH => self.value = u32::from(self.scratch),
            command::CHIP_ID => self.value = u32::from(CHIP),
            command::UNLOCK
            | command::WRITE_ADDRESS
            | command::WRITE_MODE
            | command::WRITE_HARDWARE
            | command::WRITE_ENABLE
            | command::WRITE_SCRATCH => {}
            _ => match c & 0xF0 {
                command::WRITE_BUFFER | command::READ_BUFFER | command::WRITE_CONFIG => {}
                command::READ_CONFIG => self.value = u32::from(self.endpoints[i].config),
                command::STALL => self.endpoints[i].stalled = true,
                command::STATUS => {
                    self.value = u32::from(self.endpoints[i].status());
                    self.endpoints[i].overwritten = false;
                    self.events &= !(interrupt::ENDPOINT << i);
                }
                command::STATUS_IMAGE => self.value = u32::from(self.endpoints[i].status()),
                command::VALIDATE => self.validate(i),
                command::CLEAR => self.clear(i),
                command::UNSTALL => {
                    self.endpoints[i].stalled = false;
                    self.endpoints[i].afresh();
                }
                command::ERROR => {
                    self.value = u32::from(self.endpoints[i].error);
                    self.endpoints[i].unread = false;
                }
                _ => self.n_unmodelled += 1,
            },
        }
    }

    /// A data byte written.
    fn data(&mut self, v: u8, now: u64) {
        let at = usize::from(self.at);
        self.at = self.at.saturating_add(1);
        if self.locked && self.command != command::UNLOCK {
            return;
        }
        let i = usize::from(self.command & 0x0F);
        match self.command & 0xF0 {
            command::WRITE_BUFFER => {
                let e = &mut self.endpoints[i];
                let b = usize::from(e.software);
                match at {
                    0 => e.len[b] = u16::from(v),
                    1 => e.len[b] |= u16::from(v) << 8,
                    _ => {
                        if let Some(to) = e.fifo[b].get_mut(at - 2) {
                            *to = v;
                        }
                    }
                }
                return;
            }
            command::WRITE_CONFIG => {
                if at == 0 {
                    self.configure(i, v);
                }
                return;
            }
            _ => {}
        }
        if at < 4 {
            self.value |= u32::from(v) << (8 * at);
        }
        let value = self.value;
        match (self.command, at) {
            (command::WRITE_MODE, 0) => self.set_mode(v, now),
            (command::WRITE_ADDRESS, 0) => {
                self.address = v;
                // the device's own part acts at once, the address when the request that brought it is over
                self.enabled = v & 0x80 != 0;
            }
            (command::WRITE_HARDWARE, 1) => self.hardware = value as u16,
            (command::WRITE_SCRATCH, 1) => self.scratch = value as u16,
            (command::WRITE_ENABLE, 3) => self.enable = value,
            (command::UNLOCK, 1) if value == u32::from(UNLOCK_CODE) => self.locked = false,
            _ => {}
        }
    }

    /// `Mode` written.
    const fn set_mode(&mut self, v: u8, now: u64) {
        if self.mode & mode::GOSUSP != 0 && v & mode::GOSUSP == 0 && self.idle && !self.asleep {
            self.asleep = true;
            self.asleep_at = now + steps(SLEEP_US * 1_000, self.step_hz);
        }
        self.mode = v;
    }

    /// The chip awake, its registers locked, and told so; nothing where it does not sleep.
    const fn wake(&mut self) {
        if self.asleep {
            self.asleep = false;
            self.asleep_at = 0;
            self.locked = true;
            self.events |= interrupt::RESUME;
        }
    }

    /// Endpoint `i`'s configuration written. The control endpoints' is fixed. The last one's lays the buffers out anew,
    /// so whatever they held is gone \[C:doc: 13.1.1\].
    const fn configure(&mut self, i: usize, v: u8) {
        if i != OUT0 && i != IN0 {
            self.endpoints[i].config = v;
        }
        if i == ENDPOINTS - 1 {
            let mut n = IN0 + 1;
            while n < ENDPOINTS {
                self.endpoints[n].afresh();
                n += 1;
            }
        }
    }

    /// Whether a SETUP packet not acknowledged yet keeps the control endpoints' buffers as they are.
    const fn kept(&self, i: usize) -> bool {
        self.unacknowledged && (i == OUT0 || i == IN0)
    }

    /// Endpoint `i`'s buffer goes to the host.
    const fn validate(&mut self, i: usize) {
        if self.kept(i) {
            return;
        }
        let e = &mut self.endpoints[i];
        e.full |= 1 << e.software;
        e.software = e.next(e.software);
    }

    /// Endpoint `i`'s buffer is free again.
    const fn clear(&mut self, i: usize) {
        if self.kept(i) {
            return;
        }
        let e = &mut self.endpoints[i];
        if e.is_full(e.software) {
            e.full &= !(1 << e.software);
            e.software = e.next(e.software);
        }
        e.setup = false;
    }

    /// The index of the endpoint the bus calls `number` in the direction `to_host`, where there is one at `address`.
    fn index(&self, address: u8, number: u8, to_host: bool) -> Option<usize> {
        if !self.connected() || !self.enabled || address != self.known || self.asleep {
            return None;
        }
        if number == 0 {
            return Some(if to_host { IN0 } else { OUT0 });
        }
        let i = usize::from(number) + 1;
        let e = self.endpoints.get(i)?;
        (e.enabled() && e.sends() == to_host).then_some(i)
    }

    /// Endpoint `i`'s interrupt.
    const fn event(&mut self, i: usize) {
        self.events |= interrupt::ENDPOINT << i;
    }
}

impl Device for Isp1182 {
    fn connected(&self) -> bool {
        self.runs() && (self.mode & mode::SOFTCT != 0 || self.hardware & EXTERNAL_PULL_UP != 0)
    }

    /// The endpoints but the control ones are gone, the address is 0; the mode, the enables and `Address` stay
    /// \[C:doc: 13.1\].
    fn reset(&mut self) {
        self.wake();
        self.idle = false;
        for (i, e) in self.endpoints.iter_mut().enumerate() {
            *e = Endpoint::new(match i {
                OUT0 => CONTROL_OUT,
                IN0 => CONTROL_IN,
                _ => 0,
            });
        }
        self.known = 0;
        self.enabled = true;
        self.unacknowledged = false;
        self.events = self.events & (interrupt::ENDPOINT - 1) | interrupt::RESET;
    }

    fn suspend(&mut self, idle: bool) {
        if idle == self.idle {
            return;
        }
        self.idle = idle;
        if idle {
            self.events |= interrupt::SUSPEND;
        } else {
            self.wake();
            self.events |= interrupt::RESUME;
        }
    }

    fn ready(&self, address: u8, endpoint: u8) -> bool {
        let to_host = endpoint & TO_HOST != 0;
        self.index(address, endpoint & NUMBER, to_host).is_none_or(|i| {
            let e = &self.endpoints[i];
            e.stalled || e.is_full(e.bus) == to_host
        })
    }

    /// Taken whatever the buffer holds; it ends a stall of the control endpoints and empties the one to the host
    /// \[C:doc: 10.5, 13.2.3\].
    fn setup(&mut self, address: u8, packet: &[u8; SETUP_LEN]) -> Handshake {
        if self.index(address, 0, false).is_none() {
            return Handshake::Silent;
        }
        let again = self.unacknowledged;
        for i in [OUT0, IN0] {
            let e = &mut self.endpoints[i];
            e.stalled = false;
            e.afresh();
        }
        let e = &mut self.endpoints[OUT0];
        e.fill(packet);
        e.setup = true;
        e.overwritten = again;
        e.data1 = true;
        e.went(WENT_WELL, false);
        self.endpoints[IN0].data1 = true;
        self.unacknowledged = true;
        self.n_in += 1;
        self.event(OUT0);
        Handshake::Ack
    }

    fn take(&mut self, address: u8, number: u8, data1: bool, bytes: &[u8]) -> Handshake {
        let Some(i) = self.index(address, number, false) else {
            return Handshake::Silent;
        };
        let e = &mut self.endpoints[i];
        if e.stalled {
            return Handshake::Stall;
        }
        if e.is_full(e.bus) {
            return Handshake::Nak;
        }
        if bytes.len() > e.size() {
            e.went(TOO_LONG, data1);
            return Handshake::Silent;
        }
        if data1 != e.data1 {
            // a packet that came before, by its toggle: acknowledged and dropped
            e.went(WRONG_TOGGLE, data1);
            return Handshake::Ack;
        }
        e.fill(bytes);
        e.setup = false;
        e.data1 = !data1;
        e.went(WENT_WELL, data1);
        self.n_in += 1;
        self.event(i);
        Handshake::Ack
    }

    fn give(&mut self, address: u8, number: u8, out: &mut [u8; PACKET_MAX]) -> Given {
        let Some(i) = self.index(address, number, true) else {
            return Given::Silent;
        };
        let e = &mut self.endpoints[i];
        if e.stalled {
            return Given::Stall;
        }
        if !e.is_full(e.bus) {
            return Given::Nak;
        }
        let b = usize::from(e.bus);
        let len = usize::from(e.len[b]).min(e.size());
        out[..len].copy_from_slice(&e.fifo[b][..len]);
        let data1 = e.data1;
        e.full &= !(1 << e.bus);
        e.bus = e.next(e.bus);
        e.data1 = !data1;
        e.went(WENT_WELL, data1);
        if i == IN0 {
            self.known = self.address & 0x7F;
        }
        self.n_out += 1;
        self.event(i);
        Given::Packet { len, data1 }
    }
}
