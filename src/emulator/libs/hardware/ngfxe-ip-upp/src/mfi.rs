// SPDX-License-Identifier: MPL-2.0

//! MFI at `0x06010900` (DSP ports `0x8480`–`0x84AD`): the modem front end, the DSP's side of the RF interface. In LLE
//! mode it has named latches ([`crate::lle::Latches`]), the SIO-A link to the companion's DBUS target ([`DbusTarget`]),
//! the receive path ([`MfiRx`]), the FSMs ([`fsm`]) and the transmit path ([`tx`]).
//!
//! Identity \[D\]: size equality with ESIM's `MFI`, 92 bytes, unique both ways. Names \[C: name and offset\]: ESIM's
//! list (block `MFI`), all 46; the DSP reaches 36. The MCU never reaches the block \[C\]; in HLE mode it is a scratch
//! block.
//!
//! SIO-A is the DBUS master ("DBUS for DSP and CBUS for MCU", the RH-20 system module manual; DBUS at 13 MHz) \[R\].
//! The DSP's SIO-A routines (A 04.08 `0x01F3D9` writes, `0x01F418` reads; family B `0x01BD1B`, `0x01BD5A`) poll
//! `MFISIOAAR` bit 12 until it reads 1, before each transfer and between a read's address and its data \[C\]. The bit
//! always reads 1, the unit idle \[S\] (ESIM resets `MFISIOAAR` to `0x1000` \[R\]); without it every build's boot spins
//! there. The registers as every transfer of the six builds in LLE mode uses them (`rf-traffic`) \[C unless tagged\]:
//!
//! | Register | Role |
//! |---|---|
//! | `MFISIOAAR` | bits 5–0 the frame's address field (the target's register in bits 5–1, bit 0 set for a read); bit 9 set in every transfer, the start \[S\]; a write without it only latches |
//! | `MFISIOADLR` | the data's length less one: 7 (8 bits, register 1) or 15 (16 bits, every other) |
//! | `MFISIOALDR` | the data: written before a write's start, read after a read's |
//! | `MFISIOAHDR` | never written or read \[C\] |
//!
//! A DSP write of `MFISIOAAR` with the start bit sends the frame to the target (the node's adapter of
//! `ngfxe_pmic_uem::dbus`) at once \[S\]; a read's answer, the register read, lands in `MFISIOALDR`.
//!
//! The receive path ([`MfiRx`], LLE mode only) follows the six builds' receive code (addresses A 04.08's; family B has
//! the same routines at its own, v2 at `0x0199A8` on RM-37 03.10):
//!
//! | Rule | Evidence |
//! |---|---|
//! | the samples come through `MFIRXSR` (port `0x848A`), the RX FIFO's read port, one 16-bit word a read; no DMA moves them | \[C\] every path of v2's handler (`0x01CCEE`; `0x01CD6E`, `0x01CDB6`, `0x01CF0F`, `0x01D042`) reads the port itself, and no DSP DMA register is touched on the path |
//! | 32 words an interrupt: 16 complex samples | \[C\] each path reads exactly 32, and v2 is taken once a block |
//! | I then Q | \[D\] the FIR's first buffer (`BSA01`) takes the first word of each pair; only in that order does the FCCH kernel's derotation, Σ x(k)·(−j)ᵏ with x = f₁ + j·f₂, move the FCCH (+1625/24 kHz) up to DC |
//! | 2 samples a symbol (541.667 kHz, 24 system clocks apart) | \[D\] the eight-tap FIR advances two samples an output (AR1/AR3 step ≡ 2 mod 8); the burst kernel `0x01CF0F` moves to its next burst buffer after 19, 39 and 58 interrupts (8 outputs each, 156 symbols a burst) |
//! | the request is the MFI's own line to the Lead3's vector 2, not the CTSI's | \[D\] v2 reads no `IIDR` and writes no mask (IIDR5 bits 2–3, `HW_MFIRxInt`/`HW_MFITxInt`, stay unrouted) |
//! | a window runs from the `CTSIRTR` strobe at which `CTSIRTC` bit 0 is set until the DSP clears the bit, over any number of strobes | \[D\] every RX start writes `CTSIRTR` then sets the bit (`0x429A8D`, `0x01ECC6`; v7's re-arm `0x01D929`–`0x01D944`); every end clears it (`CTSIRTCCR` ← 1: `0x01D2EA`, `0x01CF1B`, `0x853DB6`); the FCCH search runs over many frames with no re-arm |
//!
//! Chosen \[S\] where the code does not say: the FIFO is emptied at a window's start; the first sample comes
//! [`FIRST_SAMPLE`] sample periods after the strobe ([`MfiRx::lead`]); a request rises per 32 words completed and falls
//! at the DSP's first `MFIRXSR` read after it (one request for two blocks if the DSP is late, counted); the FIFO holds
//! 64 words, and a block into a full FIFO pushes out the oldest words (counted); a read of an empty FIFO returns 0
//! (counted); a strobe while a window runs changes nothing. The node gives the sample values; the MFI only buffers and
//! paces them.
//!
//! The other RX registers are latches \[C: A 04.08, the six builds alike; the readings \[S\]\]. `MFIRCSR`/`MFIRCCR`, a
//! set/clear pair, get bit 8 set before every window (`0x429ADB`, `0x01EFD7`) and never cleared; around a program
//! load (`0x429625`, `0x01F46B`) bit 0 set and 1 cleared for the RX program, 2 set and 3 cleared for the TX one; and
//! bit 1 cleared after the AGC's gain change (`0x01D26B`). Bit 10 is [`tx`]'s. `MFIRXDWR`, `MFIRXIOFFR` and
//! `MFIRXQOFFR` are written once by the timing initialisation (`0x84BB12`, `0x84BB42`): the DC offsets 0 \[U:
//! `MFIRXDWR`\]. The FSM registers are [`fsm`]'s.
//!
//! The RX modem ([`crate::rxm`]) is not on the path: the DSP never reaches it, and its word flags (IIDR5 bits 6–7) stay
//! masked \[C\]. The AGC's gain goes to the RF die through the SCU: poll `SCUAR` bit 12, write `SCUDLR`, `SCULDR` (the
//! gain word), then `SCUAR` \[C: `0x01CEE7`–`0x01CF07`\].

