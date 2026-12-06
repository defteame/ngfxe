// SPDX-License-Identifier: MPL-2.0

//! The T=0 engine, with its counters.
//!
//! The ATR passes every check of the firmware's L2 ATR parser (04.08 `0x015837B6`) \[C\] for the checks: TS = 3B
//! (direct convention), T0 = 0x22 (TB1 present and two historical bytes), TB1 = 0x00 (no Vpp), no TA1 (Fd/Dd = 372
//! clocks per etu, no PPS needed) and no TD1 (T=0 only).
//!
//! Procedure bytes: a command that sends data (GSM 11.11 case 3) is acknowledged with its INS, then takes P3 bytes. A
//! command whose backend answers `90 00` with data (case 2) sends INS, exactly P3 bytes (P3 = 0 means 256; bytes the
//! backend did not give are `FF`), then the status word. Anything else sends the status word alone. A PPS right after
//! the ATR is echoed and changes the etu (ISO 7816-3 §9.3).

use ngfxe_emu_core::{Fidelity, ResultCode, Rung};
use ngfxe_emu_state::{Visit, Visitor};

/// The longest reply the queue holds (ACK + 256 + SW, with room). The ring keeps one slot empty, so 599 characters fit.
pub const OUTQ_LEN: usize = 600;
/// A command's data, and a response's.
pub const DATA_MAX: usize = 300;
/// The longest ATR.
pub const ATR_MAX: usize = 33;
/// The command buffer an APDU reaches its backend in: the 5-byte header and the data.
pub const CMD_MAX: usize = 5 + DATA_MAX;

/// The `sim.card` section's version.
pub const STATE_VERSION: u32 = 1;
/// The card engine's section leaf (`sim.card` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sim.card", STATE_VERSION);

/// The default ATR, `3B 22 00 14 50`.
const DEFAULT_ATR: [u8; 5] = [0x3B, 0x22, 0x00, 0x14, 0x50];

/// ISO 7816-3 Fi (clocks) by TA1's high nibble.
const FI: [u16; 16] = [
    372, 372, 558, 744, 1116, 1488, 1860, 0, 0, 512, 768, 1024, 1536, 2048, 0, 0,
];
/// ISO 7816-3 Di by TA1's low nibble.
const DI: [u8; 16] = [0, 1, 2, 4, 8, 16, 32, 64, 12, 20, 0, 0, 0, 0, 0, 0];

/// Where the engine is in a command (stored as a `u8`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum T0State {
    /// Unpowered.
    Off = 0,
    /// Collecting a 5-byte command header.
    Hdr = 1,
    /// Collecting the command's data bytes.
    Data = 2,
    /// A PPS exchange after the ATR.
    Pps = 3,
}

/// What the card's file system answers.
pub trait ApduBackend {
    /// One command: `cmd[..n]` is the 5-byte header plus, for a command that sends data (case 3), its P3 data bytes;
    /// the rest of the buffer is not the command's. Writes response data (case 2) to `rsp` and returns its length
    /// and the status word `SW1 << 8 | SW2`.
    fn apdu(&mut self, cmd: &[u8; CMD_MAX], n: usize, rsp: &mut [u8; DATA_MAX]) -> (u16, usize);
    /// A cold reset (power-on). A backend may have none; the default does nothing.
    fn reset(&mut self) {}
}

/// The engine's state without its backend: the `sim.card` section. It holds the power, where it is in a command, the
/// data and the characters queued for the phone (whole buffers, stale bytes included), the ATR, a PPS and its etu, and
/// the counters.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct T0Engine {
    powered: bool,
    state: u8,
    hdr: [u8; 5],
    hdr_n: u32,
    data: [u8; DATA_MAX],
    data_n: u32,
    data_want: u32,
    outq: [u8; OUTQ_LEN],
    out_head: u32,
    out_tail: u32,
    atr: [u8; ATR_MAX],
    atr_n: u32,
    pps: [u8; 6],
    pps_n: u32,
    pps_allowed: bool,
    etu_clocks: u32,
    n_apdu: u64,
    n_pps: u64,
    n_outq_overflow: u64,
    last_sw: u16,
    last_ins: u8,
}

impl Default for T0Engine {
    /// Everything zero but the default ATR and 372 clocks an etu.
    fn default() -> Self {
        let mut atr = [0u8; ATR_MAX];
        atr[..DEFAULT_ATR.len()].copy_from_slice(&DEFAULT_ATR);
        T0Engine {
            powered: false,
            state: T0State::Off as u8,
            hdr: [0; 5],
            hdr_n: 0,
            data: [0; DATA_MAX],
            data_n: 0,
            data_want: 0,
            outq: [0; OUTQ_LEN],
            out_head: 0,
            out_tail: 0,
            atr,
            atr_n: DEFAULT_ATR.len() as u32,
            pps: [0; 6],
            pps_n: 0,
            pps_allowed: false,
            etu_clocks: 372,
            n_apdu: 0,
            n_pps: 0,
            n_outq_overflow: 0,
            last_sw: 0,
            last_ins: 0,
        }
    }
}

