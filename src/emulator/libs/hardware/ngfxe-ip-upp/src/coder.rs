// SPDX-License-Identifier: MPL-2.0

//! CODER at `0x06010300` (DSP ports `0x8180`–`0x8185`): the UPP body's coder, a hardware accelerator the DSP drives
//! \[S: its name, `HW_CoderInt`\]. In LLE mode it has named latches ([`crate::lle::Latches`]) and the fire code's unit
//! ([`CoderUnit`]).
//!
//! The DSP uses it for the fire code of 45.003 §4.1.2, both ways \[C: the six builds' `rf-traffic` and code; addresses
//! RM-37 03.10's\]. Each xCCH block the DSP decodes, from the SCH on, is checked: `CODERRCR` ← `0x300`, fourteen words
//! through `CODERDR` (the block's 184 bits and 40 parity bits in 44.004's order: a word two octets, the first in the
//! low byte, each from its least significant bit), `CODERRCR` ← 1, `CODERCR` ← `0x1205`. The DSP waits for `CODERCR`
//! bit 15 to rise (`0x42C8A0`) and fall, reads the verdict in bits 15–13 ([`CR_GOOD`], [`CR_TRAPPED`], [`CR_BAD`]) and
//! repairs a trapped burst from `CODERBEPR` and `CODERBMR` ([`BEPR_BASE`]). It complements the received parity first
//! (`0x844ECA`–`0x844ED6`), so the unit checks the plain remainder \[D: an intact block's parity equals d(D)·D⁴⁰ mod
//! g(D), measured on the default cell's System Information\].
//!
//! Each uplink block is encoded (`0x83AABD`): twelve words (the block's 184 bits and a pad octet), `CODERCR` ←
//! `0x1106`, and after the wait three words out (`CODERRCR` ← `0x200`, `0x42C909`) holding the remainder's 40 bits. The
//! DSP complements them and places them as the block's octets 23–27, from the words' low, high, low, high and high
//! bytes (`0x83AACF`–`0x83AB06`) \[C\].
//!
//! A third command, `0x1403` (`0x042105`: a key and a frame number as T1'·2¹¹ + T3·2⁵ + T2), is the A5 keystream \[D\].
//! It is not modelled; the network never ciphers.
//!
//! Identity \[D\]: the only block whose size equals ESIM's `Coder` span, 12 bytes, unique both ways. Names \[C: name
//! and offset\]: ESIM's list (block `Coder`). `CODERBEPR` and `CODERBMR` are read-only there; the DSP writes each once,
//! in the linear sweep only \[C: 04.08\], and such a write is refused and counted. The MCU never reaches the block
//! \[C\]; in HLE mode it is a scratch block.

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::{Visit, Visitor};

use crate::lle::{Class, LatchBlock, LatchReg, Latches, reg};

/// The block's first MCU byte \[C\] (the firmware's access-control table).
pub const BASE: u32 = 0x0601_0300;
/// Its window \[C\].
pub const SIZE: u32 = 0x00C;

/// The registers (ESIM's names \[C\]; classes \[R\]).
pub const REGS: [LatchReg; 6] = [
    reg(0x000, "CODERCR", Class::Rw),
    reg(0x002, "CODERDR", Class::Rw),
    reg(0x004, "CODERBEPR", Class::Ro),
    reg(0x006, "CODERBMR", Class::Ro),
    reg(0x008, "CODERRCR", Class::Rw),
    reg(0x00A, "CODERECR", Class::Rw),
];

/// The block.
pub const BLOCK: LatchBlock = LatchBlock {
    device: <Coder as Device>::FIDELITY.device,
    base: BASE,
    size: SIZE,
    regs: &REGS,
};

/// The section's leaf (LLE mode only): the block's and its `lle` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("coder", "lle", crate::lle::LLE_STATE_VERSION);
/// The unit's section (LLE mode only): the block's leaf and its `unit` sub-section.
pub const UNIT_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("coder", "unit", UNIT_STATE_VERSION);
/// Its version.
pub const UNIT_STATE_VERSION: u32 = 1;