pub mod fsm;
pub mod tx;

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Width};
use ngfxe_emu_state::{Visit, Visitor};

use crate::lle::{Class, LatchBlock, LatchReg, Latches, SerialPort, reg};

pub use self::fsm::Fsm;
pub use self::tx::MfiTx;

/// The block's first MCU byte \[C\] (the firmware's access-control table).
pub const BASE: u32 = 0x0601_0900;
/// Its window \[C\].
pub const SIZE: u32 = 0x05C;
/// `MFISIOAAR`'s offset.
pub const SIOAAR: u32 = 0x020;
/// `MFISIOAAR`'s idle flag \[S\].
pub const SIOA_IDLE: u16 = 1 << 12;
/// `MFISIOAAR`'s start bit \[S\].
pub const SIOA_START: u16 = 1 << 9;
/// `MFISIOAAR`'s address field: the register in bits 5–1, bit 0 set for a read \[C\].
pub const SIOA_ADDR: u16 = 0x3F;
/// `MFISIOALDR`'s offset.
pub const SIOALDR: u32 = 0x022;
/// `MFISIOAHDR`'s offset.
pub const SIOAHDR: u32 = 0x024;
/// `MFISIOADLR`'s offset.
pub const SIOADLR: u32 = 0x026;
/// `MFIFSMIIDR`'s offset: the FSMs' event ids.
pub const FSMIIDR: u32 = 0x04E;
/// SIO-A's serial frame: `MFISIOAAR` with its start bit, `MFISIOADLR`, `MFISIOAHDR`:`MFISIOALDR`.
pub const SIOA: SerialPort = SerialPort {
    ar: SIOAAR,
    dlr: SIOADLR,
    hdr: SIOAHDR,
    ldr: SIOALDR,
    start: SIOA_START,
    addr: SIOA_ADDR,
};