/// The commands that send data to the card (GSM 11.11 case 3): the card acknowledges the header, then takes P3 bytes.
const fn ins_sends_data(ins: u8) -> bool {
    matches!(
        ins,
        0xA4 | 0xD6 | 0xDC | 0xA2 | 0x32 | 0x20 | 0x24 | 0x26 | 0x28 | 0x2C | 0x88 | 0x10 | 0xC2 | 0x14
    )
}

/// The etu a PPS asks for: F / D from TA1, or 372 where the table has no value.
fn pps_etu(ta1: u8) -> u32 {
    let f = u32::from(FI[usize::from(ta1 >> 4)]);
    let d = u32::from(DI[usize::from(ta1 & 15)]);
    if f != 0 && d != 0 { f / d } else { 372 }
}

impl T0Engine {
    fn outq_push(&mut self, b: u8) {
        let n = (self.out_tail + 1) % OUTQ_LEN as u32;
        if n == self.out_head {
            self.n_outq_overflow = self.n_outq_overflow.wrapping_add(1);
            return;
        }
        self.outq[self.out_tail as usize] = b;
        self.out_tail = n;
    }

    /// Characters queued for the phone.
    #[must_use]
    pub fn out_pending(&self) -> u32 {
        (self.out_tail + OUTQ_LEN as u32 - self.out_head) % OUTQ_LEN as u32
    }

    /// The next character for the phone, `FF` when none is queued.
    pub fn out_pop(&mut self) -> u8 {
        if self.out_head == self.out_tail {
            return 0xFF;
        }
        let b = self.outq[self.out_head as usize];
        self.out_head = (self.out_head + 1) % OUTQ_LEN as u32;
        b
    }

    fn power<B: ApduBackend>(&mut self, be: &mut B, on: bool) {
        if on == self.powered {
            return; // only an edge does anything
        }
        self.powered = on;
        self.out_head = 0;
        self.out_tail = 0;
        self.hdr_n = 0;
        self.data_n = 0;
        self.pps_n = 0;
        self.etu_clocks = 372;
        if !on {
            self.state = T0State::Off as u8;
            return;
        }
        be.reset();
        for i in 0..self.atr_n as usize {
            self.outq_push(self.atr[i]);
        }
        self.state = T0State::Hdr as u8;
        self.pps_allowed = true;
    }

    fn exec_apdu<B: ApduBackend>(&mut self, be: &mut B) {
        let mut cmd = [0u8; CMD_MAX];
        let mut rsp = [0u8; DATA_MAX];
        let data_n = self.data_n as usize;
        cmd[..5].copy_from_slice(&self.hdr);
        cmd[5..5 + data_n].copy_from_slice(&self.data[..data_n]);
        let (sw, rn) = be.apdu(&cmd, 5 + data_n, &mut rsp);
        // A backend reports no more than its buffer holds; a longer count is cut to it.
        let rn = rn.min(DATA_MAX);
        self.n_apdu = self.n_apdu.wrapping_add(1);
        self.last_sw = sw;
        self.last_ins = self.hdr[1];
        if !ins_sends_data(self.hdr[1]) && sw == 0x9000 && rn > 0 {
            // Case 2: procedure byte (ACK = INS), exactly P3 data bytes (P3 = 0 means 256), then SW.
            let want = if self.hdr[4] != 0 {
                usize::from(self.hdr[4])
            } else {
                256
            };
            self.outq_push(self.hdr[1]);
            // the backend's bytes, then FF up to P3
            for b in rsp.iter().take(rn).copied().chain(core::iter::repeat(0xFF)).take(want) {
                self.outq_push(b);
            }
        }
        self.outq_push((sw >> 8) as u8);
        self.outq_push(sw as u8);
    }