/// `CODERCR`'s offset.
pub const CR: u32 = 0x000;
/// `CODERDR`'s offset.
pub const DR: u32 = 0x002;
/// `CODERBEPR`'s offset.
pub const BEPR: u32 = 0x004;
/// `CODERBMR`'s offset.
pub const BMR: u32 = 0x006;
/// `CODERRCR`'s offset.
pub const RCR: u32 = 0x008;
/// `CODERCR` bit 12: a command starts \[S: set in every command the DSP writes, clear in its mode writes\].
pub const CR_START: u16 = 1 << 12;
/// `CODERCR` bit 15: the unit busy \[D: the DSP waits for it to rise, then to fall, before it reads the verdict\].
pub const CR_BUSY: u16 = 1 << 15;
/// `CODERCR` bits 15–13 of a good block: 000. Bit 14 is an error seen, bit 13 one the code cannot repair \[D, C: the
/// DSP (`0x42C8C2`) takes ((`CODERCR` ⊕ `0x6000`) >> 13) & 7 = 0, bits 15–13 011, as a failed block (`0x844EF4`: posted
/// to the MCU with status 1), and 000, a plain latch's reading, as good\].
pub const CR_GOOD: u16 = 0x0000;
/// ...of a burst trapped, its place and pattern in `CODERBEPR` and `CODERBMR`: 010 \[D: the DSP repairs the block
/// and takes it (`0x42C8CB`)\].
pub const CR_TRAPPED: u16 = 0x4000;
/// ...of a block the code refuses: 011 \[D\].
pub const CR_BAD: u16 = 0x6000;
/// `CODERRCR` bit 8: the input starts again \[S: written with bit 9 before a block's words\].
pub const RCR_INPUT: u16 = 1 << 8;
/// `CODERRCR` bit 9: the output is read from its start \[S: written before the parity is read\].
pub const RCR_OUTPUT: u16 = 1 << 9;
/// Words the unit holds each way \[S\].
pub const WORDS: usize = 16;
/// The fire code's generator (§4.1.2): (D²³ + 1)(D¹⁷ + D³ + 1) = D⁴⁰ + D²⁶ + D²³ + D¹⁷ + D³ + 1, less its D⁴⁰ term.
/// It is a copy of the network's (`ngfxe_gsm::coding::cyclic`), which the IP blocks may not reach;
/// `tests/tests/copies.rs` holds the two equal, and [`fire_remainder`] to the network's remainder.
pub const FIRE_G: u64 = (1 << 26) | (1 << 23) | (1 << 17) | (1 << 3) | 1;
/// The longest burst the fire code corrects: 12 bits (the Fire bound for c = 23, m = 17).
pub const FIRE_BURST: u32 = 12;
/// The data bits of an xCCH block.
pub const DATA_BITS: usize = 184;
/// The farthest place `CODERBEPR` can name: the DSP flips from bit 212 − `CODERBEPR` (`0x42C8D1`) \[C\].
pub const BEPR_BASE: u16 = 212;

/// Bit `k` of `words`: a word two octets, the first in the low byte, each octet from its least significant bit.
#[must_use]
pub fn bit(words: &[u16], k: usize) -> u8 {
    words.get(k / 16).map_or(0, |w| ((w >> (k % 16)) & 1) as u8)
}

/// The fire code's remainder d(D)·D⁴⁰ mod g(D) of the first `n` bits of `words` (d(0) the highest power): bit i the
/// coefficient of Dⁱ.
#[must_use]
pub fn fire_remainder(words: &[u16], n: usize) -> u64 {
    const MASK: u64 = (1 << 40) - 1;
    let mut reg = 0u64;
    for k in 0..n {
        let feedback = ((reg >> 39) & 1) as u8 ^ bit(words, k);
        reg = (reg << 1) & MASK;
        if feedback != 0 {
            reg ^= FIRE_G;
        }
    }
    reg
}

/// The 40 parity bits as the unit holds them, q(i) the coefficient of D^(39−i): as a word of bits, q(i) at bit i.
#[must_use]
pub fn parity_bits(remainder: u64) -> u64 {
    (0..40).fold(0u64, |a, i| a | (((remainder >> (39 - i)) & 1) << i))
}

/// x(D)·D⁻¹ mod g(D), x reduced mod g.
const fn div_d(x: u64) -> u64 {
    let y = if x & 1 != 0 { x ^ FIRE_G ^ (1 << 40) } else { x };
    y >> 1
}

/// Burst trapping over a syndrome `s` (the received word mod g): the first place of a burst of at most
/// [`FIRE_BURST`] bits that explains it (0 = d(0), 184 = the first parity bit) and its pattern (bit j = an error at
/// place + j); `None` when no single short burst does.
#[must_use]
pub fn trap(s: u64) -> Option<(u16, u16)> {
    let mut x = s;
    for t in 0..224u32 {
        if x >> FIRE_BURST == 0 && x & 1 != 0 {
            let deg = 63 - x.leading_zeros();
            if t + deg < 224 {
                let first = 223 - t - deg;
                let mut pattern = 0u16;
                for j in 0..=deg {
                    if (x >> (deg - j)) & 1 != 0 {
                        pattern |= 1 << j;
                    }
                }
                return Some((first as u16, pattern));
            }
            return None;
        }
        x = div_d(x);
    }
    None
}