/// The DBUS link's far end, which SIO-A's transfers reach (the node adapts the UEM's DBUS target to it).
pub trait DbusTarget {
    /// One transfer: `addr` the frame's 6-bit address field (bit 0 set for a read), `bits` the data's length, `data`
    /// what a write carries. Returns a read's answer; `None` for a write, or when nothing answers.
    fn transfer(&mut self, addr: u8, bits: u8, data: u32) -> Option<u32>;
}

/// Nothing on DBUS: every transfer goes unanswered, and a read leaves `MFISIOALDR` as it stands.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NoTarget;

impl DbusTarget for NoTarget {
    fn transfer(&mut self, _: u8, _: u8, _: u32) -> Option<u32> {
        None
    }
}

/// The registers (ESIM's names \[C\]; classes \[R\]).
pub const REGS: [LatchReg; 46] = [
    reg(0x000, "MFICSR", Class::Rw),
    reg(0x002, "MFICCR", Class::Rw),
    reg(0x004, "MFIPCSR", Class::Rw),
    reg(0x006, "MFIPCCR", Class::Rw),
    reg(0x008, "MFIPCFGR", Class::Rw),
    reg(0x00A, "MFIRCSR", Class::Rw),
    reg(0x00C, "MFIRCCR", Class::Rw),
    reg(0x00E, "MFISBSR", Class::Rw),
    reg(0x010, "MFITXSR", Class::Rw),
    reg(0x012, "MFITXCR", Class::Rw),
    reg(0x014, "MFIRXSR", Class::Rw),
    reg(0x016, "MFITXPOR", Class::Rw),
    reg(0x018, "MFITXCOR", Class::Rw),
    reg(0x01A, "MFITXAOR", Class::Rw),
    reg(0x01C, "MFIUPPDONSR", Class::Rw),
    reg(0x01E, "MFIUPPDONCR", Class::Rw),
    // bit 12 reads 1: the SIO-A unit idle [S]
    LatchReg {
        ones: SIOA_IDLE,
        ..reg(0x020, "MFISIOAAR", Class::Rw)
    },
    reg(0x022, "MFISIOALDR", Class::Rw),
    reg(0x024, "MFISIOAHDR", Class::Rw),
    reg(0x026, "MFISIOADLR", Class::Rw),
    reg(0x028, "MFITXPTR", Class::Rw),
    reg(0x02A, "MFIRXPTR", Class::Rw),
    reg(0x02C, "MFISTOR", Class::Wo),
    reg(0x02E, "MFISTCFGR", Class::Rw),
    reg(0x030, "MFICCDR", Class::Rw),
    reg(0x032, "MFIDFRR", Class::Rw),
    reg(0x034, "MFISDMTR", Class::Rw),
    reg(0x036, "MFITXCRDR", Class::Rw),
    reg(0x038, "MFISIOARALR", Class::Rw),
    reg(0x03A, "MFIDCFGR", Class::Rw),
    reg(0x03C, "MFIDCVR", Class::Rw),
    reg(0x03E, "MFIFPRAR", Class::Wo),
    reg(0x040, "MFITXIOFFR", Class::Rw),
    reg(0x042, "MFITXQOFFR", Class::Rw),
    reg(0x044, "MFISDMFBR", Class::Rw),
    reg(0x046, "MFISDMDR", Class::Rw),
    reg(0x048, "MFITXFSMPCR", Class::Rw),
    reg(0x04A, "MFIRXFSMPCR", Class::Rw),
    reg(0x04C, "MFIFSMCR", Class::Rw),
    reg(0x04E, "MFIFSMIIDR", Class::Rw),
    reg(0x050, "MFIRXDWR", Class::Rw),
    reg(0x052, "MFIPFRZR", Class::Rw),
    reg(0x054, "MFITXSIORDR", Class::Ro),
    reg(0x056, "MFIRXSIORDR", Class::Ro),
    reg(0x058, "MFIRXIOFFR", Class::Rw),
    reg(0x05A, "MFIRXQOFFR", Class::Rw),
];

