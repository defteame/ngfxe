// SPDX-License-Identifier: MPL-2.0

//! The agent: the display words that paint a block, the debug port's two registers, the toy processor's
//! fixed program (power-on, one instruction at a time, a key pressed), `impl Processor` and `impl RunOn`.

use super::*;

/// The display words that paint a `w` × `h` block at `(x, y)` in `colour`: CASET, PASET, RAMWR and two bytes a cell —
/// word `i` of the stream, `None` past its end.
fn paint_word(x: u8, y: u8, w: u8, h: u8, colour: u16, i: u32) -> Option<(bool, u8)> {
    let cells = u32::from(w) * u32::from(h);
    Some(match i {
        0 => (false, 0x2A),
        1 => (true, x),
        2 => (true, x + w - 1),
        3 => (false, 0x2B),
        4 => (true, y),
        5 => (true, y + h - 1),
        6 => (false, 0x2C),
        _ if i - 7 < 2 * cells => (
            true,
            if (i - 7).is_multiple_of(2) {
                (colour >> 8) as u8
            } else {
                colour as u8
            },
        ),
        _ => return None,
    })
}

impl DebugPort for Regs {
    fn reg_count(&self) -> usize {
        2
    }
    fn reg_name(&self, i: usize) -> &str {
        ["task", "word"].get(i).copied().unwrap_or("")
    }
    fn reg(&self, i: usize) -> Option<u64> {
        [self.task, self.i].get(i).copied()
    }
    fn set_reg(&mut self, _: usize, _: u64) -> bool {
        false
    }
    fn pc(&self) -> u64 {
        (self.task << 32) | self.i
    }
    fn add_breakpoint(&mut self, _: u64, _: bool) -> bool {
        false
    }
    fn remove_breakpoint(&mut self, _: u64, _: bool) -> bool {
        false
    }
}

impl Cpu {
    pub(super) fn power_on() -> Cpu {
        Cpu {
            gate: 0,
            next: 0,
            task: TASK_BOOT,
            i: 0,
            block: [0, 0, VIEW.cols, VIEW.rows, BACKGROUND],
            code: 0,
            places: 0,
            cursor: false,
            n_keys: 0,
            n_ticks: 0,
            retired: 0,
            irq: 0,
            dbg: Regs::default(),
        }
    }

    fn paint(&mut self, (x, y): (u8, u8), w: u8, h: u8, colour: u16) {
        self.task = TASK_PAINT;
        self.i = 0;
        self.block = [u16::from(x), u16::from(y), u16::from(w), u16::from(h), colour];
    }

    fn block_word(&self) -> Option<(bool, u8)> {
        let [x, y, w, h, c] = self.block;
        paint_word(x as u8, y as u8, w as u8, h as u8, c, self.i)
    }

    /// One instruction at `t`: one bus access, or none (a decision, a wait).
    fn execute<D: DeviceSet, O: BusObserver>(&mut self, bus: &mut Bus<'_, D, O>, t: Time) {
        let ac = AccessCtx {
            master: MasterId::MCU,
            origin: Origin {
                pc: (u32::from(self.task) << 24) | (self.i & 0xFF_FFFF),
                lr: 0,
                mode: 0,
            },
            attrs: AccessAttrs::CPU,
            time: t,
        };
        let lcd = |bus: &mut Bus<'_, D, O>, (data, b): (bool, u8)| {
            bus.write16(&ac, LCDIF + if data { LCD_DATA } else { LCD_CMD }, u16::from(b));
        };
        match self.task {
            TASK_BOOT => match BOOT_WORDS.get(self.i as usize) {
                Some(&w) => {
                    lcd(bus, w);
                    self.i += 1;
                }
                // the boot's paint: the whole view, the background (the block power-on set)
                None => {
                    self.task = TASK_PAINT;
                    self.i = 0;
                    self.execute(bus, t);
                }
            },
            TASK_PAINT => match self.block_word() {
                Some(w) => {
                    lcd(bus, w);
                    self.i += 1;
                }
                None => {
                    self.task = TASK_IDLE;
                    self.i = 0;
                    self.execute(bus, t);
                }
            },
            TASK_LOG => {
                let at = (self.places.wrapping_sub(1) * 4) % RAM_BYTES as u32;
                bus.write32(&ac, RAM + at, self.code);
                self.task = TASK_PAINT;
                self.i = 0;
            }
            TASK_ACK_KEY => {
                bus.write16(&ac, INTC + INTC_ACK, NET_KEY.0);
                self.task = TASK_IDLE;
            }
            TASK_OFF => {
                if self.i == 0 {
                    bus.write16(&ac, POWER + POWER_OFF, 1);
                    self.i = 1;
                } else {
                    // switched off at the next device phase: wait, the clock stopped, until power-on resets it
                    self.gate |= GateReasons::CLOCK_CONTROL.0;
                }
            }
            _ => {
                if self.irq & (1 << NET_KEY.0) != 0 {
                    let e = u32::from(bus.read16(&ac, KEYPAD + KEY_EVENT));
                    if e == NO_EVENT {
                        self.task = TASK_ACK_KEY;
                    } else if e & EVENT_DOWN != 0 {
                        self.key(e & 0xFF);
                    }
                } else if self.irq & (1 << NET_TIMER.0) != 0 {
                    bus.write16(&ac, INTC + INTC_ACK, NET_TIMER.0);
                    self.n_ticks += 1;
                    self.cursor = !self.cursor;
                    let colour = if self.cursor { CURSOR } else { BACKGROUND };
                    self.paint(place(self.places), 2, PLACE_H, colour);
                } else {
                    // nothing to do: wait for an interrupt, the clock stopped
                    self.gate |= GateReasons::CLOCK_CONTROL.0;
                }
            }
        }
    }

    /// A key pressed: a digit is logged in RAM and painted at the next place; the power key switches the phone off.
    fn key(&mut self, code: u32) {
        self.n_keys += 1;
        if code == key::POWER {
            self.task = TASK_OFF;
            self.i = 0;
        } else if (key::DIGIT_0..=key::DIGIT_9).contains(&code) {
            let at = place(self.places);
            self.places += 1;
            self.cursor = false;
            self.paint(at, PLACE_W, PLACE_H, key_colour(code));
            self.code = code;
            self.task = TASK_LOG;
        }
    }
}

impl Processor for Cpu {
    fn set_irq_inputs(&mut self, lines: IrqInputs) {
        self.irq = lines.0;
    }
    fn reset(&mut self, _: ResetKind) {
        *self = Cpu::power_on();
    }
    fn invalidate_code(&mut self, _: AddrRange) {}
    fn visit(&mut self, v: &mut dyn Visitor) {
        Visit::visit(self, v);
    }
    fn debug(&mut self) -> &mut dyn DebugPort {
        self.dbg = Regs {
            task: u64::from(self.task),
            i: u64::from(self.i),
        };
        &mut self.dbg
    }
}

impl<D: DeviceSet, O: BusObserver> RunOn<Bus<'_, D, O>> for Cpu {
    /// Runs every instruction that starts before `limit`, one a step from its own next step, while its clock runs.
    fn run(&mut self, bus: &mut Bus<'_, D, O>, limit: Time) -> RunExit {
        loop {
            if self.gate != 0 {
                return RunExit::Gated;
            }
            let t = Time(self.next * TICKS_PER_STEP);
            if t >= limit {
                return RunExit::Limit;
            }
            self.execute(bus, t);
            self.next += 1;
            self.retired += 1;
        }
    }
}