/// The coder's unit: the fire code both ways, its input and output words, its verdict and the time it is busy. Its
/// section is [`UNIT_SECTION`], LLE mode only.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct CoderUnit {
    /// Machine ticks a bit takes \[S: a bit a system clock\].
    #[fact("the coder's machine ticks a bit")]
    pub bit_ticks: u64,
    /// The words written since the input started again.
    #[whole]
    pub input: [u16; WORDS],
    /// How many (words past [`WORDS`] are counted, not kept).
    #[state]
    pub n_in: u16,
    /// The words a command left to read.
    #[whole]
    pub output: [u16; WORDS],
    /// How many.
    #[state]
    pub n_out: u16,
    /// The next word read.
    #[state]
    pub rd: u16,
    /// `CODERCR` bits 15–13 once the running command is done.
    #[state]
    pub verdict: u16,
    /// The machine tick the running command is done at.
    #[state]
    pub busy_until: u64,
    /// `CODERBEPR` of the last trapped burst.
    #[state]
    pub bepr: u16,
    /// `CODERBMR` of the last trapped burst.
    #[state]
    pub bmr: u16,
    /// Blocks checked.
    #[state]
    pub n_checks: u64,
    /// ...good.
    #[state]
    pub n_good: u64,
    /// ...with a burst trapped.
    #[state]
    pub n_trapped: u64,
    /// ...refused.
    #[state]
    pub n_bad: u64,
    /// Blocks encoded.
    #[state]
    pub n_encodes: u64,
    /// Commands not modelled (the A5 keystream's).
    #[state]
    pub n_other: u64,
    /// Words written past [`WORDS`].
    #[state]
    pub n_overflow: u64,
}

impl CoderUnit {
    /// An idle unit for machine ticks at `machine_hz` and the system clock at `sys_hz`.
    #[must_use]
    pub fn new(machine_hz: u64, sys_hz: u64) -> CoderUnit {
        CoderUnit {
            bit_ticks: (machine_hz / sys_hz.max(1)).max(1),
            input: [0; WORDS],
            n_in: 0,
            output: [0; WORDS],
            n_out: 0,
            rd: 0,
            verdict: CR_GOOD,
            busy_until: 0,
            bepr: 0,
            bmr: 0,
            n_checks: 0,
            n_good: 0,
            n_trapped: 0,
            n_bad: 0,
            n_encodes: 0,
            n_other: 0,
            n_overflow: 0,
        }
    }

    /// A DSP write of `CODERRCR`.
    pub fn restart(&mut self, v: u16) {
        if v & RCR_INPUT != 0 {
            self.n_in = 0;
        }
        if v & RCR_OUTPUT != 0 {
            self.rd = 0;
        }
    }

    /// A DSP write of `CODERDR`: a word in.
    pub fn push(&mut self, w: u16) {
        match self.input.get_mut(usize::from(self.n_in)) {
            Some(x) => {
                *x = w;
                self.n_in += 1;
            }
            None => self.n_overflow = self.n_overflow.wrapping_add(1),
        }
    }

    /// A DSP read of `CODERDR`: the next word out (0 past them).
    pub fn pop(&mut self) -> u16 {
        let w = if self.rd < self.n_out {
            self.output[usize::from(self.rd)]
        } else {
            0
        };
        self.rd = self.rd.saturating_add(1);
        w
    }

    /// A DSP write of `CODERCR` with a command at machine tick `now`. Bits 11–8 select the check of a block and its
    /// parity (2, fourteen words) or the encoding of a block (1, twelve words); any other command is counted, not
    /// modelled.
    pub fn command(&mut self, v: u16, now: u64) {
        if v & CR_START == 0 {
            return;
        }
        let bits = match (v >> 8) & 0xF {
            2 => {
                self.check();
                DATA_BITS + 40
            }
            1 => {
                self.encode();
                DATA_BITS + 8
            }
            _ => {
                self.n_other = self.n_other.wrapping_add(1);
                self.n_out = 0;
                self.verdict = CR_GOOD;
                usize::from(self.n_in) * 16
            }
        };
        self.busy_until = now.saturating_add(crate::clock::mul_sat(self.bit_ticks, bits as u64));
    }