    fn rx<B: ApduBackend>(&mut self, be: &mut B, b: u8) {
        if !self.powered {
            return;
        }
        match self.state {
            s if s == T0State::Hdr as u8 => {
                if self.hdr_n == 0 && self.pps_allowed && b == 0xFF {
                    // PPSS
                    self.state = T0State::Pps as u8;
                    self.pps[0] = b;
                    self.pps_n = 1;
                    return;
                }
                self.pps_allowed = false;
                self.hdr[self.hdr_n as usize] = b;
                self.hdr_n += 1;
                if self.hdr_n < 5 {
                    return;
                }
                self.hdr_n = 0;
                self.data_n = 0;
                if ins_sends_data(self.hdr[1]) && self.hdr[4] > 0 {
                    self.data_want = u32::from(self.hdr[4]);
                    self.state = T0State::Data as u8;
                    self.outq_push(self.hdr[1]); // ACK: send all of it
                    return;
                }
                self.exec_apdu(be);
            }
            s if s == T0State::Data as u8 => {
                if (self.data_n as usize) < DATA_MAX {
                    self.data[self.data_n as usize] = b;
                }
                self.data_n += 1;
                if self.data_n < self.data_want {
                    return;
                }
                self.state = T0State::Hdr as u8;
                self.exec_apdu(be);
            }
            s if s == T0State::Pps as u8 => {
                self.pps[self.pps_n as usize] = b;
                self.pps_n += 1;
                let p0 = if self.pps_n > 1 { self.pps[1] } else { 0 };
                let need = 3 + u32::from(p0 & 0x10 != 0) + u32::from(p0 & 0x20 != 0) + u32::from(p0 & 0x40 != 0);
                if self.pps_n < need {
                    return;
                }
                // A successful exchange echoes the request (ISO 7816-3 §9.3).
                for i in 0..self.pps_n as usize {
                    self.outq_push(self.pps[i]);
                }
                self.etu_clocks = if p0 & 0x10 != 0 { pps_etu(self.pps[2]) } else { 372 };
                self.n_pps = self.n_pps.wrapping_add(1);
                self.pps_allowed = false;
                self.state = T0State::Hdr as u8;
                self.pps_n = 0;
            }
            _ => {}
        }
    }

    /// Whether VCC is on.
    #[must_use]
    pub const fn powered(&self) -> bool {
        self.powered
    }

    /// Where the engine is (a [`T0State`] stored as `u8`; a value outside the enum does nothing).
    #[must_use]
    pub const fn state(&self) -> u8 {
        self.state
    }

    /// Clocks an etu: 372 until a PPS changes it.
    #[must_use]
    pub const fn etu_clocks(&self) -> u32 {
        self.etu_clocks
    }

    /// Commands executed.
    #[must_use]
    pub const fn n_apdu(&self) -> u64 {
        self.n_apdu
    }

    /// Characters the full queue dropped.
    #[must_use]
    pub const fn n_outq_overflow(&self) -> u64 {
        self.n_outq_overflow
    }
}

/// Refuses a loaded count or index that would take the engine outside one of its arrays; the engine's own operation
/// never produces one.
fn check(v: &mut dyn Visitor, what: &str, got: u32, max: u32) -> bool {
    if v.loading() && v.ok() && got > max {
        let why = alloc::format!(
            "section {}: {what} reads {got}, past its array (at most {max})",
            v.section()
        );
        v.fail(ResultCode::ErrFormat, why);
        return false;
    }
    v.ok()
}

/// The `sim.card` section, field by field; a count or index is stored only once it is known to fit.
impl Visit for T0Engine {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("c->powered");
        v.bool(&mut self.powered);
        v.field("c->state");
        v.u8(&mut self.state);
        v.field("c->hdr");
        v.bytes(&mut self.hdr);
        let mut hdr_n = self.hdr_n;
        v.field("c->hdr_n");
        v.u32(&mut hdr_n);
        if !check(v, "the header count", hdr_n, 4) {
            return;
        }
        self.hdr_n = hdr_n;
        v.field("c->data");
        v.bytes(&mut self.data);
        let (mut data_n, mut data_want) = (self.data_n, self.data_want);
        v.field("c->data_n");
        v.u32(&mut data_n);
        v.field("c->data_want");
        v.u32(&mut data_want);
        if !check(v, "the data count", data_n, DATA_MAX as u32)
            || !check(v, "the data wanted", data_want, DATA_MAX as u32)
        {
            return;
        }
        (self.data_n, self.data_want) = (data_n, data_want);
        v.field("c->outq");
        v.bytes(&mut self.outq);
        let (mut head, mut tail) = (self.out_head, self.out_tail);
        v.field("c->out_head");
        v.u32(&mut head);
        v.field("c->out_tail");
        v.u32(&mut tail);
        if !check(v, "the queue's head", head, OUTQ_LEN as u32 - 1)
            || !check(v, "the queue's tail", tail, OUTQ_LEN as u32 - 1)
        {
            return;
        }
        (self.out_head, self.out_tail) = (head, tail);
        v.field("c->atr");
        v.bytes(&mut self.atr);
        let mut atr_n = self.atr_n;
        v.field("c->atr_n");
        v.u32(&mut atr_n);
        if !check(v, "the ATR's length", atr_n, ATR_MAX as u32) {
            return;
        }
        self.atr_n = atr_n;
        v.field("c->pps");
        v.bytes(&mut self.pps);
        let mut pps_n = self.pps_n;
        v.field("c->pps_n");
        v.u32(&mut pps_n);
        if !check(v, "the PPS count", pps_n, 5) {
            return;
        }
        self.pps_n = pps_n;
        v.field("c->pps_allowed");
        v.bool(&mut self.pps_allowed);
        v.field("c->etu_clocks");
        v.u32(&mut self.etu_clocks);
        v.field("c->n_apdu");
        v.u64(&mut self.n_apdu);
        v.field("c->n_pps");
        v.u64(&mut self.n_pps);
        v.field("c->n_outq_overflow");
        v.u64(&mut self.n_outq_overflow);
        v.field("c->last_sw");
        v.u16(&mut self.last_sw);
        v.field("c->last_ins");
        v.u8(&mut self.last_ins);
    }
}