/// The block.
pub const BLOCK: LatchBlock = LatchBlock {
    device: <Mfi as Device>::FIDELITY.device,
    base: BASE,
    size: SIZE,
    regs: &REGS,
};

/// The section's leaf (LLE mode only): the block's and its `lle` sub-section.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi", "lle", crate::lle::LLE_STATE_VERSION);

/// `MFIRXSR`'s offset: the RX FIFO's read port.
pub const RXSR: u32 = 0x014;
/// Complex samples a block: v2's request comes once a block \[C\].
pub const BLOCK_SAMPLES: usize = 16;
/// Words a block: each sample two, I then Q \[C, D\].
pub const BLOCK_WORDS: usize = 2 * BLOCK_SAMPLES;
/// The FIFO's words \[S\]: two blocks.
pub const FIFO_WORDS: usize = 2 * BLOCK_WORDS;
/// A sample's period in system clocks \[D\]: 2 samples a symbol, a symbol 4 quarter bits of 12 system clocks
/// (`crate::ctsi::tdma`), 13 MHz / 24 = 541.667 kHz.
pub const SAMPLE_SYS_CLOCKS: u64 = 24;
/// Sample periods from a window's strobe to its first sample \[S, measured\]. On RM-37 03.10, a band scan's reading of
/// a cell at −62 dBm moves with the lead up to 4 and stays at −65 dBm from 5 to 12 (before the level's calibration).
/// Below 5 the measurement takes in samples heard at the gain before one of the RX FSM's switches ([`fsm`]; which
/// samples it measures is \[U\]). 8 (16 quarter bits, four symbols, a receive filter's settling) sits inside the
/// plateau. The noise floor's blocks with the network off take the same lead.
pub const FIRST_SAMPLE: u64 = 8;
/// The receive side's section (LLE mode only): the block's leaf and its `rx` sub-section.
pub const RX_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mfi", "rx", RX_STATE_VERSION);
/// Its version.
pub const RX_STATE_VERSION: u32 = 2;

/// A FIFO of `N` words, a ring from its oldest, for the receive and the transmit sides. Each side's section holds its
/// `fifo`, `head` and `count` in that order.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct WordRing<const N: usize> {
    /// The words, a ring from `head`.
    #[whole]
    fifo: [u16; N],
    /// The oldest word's index.
    #[state]
    head: u16,
    /// Words held.
    #[state]
    count: u16,
}

impl<const N: usize> WordRing<N> {
    /// Empty, every word 0.
    #[must_use]
    pub const fn new() -> Self {
        WordRing {
            fifo: [0; N],
            head: 0,
            count: 0,
        }
    }

    /// The oldest word's index.
    #[must_use]
    pub const fn head(&self) -> u16 {
        self.head
    }

    /// Words held.
    #[must_use]
    pub const fn count(&self) -> u16 {
        self.count
    }

    /// Whether it holds `N` words.
    #[must_use]
    pub const fn is_full(&self) -> bool {
        self.count as usize == N
    }

    /// `w` in after the newest; refused (`false`) when full.
    pub fn push(&mut self, w: u16) -> bool {
        if self.is_full() {
            return false;
        }
        let at = (usize::from(self.head) + usize::from(self.count)) % N;
        self.fifo[at] = w;
        self.count += 1;
        true
    }

    /// The oldest word, left in; `None` when empty.
    #[must_use]
    pub fn oldest(&self) -> Option<u16> {
        (self.count != 0).then(|| self.fifo[usize::from(self.head)])
    }

    /// The oldest word out; `None` when empty.
    pub fn pop(&mut self) -> Option<u16> {
        if self.count == 0 {
            return None;
        }
        let w = self.fifo[usize::from(self.head)];
        self.head = ((usize::from(self.head) + 1) % N) as u16;
        self.count -= 1;
        Some(w)
    }