    /// The check: the block's remainder against the parity it came with.
    fn check(&mut self) {
        self.n_checks = self.n_checks.wrapping_add(1);
        let got = (0..40).fold(0u64, |a, i| {
            a | (u64::from(bit(&self.input, DATA_BITS + i)) << (39 - i))
        });
        let s = fire_remainder(&self.input, DATA_BITS) ^ got;
        self.n_out = 0;
        if s == 0 {
            self.verdict = CR_GOOD;
            self.n_good = self.n_good.wrapping_add(1);
            return;
        }
        match trap(s) {
            Some((first, pattern)) => {
                // a burst in the last twelve places is named from the farthest the DSP can take, its pattern moved up
                let (at, pat) = if first > BEPR_BASE {
                    (BEPR_BASE, pattern << (first - BEPR_BASE))
                } else {
                    (first, pattern)
                };
                self.bepr = BEPR_BASE - at;
                self.bmr = pat;
                self.verdict = CR_TRAPPED;
                self.n_trapped = self.n_trapped.wrapping_add(1);
            }
            None => {
                self.verdict = CR_BAD;
                self.n_bad = self.n_bad.wrapping_add(1);
            }
        }
    }

    /// The encoding: the block's remainder, out as three words.
    fn encode(&mut self) {
        self.n_encodes = self.n_encodes.wrapping_add(1);
        let q = parity_bits(fire_remainder(&self.input, DATA_BITS));
        let octet = |j: u32| ((q >> (8 * j)) & 0xFF) as u16;
        self.output[0] = octet(0) | (octet(1) << 8);
        self.output[1] = octet(2) | (octet(3) << 8);
        self.output[2] = octet(4) << 8;
        self.n_out = 3;
        self.verdict = CR_GOOD;
    }

    /// `CODERCR` as the DSP reads it at machine tick `now`: the written word's low bits, busy while the command runs,
    /// its verdict once done.
    #[must_use]
    pub fn cr(&self, latch: u16, now: u64) -> u16 {
        let status = if now < self.busy_until { CR_BUSY } else { self.verdict };
        (latch & 0x1FFF) | status
    }

    /// The UPP's reset: idle, empty.
    pub fn reset(&mut self) {
        self.n_in = 0;
        self.n_out = 0;
        self.rd = 0;
        self.busy_until = 0;
        self.verdict = CR_GOOD;
    }

    /// The report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "coder     the fire code: {} block(s) checked ({} good, {} with a burst trapped, {} refused), {} encoded; \
             {} command(s) not modelled (A5), {} word(s) past the input",
            self.n_checks, self.n_good, self.n_trapped, self.n_bad, self.n_encodes, self.n_other, self.n_overflow
        )
    }
}

/// CODER's DSP side: the named latches and the unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coder {
    /// The named latches (the block's section, [`SECTION`]).
    pub latches: Latches,
    /// The fire code's unit (its own section, [`UNIT_SECTION`]).
    pub unit: CoderUnit,
}

impl Coder {
    /// The block's latches for a node whose DSP agent is bus master `dsp`, the unit on the UPP's clocks (the 26 MHz
    /// machine tick and the CTSI's 13 MHz system clock).
    #[must_use]
    pub fn new(dsp: MasterId) -> Coder {
        Coder {
            latches: Latches::new(&BLOCK, dsp),
            unit: CoderUnit::new(crate::clock::SYSCLK_HZ, u64::from(crate::ctsi::SYS_HZ_DEFAULT)),
        }
    }
}

impl Visit for Coder {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.latches.visit(v);
    }
}

impl Device for Coder {
    // busy a bit a system clock [S]; its known-limitations row (`ngfxe-ip-upp::CODER`): no A5 keystream, no
    // HW_CoderInt
    const FIDELITY: Fidelity = Fidelity {
        device: "CODER",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let v = self.latches.read(a, fx);
        if Side::of(a, self.latches.dsp) != Side::Dsp {
            return v;
        }
        match a.off & !1 {
            CR => u32::from(self.unit.cr(v as u16, crate::clock::ticks(a.time))),
            DR => u32::from(self.unit.pop()),
            BEPR => u32::from(self.unit.bepr),
            BMR => u32::from(self.unit.bmr),
            _ => v,
        }
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.latches.write(a, value, fx);
        if Side::of(a, self.latches.dsp) != Side::Dsp {
            return;
        }
        let v = value as u16;
        match a.off & !1 {
            CR => self.unit.command(v, crate::clock::ticks(a.time)),
            DR => self.unit.push(v),
            RCR => self.unit.restart(v),
            _ => {}
        }
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.latches.peek(off))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.latches.reset();
        self.unit.reset();
    }
}