/// A SIM card: the T=0 engine and the application behind it. They are two sections: [`SimCard::engine_mut`] is
/// `sim.card`, and the backend has its own (`sim.minisim` for the built-in card).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct SimCard<B> {
    engine: T0Engine,
    backend: B,
}

impl<B> SimCard<B> {
    /// The model's fidelity, L1 and its target: the characters and their order are exact; their timing is the UART's.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "simcard",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// A card in front of `backend`: unpowered, the default ATR, 372 clocks an etu.
    #[must_use]
    pub fn new(backend: B) -> SimCard<B> {
        SimCard {
            engine: T0Engine::default(),
            backend,
        }
    }

    /// The engine (read-only).
    #[must_use]
    pub const fn engine(&self) -> &T0Engine {
        &self.engine
    }

    /// The engine: the `sim.card` section's model.
    pub fn engine_mut(&mut self) -> &mut T0Engine {
        &mut self.engine
    }

    /// The application behind the engine.
    #[must_use]
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// The application behind the engine: its section's model.
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }
}

/// The card's contacts, all the phone's SIM UART sees: VCC, one character in, the characters queued out. The node
/// implements the UART's port (`ngfxe-ip-upp`'s `simif::SimContacts`) over these.
impl<B: ApduBackend> SimCard<B> {
    /// VCC. A rising edge is a cold reset and queues the ATR; only an edge does anything.
    pub fn power(&mut self, on: bool) {
        self.engine.power(&mut self.backend, on);
    }

    /// One character from the phone.
    pub fn rx(&mut self, b: u8) {
        self.engine.rx(&mut self.backend, b);
    }

    /// Characters the card has queued for the phone.
    #[must_use]
    pub fn out_pending(&self) -> u32 {
        self.engine.out_pending()
    }

    /// The next character for the phone; `FF` when none is queued.
    pub fn out_pop(&mut self) -> u8 {
        self.engine.out_pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No backend: every command answers `6F 00`, a reset does nothing.
    #[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
    struct NoBackend;

    impl ApduBackend for NoBackend {
        fn apdu(&mut self, _: &[u8; CMD_MAX], _: usize, _: &mut [u8; DATA_MAX]) -> (u16, usize) {
            (0x6F00, 0)
        }
    }

    #[test]
    fn the_etu_table_is_isos() {
        assert_eq!(pps_etu(0x94), 64);
        assert_eq!(pps_etu(0x11), 372);
        assert_eq!(pps_etu(0x70), 372, "Fi 0 in the table: 372");
        assert_eq!(pps_etu(0x1A), 372, "Di 0 in the table: 372");
        assert_eq!(pps_etu(0x18), 31);
    }

    #[test]
    fn no_backend_answers_6f00() {
        let mut c = SimCard::new(NoBackend);
        c.power(true);
        while c.out_pending() > 0 {
            let _ = c.out_pop();
        }
        for b in [0xA0, 0xF2, 0x00, 0x00, 0x16] {
            c.rx(b);
        }
        assert_eq!([c.out_pop(), c.out_pop(), c.out_pop()], [0x6F, 0x00, 0xFF]);
        assert_eq!(c.engine().n_apdu(), 1);
    }

    #[test]
    fn a_full_queue_counts_what_it_drops() {
        let mut c = SimCard::new(NoBackend);
        c.power(true); // 5 ATR bytes queued
        for _ in 0..300 {
            for b in [0xA0, 0xF2, 0x00, 0x00, 0x16] {
                c.rx(b);
            }
        }
        assert_eq!(c.out_pending(), 599);
        assert_eq!(c.engine().n_outq_overflow(), 5 + 600 - 599);
    }
}
