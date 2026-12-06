// SPDX-License-Identifier: MPL-2.0

//! The devices' behaviour (their types stay with the SoC's vocabulary): the keypad's FIFO, the display
//! interface's command and parameter bytes, the interrupt controller's latches, the power supervisor's
//! register, each with its register table and `impl Device`; the timer's ticks; the set's dispatch.

use super::*;

impl Keypad {
    fn event_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        if self.n == 0 {
            return NO_EVENT;
        }
        let e = self.fifo[usize::from(self.head)];
        self.head = (self.head + 1) % self.fifo.len() as u8;
        self.n -= 1;
        u32::from(e)
    }

    /// An event in; `false` when the FIFO is full (lost).
    pub(super) fn push(&mut self, code: u32, down: bool) -> bool {
        if usize::from(self.n) == self.fifo.len() {
            self.n_lost += 1;
            return false;
        }
        let at = (usize::from(self.head) + usize::from(self.n)) % self.fifo.len();
        self.fifo[at] = (code as u16 & 0xFF) | if down { EVENT_DOWN as u16 } else { 0 };
        self.n += 1;
        self.n_events += 1;
        true
    }
}

regs! {
    const KEYPAD_REGS: RegTable<Keypad> = "keypad" {
        0x00 KEYEVENT L1 off r(Keypad::event_rd);
    }
}

impl Device for Keypad {
    const FIDELITY: Fidelity = Fidelity {
        device: "toy-keypad",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        KEYPAD_REGS.read(self, a, fx)
    }
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        KEYPAD_REGS.write(self, a, v, fx);
    }
    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Keypad::default();
    }
}

impl LcdIf {
    fn cmd_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.lcd.write(false, v as u8);
    }
    fn data_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.lcd.write(true, v as u8);
    }
}

regs! {
    const LCDIF_REGS: RegTable<LcdIf> = "lcdif" {
        0x00 LCDCMD  L1 off w(LcdIf::cmd_wr);
        0x02 LCDDATA L1 off w(LcdIf::data_wr);
    }
}

impl Device for LcdIf {
    const FIDELITY: Fidelity = Fidelity {
        device: "toy-lcdif",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        LCDIF_REGS.read(self, a, fx)
    }
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        LCDIF_REGS.write(self, a, v, fx);
    }
    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        None
    }
    fn reset(&mut self, kind: ResetKind, _: &mut Ctx) {
        self.lcd.reset(kind);
    }
}

impl Intc {
    fn pend_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.pending
    }
    fn ack_wr(&mut self, _: &Access, fx: &mut Effects, v: u32) {
        fx.lower(NetId(v as u16));
    }
}

regs! {
    const INTC_REGS: RegTable<Intc> = "intc" {
        0x00 PEND L1 off r(Intc::pend_rd);
        0x02 ACK  L1 off w(Intc::ack_wr);
    }
}

impl Device for Intc {
    const FIDELITY: Fidelity = Fidelity {
        device: "toy-intc",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        INTC_REGS.read(self, a, fx)
    }
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        INTC_REGS.write(self, a, v, fx);
    }
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        (off == INTC_PEND).then_some(self.pending)
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = Intc::default();
    }
}

impl Power {
    fn off_wr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if v & 1 != 0 {
            self.off_pending = true;
        }
    }
}

regs! {
    const POWER_REGS: RegTable<Power> = "power" {
        0x00 PWROFF L1 off w(Power::off_wr);
    }
}

impl Device for Power {
    const FIDELITY: Fidelity = Fidelity {
        device: "toy-power",
        rung: Rung::L1,
        target: Rung::L1,
    };
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        POWER_REGS.read(self, a, fx)
    }
    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        POWER_REGS.write(self, a, v, fx);
    }
    fn peek(&self, _: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.mode))
    }
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {}
}

impl Timed for Timer {
    fn next_due(&self) -> Time {
        if self.next == u64::MAX {
            Time::NEVER
        } else {
            Time(self.next * TICKS_PER_STEP)
        }
    }
    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        while self.next != u64::MAX && self.next * TICKS_PER_STEP <= now.0 {
            self.next += TIMER_STEPS;
            self.fired += 1;
            cx.fx.raise(NET_TIMER); // tick context: applied at the node's drain
        }
    }
}

impl DeviceSet for Devs {
    fn read(&mut self, dev: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        match dev.0 {
            0 => Device::read(&mut self.keypad, a, fx),
            1 => Device::read(&mut self.lcdif, a, fx),
            2 => Device::read(&mut self.intc, a, fx),
            _ => Device::read(&mut self.power, a, fx),
        }
    }
    fn write(&mut self, dev: DevId, a: &Access, v: u32, _: &mut Stores, fx: &mut Effects) {
        match dev.0 {
            0 => Device::write(&mut self.keypad, a, v, fx),
            1 => Device::write(&mut self.lcdif, a, v, fx),
            2 => Device::write(&mut self.intc, a, v, fx),
            _ => Device::write(&mut self.power, a, v, fx),
        }
    }
    fn raise(&mut self, net: NetId) {
        self.intc.pending |= 1 << net.0;
        self.intc.n_raise += 1;
    }
    fn lower(&mut self, net: NetId) {
        self.intc.pending &= !(1 << net.0);
    }
}

impl EffectSink for Devs {
    fn raise(&mut self, net: NetId) {
        DeviceSet::raise(self, net);
    }
    fn lower(&mut self, net: NetId) {
        DeviceSet::lower(self, net);
    }
    fn bus_change(&mut self, _: ngfxe_emu_core::BusChange) {}
}