    /// Emptied from the start: no word held, the words as they were.
    pub const fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
    }

    /// Emptied, every word 0.
    pub const fn wipe(&mut self) {
        self.clear();
        self.fifo = [0; N];
    }
}

impl<const N: usize> Default for WordRing<N> {
    fn default() -> Self {
        WordRing::new()
    }
}

/// Machine ticks a sample of `sys_clocks` system clocks, for machine ticks at `machine_hz` and the system clock at
/// `sys_hz`: the build's clocks' ratio, at least one.
#[must_use]
pub const fn sample_period(machine_hz: u64, sys_hz: u64, sys_clocks: u64) -> u64 {
    let p = machine_hz.saturating_mul(sys_clocks) / if sys_hz == 0 { 1 } else { sys_hz };
    if p == 0 { 1 } else { p }
}

/// The machine tick of a window's sample `n` (from 0): `lead` sample periods of `period` after its `start` for the
/// first, one period apart.
#[must_use]
pub const fn sample_at(start: u64, lead: u64, period: u64, n: u64) -> u64 {
    start.saturating_add(crate::clock::mul_sat(n.saturating_add(lead), period))
}

/// The MFI's receive side: the RX window as the CTSI's strobe and `CTSIRTC` bit 0 open and close it, the FIFO, the
/// request to the Lead3's vector 2. Its section is [`RX_SECTION`], LLE mode only.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
pub struct MfiRx {
    /// Machine ticks a sample: the build's clocks' ratio ([`SAMPLE_SYS_CLOCKS`] system clocks).
    #[fact("the MFI's receive sample period in machine ticks")]
    pub period: u64,
    /// Sample periods from a window's strobe to its first sample ([`FIRST_SAMPLE`]).
    #[fact("the MFI's receive samples from the strobe to the first")]
    pub lead: u64,
    /// The FIFO.
    #[state]
    pub ring: WordRing<FIFO_WORDS>,
    /// The request: a block completed and not yet acknowledged by a read.
    #[state]
    pub req: bool,
    /// A window runs.
    #[state]
    pub open: bool,
    /// The CTSI's RX strobes as last seen.
    #[state]
    pub strobes: u32,
    /// The running window's start (machine tick).
    #[state]
    pub start: u64,
    /// Blocks the running window has completed.
    #[state]
    pub blocks: u64,
    /// Windows opened.
    #[state]
    pub windows: u64,
    /// Blocks completed, all windows.
    #[state]
    pub n_blocks: u64,
    /// Requests raised.
    #[state]
    pub n_requests: u64,
    /// Blocks completed while the request was still up (one request for both).
    #[state]
    pub n_merged: u64,
    /// Words the FIFO dropped for a block that did not fit.
    #[state]
    pub n_overrun: u64,
    /// Reads of an empty FIFO.
    #[state]
    pub n_underrun: u64,
    /// Words read.
    #[state]
    pub n_read: u64,
}

impl MfiRx {
    /// No window, an empty FIFO, for machine ticks at `machine_hz` and the system clock at `sys_hz` (the CTSI's).
    #[must_use]
    pub fn new(machine_hz: u64, sys_hz: u64) -> MfiRx {
        MfiRx {
            period: sample_period(machine_hz, sys_hz, SAMPLE_SYS_CLOCKS),
            lead: FIRST_SAMPLE,
            ring: WordRing::new(),
            req: false,
            open: false,
            strobes: 0,
            start: 0,
            blocks: 0,
            windows: 0,
            n_blocks: 0,
            n_requests: 0,
            n_merged: 0,
            n_overrun: 0,
            n_underrun: 0,
            n_read: 0,
        }
    }

    /// Machine ticks a block.
    #[must_use]
    pub const fn block_ticks(&self) -> u64 {
        crate::clock::mul_sat(self.period, BLOCK_SAMPLES as u64)
    }

    /// The window as the CTSI stands at machine tick `now` (the device phase, after the CTSI's tick): `enabled` is
    /// `CTSIRTC` bit 0, `strobes` the timing engine's RX strobes so far. A strobe while enabled opens a window at
    /// `now`, the strobe's own tick (the engine is due at it); the bit's fall closes it.
    pub fn follow(&mut self, now: u64, enabled: bool, strobes: u32) {
        let strobed = strobes != self.strobes;
        self.strobes = strobes;
        if !enabled {
            self.open = false;
            return;
        }
        if strobed && !self.open {
            self.open = true;
            self.start = now;
            self.blocks = 0;
            self.windows = self.windows.wrapping_add(1);
            self.ring.clear();
        }
    }

    /// The machine tick of the running window's sample `n` (from 0): [`MfiRx::lead`] sample periods after the strobe
    /// for the first, one period apart.
    #[must_use]
    pub const fn sample_at(&self, n: u64) -> u64 {
        sample_at(self.start, self.lead, self.period, n)
    }

    /// The blocks the running window has completed by machine tick `now` and not yet delivered: a block completes at
    /// its last sample.
    #[must_use]
    pub fn blocks_due(&self, now: u64) -> u64 {
        if !self.open || now < self.start {
            return 0;
        }
        let back = crate::clock::mul_sat(self.lead.saturating_sub(1), self.period);
        if now - self.start < back {
            return 0;
        }
        ((now - self.start - back) / self.block_ticks().max(1)).saturating_sub(self.blocks)
    }

    /// The next block's completion (machine tick) while a window runs; `u64::MAX` otherwise.
    #[must_use]
    pub fn due(&self) -> u64 {
        if !self.open {
            return u64::MAX;
        }
        self.sample_at(crate::clock::mul_sat(self.blocks.saturating_add(1), BLOCK_SAMPLES as u64).saturating_sub(1))
    }

    /// One completed block of the running window, its samples into the FIFO at once: [`MfiRx::complete`], then
    /// [`MfiRx::deliver`].
    pub fn push(&mut self, iq: &[(i16, i16); BLOCK_SAMPLES]) {
        self.complete();
        self.deliver(iq);
    }

    /// The running window has completed a block at its last sample: counted. Its samples reach the FIFO with
    /// [`MfiRx::deliver`], at once or after the receive chain's delay (the node's).
    pub fn complete(&mut self) {
        self.blocks = self.blocks.wrapping_add(1);
        self.n_blocks = self.n_blocks.wrapping_add(1);
    }

    /// A completed block's samples into the FIFO (I then Q), the request raised.
    pub fn deliver(&mut self, iq: &[(i16, i16); BLOCK_SAMPLES]) {
        for &(i, q) in iq {
            for w in [i as u16, q as u16] {
                if self.ring.is_full() {
                    // full: the oldest word goes
                    let _ = self.ring.pop();
                    self.n_overrun = self.n_overrun.wrapping_add(1);
                }
                let _ = self.ring.push(w);
            }
        }
        if self.req {
            self.n_merged = self.n_merged.wrapping_add(1);
        } else {
            self.req = true;
            self.n_requests = self.n_requests.wrapping_add(1);
        }
    }

    /// A read of `MFIRXSR`: the oldest word (0 from an empty FIFO); the request acknowledged.
    pub fn read(&mut self) -> u16 {
        self.req = false;
        let Some(w) = self.ring.pop() else {
            self.n_underrun = self.n_underrun.wrapping_add(1);
            return 0;
        };
        self.n_read = self.n_read.wrapping_add(1);
        w
    }

    /// The UPP's reset: no window, an empty FIFO, no request; the counts stay.
    pub fn reset(&mut self) {
        self.open = false;
        self.req = false;
        self.ring.wipe();
    }

    /// The receive side's report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mfi.rx    {} window(s) ({}), {} block(s), {} request(s) ({} merged), {} word(s) read, FIFO {} word(s); \
             overrun {}, underrun {}; a sample every {} machine tick(s)",
            self.windows,
            if self.open { "one running" } else { "none running" },
            self.n_blocks,
            self.n_requests,
            self.n_merged,
            self.n_read,
            self.ring.count(),
            self.n_overrun,
            self.n_underrun,
            self.period
        )
    }
}

/// MFI's DSP side: the named latches, the receive side, the FSMs ([`fsm`]) and the transmit side ([`tx`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mfi {
    /// The named latches (the block's section, [`SECTION`]).
    pub latches: Latches,
    /// The receive side (section [`RX_SECTION`]).
    pub rx: MfiRx,
    /// The RX and TX FSMs (section [`fsm::SECTION`]).
    pub fsm: Fsm,
    /// The transmit side (section [`tx::SECTION`]).
    pub tx: MfiTx,
}

impl Mfi {
    /// The block's latches for a node whose DSP agent is bus master `dsp`, its receive side on the UPP's clocks: the
    /// 26 MHz machine tick ([`crate::clock::SYSCLK_HZ`]) and the CTSI's 13 MHz system clock
    /// ([`crate::ctsi::SYS_HZ_DEFAULT`]); its transmit side on the first radio chain ([`tx::FIRST_SAMPLE`]).
    #[must_use]
    pub fn new(dsp: MasterId) -> Mfi {
        Mfi::with_clocks(
            dsp,
            crate::clock::SYSCLK_HZ,
            u64::from(crate::ctsi::SYS_HZ_DEFAULT),
            tx::FIRST_SAMPLE,
        )
    }

    /// [`Mfi::new`] on the clocks `machine_hz` (0: the machine tick is a system clock, as the CTSI's call timer reads
    /// it) and `sys_hz`, with the board's radio chain's transmit lead `tx_lead` ([`MfiTx::new`]).
    #[must_use]
    pub fn with_clocks(dsp: MasterId, machine_hz: u64, sys_hz: u64, tx_lead: u64) -> Mfi {
        let m = if machine_hz == 0 { sys_hz } else { machine_hz };
        Mfi {
            latches: Latches::new(&BLOCK, dsp),
            rx: MfiRx::new(m, sys_hz),
            fsm: Fsm::new(m, sys_hz),
            tx: MfiTx::new(m, sys_hz, tx_lead),
        }
    }

    /// This block with its FSMs on the chip's facts `facts` ([`fsm::FsmFacts`]; [`Mfi::new`] and [`Mfi::with_clocks`]
    /// take the UPP's).
    #[must_use]
    pub fn with_fsm_facts(mut self, facts: fsm::FsmFacts) -> Mfi {
        self.fsm.facts = facts;
        self
    }

    /// The Lead3 interrupt request the MFI drives while a block waits unacknowledged; the node routes it to the UPP8M's
    /// vector 2 (`ngfxe_node_upp::wiring::MFI_RX_VECTOR`) \[D\].
    #[must_use]
    pub const fn rx_request(&self) -> bool {
        self.rx.req
    }

    /// The transmit side's request (the UPP8M's vector 3, `ngfxe_node_upp::wiring::MFI_TX_VECTOR`) while a window runs
    /// and the TX FIFO is at half or below, the DSP's last refill whole ([`MfiTx::request`]).
    #[must_use]
    pub const fn tx_request(&self) -> bool {
        self.tx.request()
    }

    /// A write by either side, with DBUS behind SIO-A. The latch keeps it as [`Device::write`] does. A DSP write of the
    /// FSMs' program or control goes to them ([`fsm`], at the access's machine tick); one of `MFITXSR` goes into the TX
    /// FIFO, and one of `MFIRCSR` with bit 10 empties it ([`tx`]; the caller takes the window's samples before the
    /// write). A DSP write of `MFISIOAAR` with its start bit sends the frame, a read's answer landing in
    /// `MFISIOAHDR`:`MFISIOALDR`.
    pub fn write_bus(&mut self, a: &Access, value: u32, fx: &mut Effects, bus: &mut impl DbusTarget) {
        self.latches.write(a, value, fx);
        if Side::of(a, self.latches.dsp) == Side::Dsp {
            self.fsm.write(a.off, value as u16, crate::clock::ticks(a.time));
            match a.off & !1 {
                tx::TXSR => self.tx.write(value as u16),
                tx::RCSR if value as u16 & tx::RCSR_TX_FLUSH != 0 => {
                    self.tx.flush();
                    // the flush is a command: the bit is not kept (`tx::RCSR_TX_FLUSH`)
                    let kept = self.latches.latch_at(tx::RCSR).unwrap_or(0) & !tx::RCSR_TX_FLUSH;
                    self.latches.set_latch(tx::RCSR, kept);
                }
                _ => {}
            }
        }
        self.latches
            .send_frame(&SIOA, a, value, |addr, bits, data| bus.transfer(addr, bits, data));
    }

    /// Runs the FSMs' next entry due by machine tick `now` ([`Fsm::step`], its RF-bus writes through `bus`). An event's
    /// id goes into `MFIFSMIIDR` (the RX FSM's in bits 7–4, the TX FSM's in bits 3–0, the rest kept); the caller raises
    /// its source ([`fsm::Stepped::raised`]).
    pub fn fsm_step(&mut self, now: u64, bus: &mut impl crate::scu::RfBusTarget) -> Option<fsm::Stepped> {
        let s = self.fsm.step(now, bus)?;
        let ids = self.latches.latch_at(FSMIIDR).unwrap_or(0);
        match s.raised() {
            Some(fsm::Raised::Rx(id)) => self
                .latches
                .set_latch(FSMIIDR, (ids & 0xFF0F) | (u16::from(id & 0xF) << 4)),
            Some(fsm::Raised::Tx(id)) => self.latches.set_latch(FSMIIDR, (ids & 0xFFF0) | u16::from(id & 0xF)),
            None => {}
        }
        Some(s)
    }
}

impl Visit for Mfi {
    /// The latches' section ([`SECTION`]); the receive side has its own ([`RX_SECTION`]).
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.latches.visit(v);
    }
}

impl Device for Mfi {
    // its known-limitations row (`ngfxe-ip-upp::MFI`): DBUS transfers take no time; the transmit ramp is not applied; the
    // fitted TX run goes into the entries a jump leaves out, whatever the DSP's stack left there (`fsm::TxRun`)
    const FIDELITY: Fidelity = Fidelity {
        device: "MFI",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let v = self.latches.read(a, fx);
        // the DSP's read of MFIRXSR takes a word of the FIFO; an MCU read (the firmware makes none) reads the latch
        if a.off & !1 == RXSR && Side::of(a, self.latches.dsp) == Side::Dsp {
            return u32::from(self.rx.read());
        }
        // the DSP's read of MFIFSMCR: bit 10 whether the RX FSM runs ([`fsm::Fsm::rx_running`])
        if a.off & !1 == fsm::FSMCR && Side::of(a, self.latches.dsp) == Side::Dsp {
            return u32::from(self.fsm.control(v as u16));
        }
        // the DSP's read of MFIRXFSMPCR where it is the RX FSM's program counter ([`fsm::FsmFacts`])
        if a.off & !1 == fsm::RXPCR && self.fsm.facts.rx_pc_register() && Side::of(a, self.latches.dsp) == Side::Dsp {
            return u32::from(self.fsm.pc);
        }
        v
    }

    /// The latch alone: a SIO-A transfer needs DBUS behind the unit ([`Mfi::write_bus`], the node's dispatch).
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.latches.write(a, value, fx);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        if off & !1 == fsm::FSMCR {
            return Some(u32::from(self.fsm.control(self.latches.peek(off) as u16)));
        }
        if off & !1 == RXSR {
            return Some(u32::from(self.rx.ring.oldest().unwrap_or(0)));
        }
        if off & !1 == fsm::RXPCR && self.fsm.facts.rx_pc_register() {
            return Some(u32::from(self.fsm.pc));
        }
        Some(self.latches.peek(off))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.latches.reset();
        self.rx.reset();
        self.fsm.reset();
        self.tx.reset();
    }
}
