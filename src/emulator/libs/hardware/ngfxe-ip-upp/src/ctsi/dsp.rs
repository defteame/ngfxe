// SPDX-License-Identifier: MPL-2.0

//! The CTSI's DSP half and LLE mode's register table.
//!
//! HLE mode dispatches through [`super::REGS`], whose 45 registers HLE mode's goldens depend on. A CTSI with its DSP
//! half attached ([`Ctsi::attach_dsp_half`]) is in LLE mode and dispatches through [`REGS_LLE`]: every register the
//! block map names (Nokia's register list), HLE mode's with their handlers among them. HLE mode never attaches the
//! half, so its table, handlers and `upp.ctsi` section are untouched. [`ROWS`] holds each register's facts;
//! `tests/ctsi_lle.rs` checks each rule from both masters.
//!
//! Both masters reach one register file (the RHEA dual view, `o = 2p` \[D, strong\], [`crate::lle`]): the MCU at
//! `0x06010000 + o`, the DSP at I/O port `0x8000 + o/2`. The side of an access is its master: the DSP agent's bus
//! master, given at attach, is the DSP's side, and every other master (the MCU, BRAIN's DMA, the runner, a debugger) is
//! the MCU's. Where a register serves one side ([`Owner`]), the other side's access is legal, counted, and announced
//! once per register.
//!
//! Interrupts are per destination. Each group has one pending latch, which `CTSIIIDR1..7` read and acknowledge (write 1
//! to clear) from either side \[D: the DSP's handlers read and acknowledge the same IIDRs the MCU's do, writing 1 to
//! clear and polling until the bit reads 0; a latch would keep each poll to its bound\]. A DSP's write leaves a source
//! the MCU has unmasked and the DSP never has \[D: the DSP's start clears groups 2, 5, 6 and 7 whole (`0x0FFF`,
//! `0xFFFF`, `0x3FFF`, `0x3FFF` \[C:run\]) about when the MCU sends its first FBUS frame, an interrupt a word; one
//! taken there leaves the MCU's driver waiting, the cable silent until the next start\].
//!
//! The MCU's masks are `CTSIMCUIM*`; the DSP's are `CTSIDSPIMSR/IMCR1..7`, a set/clear pair over one mask word per
//! group, 1 = masked. A source pending and unmasked in the DSP's set is a DSP request ([`Ctsi::dsp_requests`]), which
//! the node routes to the Lead3's interrupt lines. The mask-clear register reads the enable mask, as on the MCU's half
//! \[D: each DSP handler ANDs the IIDR it read with the IMCR it read to find its active sources, and restores its masks
//! by writing that IMCR value back, on all six builds (04.08's v9 at `0x01E172..0x01E1B6`)\].
//!
//! The DSP half ([`SECTION`], LLE mode only) holds:
//! - the DSP's masks and their source audit;
//! - the two-sided clock control `CTSIDSPCCSR1/CCCR1` (`+0x4A/+0x4C`), which both masters write ([`DSPCC1_MCU_BITS`];
//!   the DSP's FBUS handler sets bit 4, 04.08 `0x01E079` \[C\]). The set/clear pair keeps each master's bits apart
//!   without a read-modify-write \[D\], and the half records which bits each master wrote;
//! - `CTSIDSPCCSR2/CCCR2` and `CTSIRTCSR/RTCCR`, pairs by their names and complementary reset values \[D\];
//! - the TDMA timing engine ([`super::tdma`]): its registers (`+0xB2..+0xFC`, `+0x11C`, `+0x11E`, `CTSISCSBFTCR`) hold
//!   what either master writes, and the engine counts, compares, strobes and captures from them;
//! - the other named registers as latches of unknown behaviour: the DMA-request routing (`+0x3C/+0x3E`, the MCU's
//!   `+0x10A/+0x10C`), `CTSIDSTR`, `CTSIHRFTCLR` and the meter.
//!
//! The DSP clock control is not the Lead3's clock \[D\]. The DSP clears `CTSIDSPCC1` bit 0 and `CTSIDSPCC2` bit 7
//! around its deep sleep's `IDLE` (04.08 `0x421832`, `0x420F8E`, `0x42104C`) but keeps executing between those writes
//! and the `IDLE`. It stops its own clock through the megacell's idle configuration (`RHEA_ICR` with the
//! clock-generator domain, `IDLE`, then a DSPPLL lock poll: `0x421A3D`, `0x01F52C`–`0x01F56C`) \[C\]. So the CTSI stops
//! no Lead3 clock ([`Ctsi::dsp_clock_stopped`] is never true). What the pairs' bits gate outside the core is \[U\],
//! except `CTSIDSPCC1` bits 3 and 4.
//!
//! The DSP reaches the sleep controller's SCC (`+0x38/+0x3A`), RET (`+0x40/+0x42`) and DSPGPTR (`+0xFE`) through its
//! view, with the syncs and counts of HLE mode's sleep port. In LLE mode SCC restarts after each arrival, capturing the
//! timing engine's counters, and SCC arriving at RET also raises `HW_DSPRegEventTimeInt` (`0x41F`) beside the MCU's
//! `0x407` \[D: the DSP's v9 handles IIDR5 bits 8–11, `0x41F` among them, and writes RET; the ids are from Nokia's
//! `hw_irq_ids`\].

use core::fmt;

use ngfxe_emu_bus::{Side, regs};
use ngfxe_emu_core::{Access, Effects, MasterId, Stream};
use ngfxe_emu_state::Visit;

use super::tdma::{self, Tdma};
use super::{Ctsi, GROUPS, NREGS};

/// The DSP half's section (LLE mode only): `dsp` under the CTSI's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("ctsi", "dsp", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 2;

/// `HW_DSPRegEventTimeInt` (Nokia's `hw_irq_ids` 31): IIDR5 bit 9, the DSP's registered event.
pub const IRQ_DSP_REG_EVENT: u32 = 0x41F;

/// `CTSIDSPIMSR<g+1>`: the DSP's mask-SET for group `g` \[C\].
#[must_use]
pub const fn dsp_imsr(g: u32) -> u32 {
    0x0052 + 4 * g
}

/// `CTSIDSPIMCR<g+1>`: the DSP's mask-CLEAR for group `g` (reads the enable mask).
#[must_use]
pub const fn dsp_imcr(g: u32) -> u32 {
    0x0054 + 4 * g
}

/// `CTSIDSPCCSR1`: the two-sided clock control's set half.
pub const DSPCCSR1: u32 = 0x004A;
/// `CTSIDSPCCCR1`: its clear half.
pub const DSPCCCR1: u32 = 0x004C;
/// `CTSIDSPCCSR2`.
pub const DSPCCSR2: u32 = 0x004E;
/// `CTSIDSPCCCR2`.
pub const DSPCCCR2: u32 = 0x0050;
/// `CTSIRTCSR`.
pub const RTCSR: u32 = 0x006E;
/// `CTSIRTCCR`.
pub const RTCCR: u32 = 0x0070;
/// `CTSIRTC` bit 0: the RX window's enable \[D\]. The DSP's receive code sets it after writing `CTSIRTR` and clears it
/// when a measurement, a burst or a search ends (see `crate::mfi`).
pub const RTC_RX: u16 = 1;
/// `CTSIRTC` bit 2: the TX window's enable \[D\]. The DSP sets it after writing `CTSITTR` and `CTSITSTR` for a burst,
/// and clears it with bits 1 and 3–5 every frame (see `crate::mfi::tx`).
pub const RTC_TX: u16 = 1 << 2;
/// `CTSIDSTR`: a DSP latch of the timing group that no model reads, written only at the timing initialisation
/// ([`tdma`]).
pub const DSTR: u32 = 0x00E2;
/// `CTSIHRFTCLR`: likewise.
pub const HRFTCLR: u32 = 0x00F8;
/// `CTSIMCUDMAIRSR1`: a request of the MCU's DMA routed, a latch no model reads.
pub const MCUDMAIRSR1: u32 = 0x010A;
/// `CTSIMCUDMAIRSR2`: likewise.
pub const MCUDMAIRSR2: u32 = 0x010C;

/// The MCU's bits of `CTSIDSPCCSR1/CCCR1`: bit 3 the IrDA block's clock, bit 4 the FBUS UART's sleep clock \[C\]. The
/// pair does not enforce this; the DSP sets bit 4 too (its FBUS handler).
pub const DSPCC1_MCU_BITS: u16 = 0x0018;

// --- the facts, one row per register -----------------------------------------------------------------------------

/// Which side a register serves.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Owner {
    /// The MCU (`CTSIMCU*`, its timer, clocks, reset, DMA routing): a DSP access is foreign.
    Mcu,
    /// The DSP (`CTSIDSP*`, the timing engine): an MCU access is foreign.
    Dsp,
    /// Both masters, or not known to be one side's.
    Both,
}

/// How a register takes a write and what it reads.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Rule {
    /// A write stores the `bits` it names (the rest are not kept); a read returns them.
    Latch {
        /// The bits kept.
        bits: u16,
    },
    /// The set half of a pair: a write sets the 1 bits of the pair's word; a read returns the word.
    Set,
    /// The clear half of a pair (the register after its set half): a write clears the 1 bits of the word; a read
    /// returns the word's complement (`complement`) or the word itself (HLE mode's pairs other than the masks).
    Clear {
        /// Whether a read returns the complement.
        complement: bool,
    },
    /// Write 1 to clear the group's pending bits; a read returns the pending word.
    W1c,
    /// A command: a write acts; a read does not return what was written.
    Command,
    /// A value that only reads (a counter, a count, a result).
    ReadOnly,
    /// A counter the timing engine runs: a write loads it, a read returns it as time has moved it.
    Counter,
    /// The sleep controller's timing capture: a read returns what the last registered event captured, a write sets what
    /// the load after the next one takes.
    Capture,
}

/// One register of LLE mode's table, with its facts.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Row {
    /// Its byte offset.
    pub off: u16,
    /// Nokia's name (its register list).
    pub name: &'static str,
    /// Which side it serves.
    pub owner: Owner,
    /// Its write rule.
    pub rule: Rule,
    /// The DSP half's reset value (a latch's, or the pair's word on its set half); `None` for HLE mode's registers
    /// (reset by `Ctsi::reset_at`) and for a pair's clear half.
    pub reset: Option<u16>,
    /// The evidence, tagged.
    pub ev: &'static str,
}

const EV_HLE: &str = "the MCU's register, handler and reset (HLE mode's, super::REGS)";
const EV_HLE_SHARED: &str = "HLE mode's register and handler [C]; reached by the DSP through its view too (its \
                             port) [C]";
const EV_IIDR: &str = "HLE mode's register and handler; one pending latch both masters read and acknowledge [D] (the \
                       DSP's handlers read and write IIDR2, 5, 6, 7)";
const EV_RET: &str = "HLE mode's register; the DSP writes it (ports 8020h/8021h) [C] and a DSP write is counted as \
                      the sleep port counts it; the MCU's writes are HLE mode's";
const EV_GPTR: &str = "HLE mode's register; the DSP writes it (port 807Fh) [C]: the DSP's writes take the sleep port's \
                       call, which counts none; the MCU's are counted as in HLE mode";
const EV_DMASK: &str = "name [C]; the DSP's masks, a set/clear pair, 1 = masked [D]; the clear half reads the enable \
                        mask [D] (the DSP's handlers AND IIDR with the IMCR they read, and restore IMCR from it: 04.08 \
                        v9 0x01E172..0x01E1B6); reset all masked [S] (the list's, as the MCU's masks)";
const EV_DCC1: &str = "name [C]; written by both masters [C]: the MCU bits 3 (IrDA clock) and 4 (FBUS sleep clock), \
                       the DSP bit 4 (its FBUS handler, 04.08 0x01E079) and others (port 8025h R4W7, 8026h W6); a \
                       set/clear pair [D] (the clear half's reset is the set half's complement in the list); what the \
                       bits gate [U]; reset [S] (the list's)";
const EV_PAIR: &str = "name [C]; a set/clear pair by its names and its complementary reset values [D]; the DSP's (its \
                       ports) [C]; what the bits do [U]; reset [S] (the list's)";
const EV_TIMING: &str = "name [C]; the DSP writes it [C]; the TDMA \
                         timing engine's, written only at the timing initialisation (04.08 0x84B9BA): a latch [U]; \
                         reset [S] (the list's)";
const EV_COUNTER: &str = "name [C]; the TDMA timing engine's counter (ctsi::tdma): FTC counts quarter bits and wraps at \
                          FTCLR stepping FC, which wraps at FCLR [D: the DSP's frame arithmetic, tdma's docs]; a write \
                          loads it [C: 04.08 0x853D3E]; the DSP reads it twice until two reads agree (0x4295D6, \
                          0x4295EA) [C]; reset [S] (the list's)";
const EV_LIMIT: &str = "name [C]; the counter's limit (ctsi::tdma) [D: the initialisation writes the frame's quarter \
                        bits less one; 0x849820 stretches one frame by writing FTCLR]; reset [S] (the list's)";
const EV_PRESCALE: &str = "name [C]; the quarter bit's system clocks less one [D: the list's reset and the value the \
                           initialisation writes make 13 MHz / 12, GSM's quarter-bit rate (45.010)]";
const EV_COMPARE: &str = "name [C]; a compare on the TDMA timing engine's counter (ctsi::tdma): it matches when the \
                          counter becomes its value, raising its source or driving its strobe [D: v10 dispatches on \
                          GenFTCInt0..3 and FTCInt, re-arms or disarms by writing past the limit, 04.08 0x01DA42; \
                          tdma's docs for each]; reset [S] (the list's)";
const EV_CAPTURE: &str = "name [C]; the sleep controller's timing capture and load (ctsi::tdma): a registered event \
                          captures the prescaler, FTC and FC; a write arms the load after the next event [D: v9's \
                          0x421925 reads the capture, 0x421171 writes the load; tdma's docs]";
const EV_SETR: &str = "name [C]; the sleep-clock edges from a registered event to its timing load, less one (ctsi::tdma) \
                       [D: 0x420E62, 0x4210E4]; the initialisation writes it from a configuration word [C]; reset [S] \
                       (the list's)";
const EV_SCSB: &str = "name [C]; a compare on FTC raising the DSP-only IIDR6 bit 1 (ctsi::tdma) [D: v13's bit-1 path \
                       0x01DD21 acknowledges it and re-arms SCSBFTCR with the next RF-bus command's time]; reset [S] \
                       (the list's)";
const EV_DMAR: &str = "name [C]; DMA-request routing [D]; a latch [S]; reset [S] (the list's)";
const EV_MCU_V3: &str = "name [C]; the MCU writes it [C]; a latch [S]; reset [S] (the list's)";
const EV_UNKNOWN: &str = "name [C]; neither master's census names it: a latch [S], whose it is [U]; reset [S] (the \
                          list's)";
const EV_METER: &str = "name [C]; the sleep clock's meter (ctsi::meter): a two-node phone's modem measures one period \
                        with it in its power-up self-test [C:fw]; no other build read writes it, the DSP measuring the \
                        sleep clock with the timing captures instead (ctsi::tdma) [C]";

const fn r(off: u16, name: &'static str, owner: Owner, rule: Rule, reset: Option<u16>, ev: &'static str) -> Row {
    Row {
        off,
        name,
        owner,
        rule,
        reset,
        ev,
    }
}

const LATCH: Rule = Rule::Latch { bits: 0xFFFF };
const CLEAR_WORD: Rule = Rule::Clear { complement: false };
const CLEAR_COMPL: Rule = Rule::Clear { complement: true };

/// LLE mode's registers: every name of the block map in offset order, with the facts behind [`REGS_LLE`] (which
/// carries the handlers). The unit tests hold the two to the same offsets and names.
pub const ROWS: [Row; 114] = {
    use Owner::{Both, Dsp, Mcu};
    use Rule::{Command, ReadOnly, Set, W1c};
    [
        r(0x000, "CTSIARR", Mcu, Command, None, EV_HLE),
        r(0x002, "CTSISSSR", Mcu, Set, None, EV_HLE),
        r(0x004, "CTSISSCR", Mcu, CLEAR_WORD, None, EV_HLE),
        r(0x006, "CTSISWDCR", Mcu, LATCH, None, EV_HLE),
        r(0x008, "CTSIMCUIMSR1", Mcu, Set, None, EV_HLE),
        r(0x00A, "CTSIMCUIMCR1", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x00C, "CTSIMCUIMSR2", Mcu, Set, None, EV_HLE),
        r(0x00E, "CTSIMCUIMCR2", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x010, "CTSIMCUIMSR3", Mcu, Set, None, EV_HLE),
        r(0x012, "CTSIMCUIMCR3", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x014, "CTSIMCUIMSR4", Mcu, Set, None, EV_HLE),
        r(0x016, "CTSIMCUIMCR4", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x018, "CTSIMCUIMSR5", Mcu, Set, None, EV_HLE),
        r(0x01A, "CTSIMCUIMCR5", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x01C, "CTSIMCUIMSR6", Mcu, Set, None, EV_HLE),
        r(0x01E, "CTSIMCUIMCR6", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x020, "CTSIMCUIMSR7", Mcu, Set, None, EV_HLE),
        r(0x022, "CTSIMCUIMCR7", Mcu, CLEAR_COMPL, None, EV_HLE),
        r(0x024, "CTSIMCUIMMR", Mcu, Command, None, EV_HLE),
        r(0x026, "CTSIMCUIMMCVR", Mcu, ReadOnly, None, EV_HLE),
        r(0x028, "CTSIMCUFMMR", Mcu, Command, None, EV_HLE),
        r(0x02A, "CTSIMCUFMMCVR", Mcu, ReadOnly, None, EV_HLE),
        r(0x02C, "CTSISFSSR", Mcu, Set, None, EV_HLE),
        r(0x02E, "CTSISFSCR", Mcu, CLEAR_WORD, None, EV_HLE),
        r(0x030, "CTSIMCUCCSR1", Mcu, Set, None, EV_HLE),
        r(0x032, "CTSIMCUCCCR1", Mcu, CLEAR_WORD, None, EV_HLE),
        r(0x034, "CTSIMCUCCSR2", Mcu, Set, None, EV_HLE),
        r(0x036, "CTSIMCUCCCR2", Mcu, CLEAR_WORD, None, EV_HLE),
        r(0x038, "CTSISCCHR", Both, ReadOnly, None, EV_HLE_SHARED),
        r(0x03A, "CTSISCCLR", Both, ReadOnly, None, EV_HLE_SHARED),
        r(0x03C, "CTSIDSPDMAIRSR1", Dsp, LATCH, Some(0x8000), EV_DMAR),
        r(0x03E, "CTSIDSPDMAIRSR2", Dsp, LATCH, Some(0x8000), EV_DMAR),
        r(0x040, "CTSIRETHR", Both, LATCH, None, EV_RET),
        r(0x042, "CTSIRETLR", Both, Rule::Latch { bits: 0x000F }, None, EV_RET),
        r(0x044, "CTSIGUBRSR", Both, LATCH, Some(0x0000), EV_UNKNOWN),
        r(0x046, "CTSIMUBRSR", Both, LATCH, Some(0x0000), EV_UNKNOWN),
        r(0x048, "CTSISCSBFTCR", Dsp, LATCH, Some(0xFFFF), EV_SCSB),
        r(0x04A, "CTSIDSPCCSR1", Both, Set, Some(0x0001), EV_DCC1),
        r(0x04C, "CTSIDSPCCCR1", Both, CLEAR_COMPL, None, EV_DCC1),
        r(0x04E, "CTSIDSPCCSR2", Dsp, Set, Some(0x0000), EV_PAIR),
        r(0x050, "CTSIDSPCCCR2", Dsp, CLEAR_COMPL, None, EV_PAIR),
        r(0x052, "CTSIDSPIMSR1", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x054, "CTSIDSPIMCR1", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x056, "CTSIDSPIMSR2", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x058, "CTSIDSPIMCR2", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x05A, "CTSIDSPIMSR3", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x05C, "CTSIDSPIMCR3", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x05E, "CTSIDSPIMSR4", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x060, "CTSIDSPIMCR4", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x062, "CTSIDSPIMSR5", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x064, "CTSIDSPIMCR5", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x066, "CTSIDSPIMSR6", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x068, "CTSIDSPIMCR6", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x06A, "CTSIDSPIMSR7", Dsp, Set, Some(0xFFFF), EV_DMASK),
        r(0x06C, "CTSIDSPIMCR7", Dsp, CLEAR_COMPL, None, EV_DMASK),
        r(0x06E, "CTSIRTCSR", Dsp, Set, Some(0x0000), EV_PAIR),
        r(0x070, "CTSIRTCCR", Dsp, CLEAR_COMPL, None, EV_PAIR),
        r(0x0B2, "CTSITTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0B4, "CTSITSTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0B6, "CTSIRTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0B8, "CTSIIIDR1", Both, W1c, None, EV_IIDR),
        r(0x0BA, "CTSIIIDR2", Both, W1c, None, EV_IIDR),
        r(0x0BC, "CTSIGIOOFFTRA", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0BE, "CTSIGIOONTRB", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0C0, "CTSIGIOOFFTRB", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0C2, "CTSIGPFTCITR0", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0C4, "CTSIGPFTCITR1", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0C6, "CTSIGPFTCITR2", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0C8, "CTSIGPFTCITR3", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0CA, "CTSIGPFTCITR4", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0CC, "CTSIGPFTCITR5", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0CE, "CTSIGPFTCITR6", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0D0, "CTSIGPFTCITR7", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0D2, "CTSIGPFTCITR8", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0D4, "CTSINMFTCITR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0D6, "CTSIPABONTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0D8, "CTSIPABOFFTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0DA, "CTSIMFICLKONTXTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0DC, "CTSIMFICLKOFFTXTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0DE, "CTSIMFICLKONRXTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0E0, "CTSIMFICLKOFFRXTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0E2, "CTSIDSTR", Dsp, LATCH, Some(0x07FF), EV_TIMING),
        r(0x0E4, "CTSIFTC", Dsp, Rule::Counter, Some(0x0000), EV_COUNTER),
        r(0x0E6, "CTSIFTCLR", Dsp, LATCH, Some(0xFFFF), EV_LIMIT),
        r(0x0E8, "CTSIFTCITR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0EA, "CTSIFC", Dsp, Rule::Counter, Some(0x0000), EV_COUNTER),
        r(0x0EC, "CTSIFCLR", Dsp, LATCH, Some(0x7FFE), EV_LIMIT),
        r(0x0EE, "CTSIFCITR", Dsp, LATCH, Some(0x7FFF), EV_COMPARE),
        r(0x0F0, "CTSIPSFTCWCR", Dsp, LATCH, Some(0x000B), EV_PRESCALE),
        r(0x0F2, "CTSISFTCCR", Dsp, Rule::Capture, Some(0x0000), EV_CAPTURE),
        r(0x0F4, "CTSIFTCCR", Dsp, Rule::Capture, Some(0x0000), EV_CAPTURE),
        r(0x0F6, "CTSIFCCR", Dsp, Rule::Capture, Some(0x0000), EV_CAPTURE),
        r(0x0F8, "CTSIHRFTCLR", Dsp, LATCH, Some(0xFFFF), EV_TIMING),
        r(0x0FA, "CTSISETR", Dsp, LATCH, Some(0x0FFF), EV_SETR),
        r(0x0FC, "CTSIGIOONTRA", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x0FE, "CTSIDSPGPTR", Both, LATCH, None, EV_GPTR),
        r(0x100, "CTSIIIDR3", Both, W1c, None, EV_IIDR),
        r(0x102, "CTSIIIDR4", Both, W1c, None, EV_IIDR),
        r(0x104, "CTSIIIDR5", Both, W1c, None, EV_IIDR),
        r(0x106, "CTSIIIDR6", Both, W1c, None, EV_IIDR),
        r(0x108, "CTSIIIDR7", Both, W1c, None, EV_IIDR),
        r(0x10A, "CTSIMCUDMAIRSR1", Mcu, LATCH, Some(0x8000), EV_MCU_V3),
        r(0x10C, "CTSIMCUDMAIRSR2", Mcu, LATCH, Some(0x8000), EV_MCU_V3),
        r(0x10E, "CTSICTCWCR", Mcu, LATCH, None, EV_HLE),
        r(0x112, "CTSIMTPCR", Mcu, ReadOnly, None, EV_HLE),
        r(0x114, "CTSIMTPLR", Mcu, LATCH, None, EV_HLE),
        r(0x116, "CTSIMTCR", Mcu, ReadOnly, None, EV_HLE),
        r(0x118, "CTSIMTITR", Mcu, LATCH, None, EV_HLE),
        r(0x11A, "CTSIMNFITR", Both, LATCH, Some(0x00FF), EV_UNKNOWN),
        r(0x11C, "CTSITASTR", Dsp, LATCH, Some(0xFFFF), EV_COMPARE),
        r(0x11E, "CTSIFC2ITR", Dsp, LATCH, Some(0x7FFF), EV_COMPARE),
        r(0x120, "CTSIFMCFR", Mcu, LATCH, Some(0x0057), EV_MCU_V3),
        r(0x122, "CTSISCFMR", Both, ReadOnly, Some(0x0000), EV_METER),
        r(0x124, "CTSISCFMTR", Both, LATCH, Some(0x0000), EV_METER),
    ]
};

/// A slot's row in [`ROWS`], plus one (0: no row), for every halfword slot of the window.
const INDEX: [u8; NREGS as usize] = {
    let mut t = [0u8; NREGS as usize];
    let mut i = 0;
    while i < ROWS.len() {
        t[(ROWS[i].off >> 1) as usize] = (i + 1) as u8;
        i += 1;
    }
    t
};

/// The row of the register at byte offset `off`, if LLE mode's table names one there.
#[must_use]
pub fn row_at(off: u32) -> Option<&'static Row> {
    let k = *INDEX.get((off >> 1) as usize)?;
    if off & 1 != 0 || k == 0 {
        return None;
    }
    ROWS.get(usize::from(k) - 1)
}

// --- the state --------------------------------------------------------------------------------------------------

/// The CTSI's DSP half: LLE mode's registers and bookkeeping (section [`SECTION`]).
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
pub struct DspHalf {
    /// The DSP agent's bus master (wiring, from the node's master table); its accesses are the DSP's side.
    #[skip(wiring)]
    pub dsp: MasterId,
    /// Whether that DSP's masks are the half's, `mask` and `ever_unmasked` (wiring). They are on the UPP. On TIKU both
    /// DSPs' masks are in TIKU's own part and these two stay at reset ([`Ctsi::attach_timing_half`]).
    #[skip(wiring)]
    pub holds_masks: bool,
    /// `CTSIDSPIMSR/IMCR<g+1>`: the DSP's masks, 1 = masked.
    #[state]
    pub mask: [u16; GROUPS],
    /// Every bit a DSP mask-clear write has named since the reset: the source audit, as the MCU's `ever_unmasked`. It
    /// also decides whether a source is the MCU's alone, which the DSP's write to an IIDR then leaves pending.
    #[state]
    pub ever_unmasked: [u16; GROUPS],
    /// `CTSIDSPCCSR1/CCCR1`'s word.
    #[state]
    pub cc1: u16,
    /// The bits of `cc1` each side has written, set or cleared: the MCU's, then the DSP's.
    #[state]
    pub cc1_by: [u16; 2],
    /// `CTSIDSPCCSR2/CCCR2`'s word.
    #[state]
    pub cc2: u16,
    /// `CTSIRTCSR/RTCCR`'s word.
    #[state]
    pub rtc: u16,
    /// The latches, by halfword slot of the window (only the latch rows of [`ROWS`] the DSP half resets are used).
    #[state]
    pub latch: [u16; NREGS as usize],
    /// Reads through the DSP's side (its I/O view).
    #[state]
    pub n_dsp_reads: u64,
    /// Writes through the DSP's side.
    #[state]
    pub n_dsp_writes: u64,
    /// Accesses to a register the other side owns.
    #[state]
    pub n_foreign: u64,
    /// The registers whose first foreign access has been announced, a bit per slot.
    #[state]
    pub foreign_seen: [u32; 5],
    /// The TDMA timing engine's running state (its registers' values are in [`DspHalf::latch`]).
    #[state]
    pub tdma: Tdma,
}

impl DspHalf {
    const ZEROED: DspHalf = DspHalf {
        dsp: MasterId(0),
        holds_masks: true,
        mask: [0; GROUPS],
        ever_unmasked: [0; GROUPS],
        cc1: 0,
        cc1_by: [0; 2],
        cc2: 0,
        rtc: 0,
        latch: [0; NREGS as usize],
        n_dsp_reads: 0,
        n_dsp_writes: 0,
        n_foreign: 0,
        foreign_seen: [0; 5],
        tdma: Tdma::ZEROED,
    };

    /// The half at power-on ([`DspHalf::reset`]), for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub fn new(dsp: MasterId) -> DspHalf {
        let mut h = DspHalf { dsp, ..DspHalf::ZEROED };
        h.reset();
        h
    }

    /// The CTSI's reset, the same for every kind (as [`Ctsi::reset_at`]): every register to its [`ROWS`] reset, the
    /// counters and audits cleared, the wiring kept.
    pub fn reset(&mut self) {
        *self = DspHalf {
            dsp: self.dsp,
            holds_masks: self.holds_masks,
            ..DspHalf::ZEROED
        };
        for row in &ROWS {
            let Some(v) = row.reset else { continue };
            let off = u32::from(row.off);
            match row.rule {
                Rule::Latch { .. } | Rule::ReadOnly | Rule::Counter | Rule::Capture => {
                    if let Some(s) = self.latch.get_mut((off >> 1) as usize) {
                        *s = v;
                    }
                }
                Rule::Set => {
                    if let Some(w) = self.pair_word(off) {
                        *w = v;
                    }
                }
                Rule::Clear { .. } | Rule::W1c | Rule::Command => {}
            }
        }
    }

    /// The word of the pair whose set half is at `off` (a DSP mask, `CTSIDSPCC1/2`, `CTSIRTC`).
    fn pair_word(&mut self, off: u32) -> Option<&mut u16> {
        match off {
            DSPCCSR1 => Some(&mut self.cc1),
            DSPCCSR2 => Some(&mut self.cc2),
            RTCSR => Some(&mut self.rtc),
            o if (dsp_imsr(0)..=dsp_imsr(GROUPS as u32 - 1)).contains(&o) && (o - dsp_imsr(0)).is_multiple_of(4) => {
                self.mask.get_mut(((o - dsp_imsr(0)) / 4) as usize)
            }
            _ => None,
        }
    }

    /// A side-effect-free read of the LLE-only register at `off`; `None` for HLE mode's registers ([`Ctsi::peek_at`]
    /// reads those) and for anything else.
    #[must_use]
    pub fn peek(&self, off: u32) -> Option<u32> {
        let row = row_at(off)?;
        if matches!(super::REGS.slot(off), Some(ngfxe_emu_bus::Slot::Reg(_))) {
            return None;
        }
        let word = |set: u32| -> Option<u16> {
            match set {
                DSPCCSR1 => Some(self.cc1),
                DSPCCSR2 => Some(self.cc2),
                RTCSR => Some(self.rtc),
                o if o >= dsp_imsr(0) && o <= dsp_imsr(GROUPS as u32 - 1) && (o - dsp_imsr(0)).is_multiple_of(4) => {
                    self.mask.get(((o - dsp_imsr(0)) / 4) as usize).copied()
                }
                _ => None,
            }
        };
        match row.rule {
            Rule::Latch { .. } => self.latch.get((off >> 1) as usize).map(|&v| u32::from(v)),
            Rule::ReadOnly => self
                .latch
                .get((off >> 1) as usize)
                .map(|&v| u32::from(super::meter::result(v))),
            Rule::Counter => Some(u32::from(if off == tdma::FC { self.tdma.fc } else { self.tdma.ftc })),
            Rule::Capture => self
                .tdma
                .cap
                .get(((off - tdma::SFTCCR) >> 1) as usize)
                .map(|&v| u32::from(v)),
            Rule::Set => word(off).map(u32::from),
            Rule::Clear { complement } => word(off.wrapping_sub(2)).map(|w| u32::from(if complement { !w } else { w })),
            Rule::W1c | Rule::Command => None,
        }
    }

    /// A timing engine counter as it would read at machine tick `now`, changing nothing: its latched value before the
    /// engine starts. `None` for every other register.
    #[must_use]
    pub fn peek_engine(&self, off: u32, now: u64) -> Option<u32> {
        if off != tdma::FTC && off != tdma::FC {
            return None;
        }
        if !self.tdma.started() {
            return self.latch.get((off >> 1) as usize).map(|&v| u32::from(v));
        }
        let (ftc, fc) = self.tdma.project(&self.latch, now);
        Some(u32::from(if off == tdma::FC { fc } else { ftc }))
    }

    /// A timing engine counter as [`DspHalf::peek_engine`] reads it at machine tick `now`, and the tick of the engine's
    /// next edge, before which it reads the same unless something writes the engine. `None` before the engine starts and
    /// for every other register.
    #[must_use]
    pub fn counter_until(&self, off: u32, now: u64) -> Option<(u16, u64)> {
        if !self.tdma.started() {
            return None;
        }
        let v = self.peek_engine(off, now)?;
        let next = self.tdma.edges_by(now).checked_add(1)?;
        Some((u16::try_from(v).ok()?, self.tdma.edge_at(next)))
    }

    /// The DSP half's lines of the SoC's report (LLE mode only): the masks and requests, the pairs and who wrote the
    /// two-sided pair's bits, the access counts and the timing engine.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, requests: &[u16; GROUPS], f: &mut dyn fmt::Write) -> fmt::Result {
        f.write_str("ctsi.dsp: masks")?;
        for m in &self.mask {
            write!(f, " {m:04X}")?;
        }
        f.write_str("  requests")?;
        for q in requests {
            write!(f, " {q:04X}")?;
        }
        f.write_str("  ever-unmasked")?;
        for u in &self.ever_unmasked {
            write!(f, " {u:04X}")?;
        }
        f.write_str("\n")?;
        writeln!(
            f,
            "ctsi.dsp: cc1=0x{:04X} (mcu wrote 0x{:04X}, dsp 0x{:04X}, both 0x{:04X}) cc2=0x{:04X} rtc=0x{:04X}  \
             dsp reads={} writes={}  foreign={}",
            self.cc1,
            self.cc1_by[0],
            self.cc1_by[1],
            self.cc1_by[0] & self.cc1_by[1],
            self.cc2,
            self.rtc,
            self.n_dsp_reads,
            self.n_dsp_writes,
            self.n_foreign
        )?;
        self.tdma.report(&self.latch, f)
    }
}

// --- the handlers ---------------------------------------------------------------------------------------------------

impl Ctsi {
    fn half(&self) -> Option<&DspHalf> {
        self.lle.as_deref()
    }

    fn half_mut(&mut self) -> Option<&mut DspHalf> {
        self.lle.as_deref_mut()
    }

    /// The side of `a`: the DSP's for the half's DSP master, the MCU's otherwise and for every access without the half.
    fn side_of(&self, a: &Access) -> Side {
        self.half().map_or(Side::Mcu, |h| Side::of(a, h.dsp))
    }

    /// The sources of group `g` that the acknowledgement `a` leaves pending: for a DSP's write, the MCU's alone (it has
    /// unmasked them and the DSP never has); for an MCU's, none. None either where the half doesn't hold the DSP's
    /// masks ([`DspHalf::holds_masks`]): nothing on TIKU records what its two DSPs have unmasked, so a DSP's write
    /// there clears all it names, and TIKU may lose an interrupt of the MCU's the same way (not measured).
    pub(super) fn mcu_alone(&self, a: &Access, g: usize) -> u16 {
        match self.half() {
            Some(h) if h.holds_masks && Side::of(a, h.dsp) == Side::Dsp => !self.mask[g] & !h.ever_unmasked[g],
            _ => 0,
        }
    }

    /// LLE mode's bookkeeping before an access dispatches. It counts the DSP side's accesses, and counts an access to a
    /// register the other side owns, announcing it on stderr once per register.
    pub(super) fn lle_note(&mut self, a: &Access, write: bool, fx: &mut Effects) {
        let side = self.side_of(a);
        let Some(h) = self.half_mut() else { return };
        if side == Side::Dsp {
            if write {
                h.n_dsp_writes = h.n_dsp_writes.wrapping_add(1);
            } else {
                h.n_dsp_reads = h.n_dsp_reads.wrapping_add(1);
            }
        }
        let Some(row) = row_at(a.off) else { return };
        let foreign = matches!((row.owner, side), (Owner::Mcu, Side::Dsp) | (Owner::Dsp, Side::Mcu));
        if !foreign {
            return;
        }
        h.n_foreign = h.n_foreign.wrapping_add(1);
        let slot = (a.off >> 1) as usize;
        let (word, bit) = (slot / 32, 1u32 << (slot % 32));
        let Some(seen) = h.foreign_seen.get_mut(word) else {
            return;
        };
        if *seen & bit != 0 {
            return;
        }
        *seen |= bit;
        fx.print(
            Stream::Stderr,
            format_args!(
                "CTSI     +0x{:03X} {} {} by the {} (master {}) at pc=0x{:08X}: a register of the {}'s side \
                 (announced once)",
                a.off,
                row.name,
                if write { "written" } else { "read" },
                if side == Side::Dsp { "DSP" } else { "MCU" },
                a.master.0,
                a.origin.pc,
                if side == Side::Dsp { "MCU" } else { "DSP" }
            ),
        );
    }

    // the latches: one per halfword slot of the window
    fn lat_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        self.half()
            .and_then(|h| h.latch.get((a.off >> 1) as usize))
            .map_or(0, |&v| u32::from(v))
    }

    fn lat_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if let Some(s) = self.half_mut().and_then(|h| h.latch.get_mut((a.off >> 1) as usize)) {
            *s = v as u16;
        }
    }

    // the sleep controller from both sides: HLE mode's handlers for the MCU, the sleep port's counting for the DSP.
    // Either side's write disarms a timing load not yet triggered (`super::tdma::Tdma::ret_written`).
    fn rethr_wr_lle(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.side_of(a) == Side::Mcu {
            self.rethr_wr(a, fx, v);
        } else {
            self.sync(crate::clock::ticks(a.time), fx);
            self.ret = ((v & 0xFFFF) << 4) | (self.ret & 0xF);
            self.n_ret_dsp_writes = self.n_ret_dsp_writes.wrapping_add(1);
        }
        if let Some(h) = self.half_mut() {
            h.tdma.ret_written();
        }
    }

    fn retlr_wr_lle(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.side_of(a) == Side::Mcu {
            self.retlr_wr(a, fx, v);
        } else {
            self.sync(crate::clock::ticks(a.time), fx);
            self.ret = (self.ret & !0xF) | (v & 0xF);
            self.n_ret_dsp_writes = self.n_ret_dsp_writes.wrapping_add(1);
        }
        if let Some(h) = self.half_mut() {
            h.tdma.ret_written();
        }
    }

    fn dspgptr_wr_lle(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.side_of(a) == Side::Mcu {
            self.dspgptr_wr(a, fx, v);
        } else {
            self.dsp_write_gptr(v as u16);
        }
    }

    // the DSP's masks: a set/clear pair over one word per group `G`, like the MCU's per-group handlers

    /// `CTSIDSPIMSR<G+1>`'s write: its ones set the group's mask word.
    fn dsp_mask_set<const G: usize>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if let Some(m) = self.half_mut().and_then(|h| h.mask.get_mut(G)) {
            *m |= v as u16;
        }
    }

    /// `CTSIDSPIMCR<G+1>`'s write: its ones clear the mask word and join the source audit.
    fn dsp_mask_clr<const G: usize>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if let Some(h) = self.half_mut() {
            if let Some(m) = h.mask.get_mut(G) {
                *m &= !(v as u16);
            }
            if let Some(u) = h.ever_unmasked.get_mut(G) {
                *u |= v as u16;
            }
        }
    }

    /// `CTSIDSPIMSR<G+1>`'s read: the mask word (all ones with no DSP half).
    fn dsp_mask_rd<const G: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half()
            .and_then(|h| h.mask.get(G))
            .map_or(0xFFFF, |&m| u32::from(m))
    }

    /// `CTSIDSPIMCR<G+1>`'s read: the mask word's complement (0 with no DSP half).
    fn dsp_enable_rd<const G: usize>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().and_then(|h| h.mask.get(G)).map_or(0, |&m| u32::from(!m))
    }

    // the two-sided clock control
    fn dcc1_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().map_or(0, |h| u32::from(h.cc1))
    }

    fn dcc1_crd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().map_or(0, |h| u32::from(!h.cc1))
    }

    fn dcc1_set(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let side = self.side_of(a).index();
        if let Some(h) = self.half_mut() {
            h.cc1 |= v as u16;
            h.cc1_by[side] |= v as u16;
        }
    }

    fn dcc1_clr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let side = self.side_of(a).index();
        if let Some(h) = self.half_mut() {
            h.cc1 &= !(v as u16);
            h.cc1_by[side] |= v as u16;
        }
    }

    // CTSIDSPCC2 and CTSIRTC: pairs
    fn dcc2_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().map_or(0, |h| u32::from(h.cc2))
    }

    fn dcc2_crd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().map_or(0, |h| u32::from(!h.cc2))
    }

    fn dcc2_set(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if let Some(h) = self.half_mut() {
            h.cc2 |= v as u16;
        }
    }

    fn dcc2_clr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if let Some(h) = self.half_mut() {
            h.cc2 &= !(v as u16);
        }
    }

    fn rtc_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().map_or(0, |h| u32::from(h.rtc))
    }

    fn rtc_crd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.half().map_or(0, |h| u32::from(!h.rtc))
    }

    fn rtc_set(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if let Some(h) = self.half_mut() {
            h.rtc |= v as u16;
        }
    }

    fn rtc_clr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        if let Some(h) = self.half_mut() {
            h.rtc &= !(v as u16);
        }
    }
}

regs! {
    /// LLE mode's register table: HLE mode's 45 registers with their handlers (except the DSP's writes of RET and
    /// DSPGPTR, which take the sleep port's calls: RET's counted, DSPGPTR's not) and the block map's 69 other names
    /// ([`ROWS`] has their facts).
    /// HLE mode's 33 holes are reserved as in [`super::REGS`]; the four halfwords past the last name
    /// (`+0x126..+0x12C`) are absent.
    pub const REGS_LLE: RegTable<Ctsi> = "ctsi" {
        0x0000 CTSIARR           L2 off          rw(Ctsi::arr_rd, Ctsi::arr_wr);
        0x0002 CTSISSSR          L1 off          rw(Ctsi::sssr_rd, Ctsi::sssr_wr);
        0x0004 CTSISSCR          L1 off          rw(Ctsi::sssr_rd, Ctsi::sscr_wr);
        0x0006 CTSISWDCR         L1 off          rw(Ctsi::swdcr_rd, Ctsi::swdcr_wr);
        0x0008 CTSIMCUIMSR1      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<0>, Ctsi::imsr_wr::<0>);
        0x000A CTSIMCUIMCR1      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<0>, Ctsi::imcr_wr::<0>);
        0x000C CTSIMCUIMSR2      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<1>, Ctsi::imsr_wr::<1>);
        0x000E CTSIMCUIMCR2      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<1>, Ctsi::imcr_wr::<1>);
        0x0010 CTSIMCUIMSR3      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<2>, Ctsi::imsr_wr::<2>);
        0x0012 CTSIMCUIMCR3      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<2>, Ctsi::imcr_wr::<2>);
        0x0014 CTSIMCUIMSR4      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<3>, Ctsi::imsr_wr::<3>);
        0x0016 CTSIMCUIMCR4      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<3>, Ctsi::imcr_wr::<3>);
        0x0018 CTSIMCUIMSR5      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<4>, Ctsi::imsr_wr::<4>);
        0x001A CTSIMCUIMCR5      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<4>, Ctsi::imcr_wr::<4>);
        0x001C CTSIMCUIMSR6      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<5>, Ctsi::imsr_wr::<5>);
        0x001E CTSIMCUIMCR6      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<5>, Ctsi::imcr_wr::<5>);
        0x0020 CTSIMCUIMSR7      L2 warn(0xFFFF) rw(Ctsi::imsr_rd::<6>, Ctsi::imsr_wr::<6>);
        0x0022 CTSIMCUIMCR7      L2 warn(0xFFFF) rw(Ctsi::imcr_rd::<6>, Ctsi::imcr_wr::<6>);
        0x0024 CTSIMCUIMMR       L1 warn(0x001F) w(Ctsi::immr_wr);
        0x0026 CTSIMCUIMMCVR     L1 off          r(Ctsi::immcvr_rd);
        0x0028 CTSIMCUFMMR       L1 warn(0x001F) w(Ctsi::fmmr_wr);
        0x002A CTSIMCUFMMCVR     L1 off          r(Ctsi::fmmcvr_rd);
        0x002C CTSISFSSR         L1 off          rw(Ctsi::sfs_rd, Ctsi::sfs_set);
        0x002E CTSISFSCR         L1 off          rw(Ctsi::sfs_rd, Ctsi::sfs_clr);
        0x0030 CTSIMCUCCSR1      L1 off          rw(Ctsi::cc1_rd, Ctsi::cc1_set);
        0x0032 CTSIMCUCCCR1      L1 off          rw(Ctsi::cc1_rd, Ctsi::cc1_clr);
        0x0034 CTSIMCUCCSR2      L0 off          rw(Ctsi::cc2_rd, Ctsi::cc2_set_lle);
        0x0036 CTSIMCUCCCR2      L0 off          rw(Ctsi::cc2_rd, Ctsi::cc2_clr_lle);
        0x0038 CTSISCCHR         L3 off          r(Ctsi::scchr_rd);
        0x003A CTSISCCLR         L3 off          r(Ctsi::scclr_rd);
        0x003C CTSIDSPDMAIRSR1   L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x003E CTSIDSPDMAIRSR2   L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x0040 CTSIRETHR         L2 warn(0xFFFF) rw(Ctsi::rethr_rd, Ctsi::rethr_wr_lle);
        0x0042 CTSIRETLR         L2 warn(0x000F) rw(Ctsi::retlr_rd, Ctsi::retlr_wr_lle);
        0x0044 CTSIGUBRSR        L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x0046 CTSIMUBRSR        L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x0048 CTSISCSBFTCR      L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x004A CTSIDSPCCSR1      L0 off          rw(Ctsi::dcc1_rd, Ctsi::dcc1_set);
        0x004C CTSIDSPCCCR1      L0 off          rw(Ctsi::dcc1_crd, Ctsi::dcc1_clr);
        0x004E CTSIDSPCCSR2      L0 off          rw(Ctsi::dcc2_rd, Ctsi::dcc2_set);
        0x0050 CTSIDSPCCCR2      L0 off          rw(Ctsi::dcc2_crd, Ctsi::dcc2_clr);
        0x0052 CTSIDSPIMSR1      L1 off          rw(Ctsi::dsp_mask_rd::<0>, Ctsi::dsp_mask_set::<0>);
        0x0054 CTSIDSPIMCR1      L1 off          rw(Ctsi::dsp_enable_rd::<0>, Ctsi::dsp_mask_clr::<0>);
        0x0056 CTSIDSPIMSR2      L1 off          rw(Ctsi::dsp_mask_rd::<1>, Ctsi::dsp_mask_set::<1>);
        0x0058 CTSIDSPIMCR2      L1 off          rw(Ctsi::dsp_enable_rd::<1>, Ctsi::dsp_mask_clr::<1>);
        0x005A CTSIDSPIMSR3      L1 off          rw(Ctsi::dsp_mask_rd::<2>, Ctsi::dsp_mask_set::<2>);
        0x005C CTSIDSPIMCR3      L1 off          rw(Ctsi::dsp_enable_rd::<2>, Ctsi::dsp_mask_clr::<2>);
        0x005E CTSIDSPIMSR4      L1 off          rw(Ctsi::dsp_mask_rd::<3>, Ctsi::dsp_mask_set::<3>);
        0x0060 CTSIDSPIMCR4      L1 off          rw(Ctsi::dsp_enable_rd::<3>, Ctsi::dsp_mask_clr::<3>);
        0x0062 CTSIDSPIMSR5      L1 off          rw(Ctsi::dsp_mask_rd::<4>, Ctsi::dsp_mask_set::<4>);
        0x0064 CTSIDSPIMCR5      L1 off          rw(Ctsi::dsp_enable_rd::<4>, Ctsi::dsp_mask_clr::<4>);
        0x0066 CTSIDSPIMSR6      L1 off          rw(Ctsi::dsp_mask_rd::<5>, Ctsi::dsp_mask_set::<5>);
        0x0068 CTSIDSPIMCR6      L1 off          rw(Ctsi::dsp_enable_rd::<5>, Ctsi::dsp_mask_clr::<5>);
        0x006A CTSIDSPIMSR7      L1 off          rw(Ctsi::dsp_mask_rd::<6>, Ctsi::dsp_mask_set::<6>);
        0x006C CTSIDSPIMCR7      L1 off          rw(Ctsi::dsp_enable_rd::<6>, Ctsi::dsp_mask_clr::<6>);
        0x006E CTSIRTCSR         L0 off          rw(Ctsi::rtc_rd, Ctsi::rtc_set);
        0x0070 CTSIRTCCR         L0 off          rw(Ctsi::rtc_crd, Ctsi::rtc_clr);
        0x0072 reserved;
        0x0074 reserved;
        0x0076 reserved;
        0x0078 reserved;
        0x007A reserved;
        0x007C reserved;
        0x007E reserved;
        0x0080 reserved;
        0x0082 reserved;
        0x0084 reserved;
        0x0086 reserved;
        0x0088 reserved;
        0x008A reserved;
        0x008C reserved;
        0x008E reserved;
        0x0090 reserved;
        0x0092 reserved;
        0x0094 reserved;
        0x0096 reserved;
        0x0098 reserved;
        0x009A reserved;
        0x009C reserved;
        0x009E reserved;
        0x00A0 reserved;
        0x00A2 reserved;
        0x00A4 reserved;
        0x00A6 reserved;
        0x00A8 reserved;
        0x00AA reserved;
        0x00AC reserved;
        0x00AE reserved;
        0x00B0 reserved;
        0x00B2 CTSITTR           L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00B4 CTSITSTR          L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00B6 CTSIRTR           L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00B8 CTSIIIDR1         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<0>, Ctsi::iidr_wr::<0>);
        0x00BA CTSIIIDR2         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<1>, Ctsi::iidr_wr::<1>);
        0x00BC CTSIGIOOFFTRA     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00BE CTSIGIOONTRB      L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00C0 CTSIGIOOFFTRB     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00C2 CTSIGPFTCITR0     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00C4 CTSIGPFTCITR1     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00C6 CTSIGPFTCITR2     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00C8 CTSIGPFTCITR3     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00CA CTSIGPFTCITR4     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00CC CTSIGPFTCITR5     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00CE CTSIGPFTCITR6     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00D0 CTSIGPFTCITR7     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00D2 CTSIGPFTCITR8     L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00D4 CTSINMFTCITR      L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00D6 CTSIPABONTR       L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00D8 CTSIPABOFFTR      L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00DA CTSIMFICLKONTXTR  L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00DC CTSIMFICLKOFFTXTR L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00DE CTSIMFICLKONRXTR  L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00E0 CTSIMFICLKOFFRXTR L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00E2 CTSIDSTR          L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x00E4 CTSIFTC           L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00E6 CTSIFTCLR         L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00E8 CTSIFTCITR        L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00EA CTSIFC            L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00EC CTSIFCLR          L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00EE CTSIFCITR         L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00F0 CTSIPSFTCWCR      L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00F2 CTSISFTCCR        L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00F4 CTSIFTCCR         L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00F6 CTSIFCCR          L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00F8 CTSIHRFTCLR       L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x00FA CTSISETR          L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00FC CTSIGIOONTRA      L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x00FE CTSIDSPGPTR       L1 off          rw(Ctsi::dspgptr_rd, Ctsi::dspgptr_wr_lle);
        0x0100 CTSIIIDR3         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<2>, Ctsi::iidr_wr::<2>);
        0x0102 CTSIIIDR4         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<3>, Ctsi::iidr_wr::<3>);
        0x0104 CTSIIIDR5         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<4>, Ctsi::iidr_wr::<4>);
        0x0106 CTSIIIDR6         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<5>, Ctsi::iidr_wr::<5>);
        0x0108 CTSIIIDR7         L2 warn(0xFFFF) rw(Ctsi::iidr_rd::<6>, Ctsi::iidr_wr::<6>);
        0x010A CTSIMCUDMAIRSR1   L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x010C CTSIMCUDMAIRSR2   L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x010E CTSICTCWCR        L2 warn(0x3FFF) rw(Ctsi::ctcwcr_rd, Ctsi::ctcwcr_wr);
        0x0110 reserved;
        0x0112 CTSIMTPCR         L3 off          r(Ctsi::mtpcr_rd);
        0x0114 CTSIMTPLR         L3 warn(0xFFFF) rw(Ctsi::mtplr_rd, Ctsi::mtplr_wr);
        0x0116 CTSIMTCR          L3 off          r(Ctsi::mtcr_rd);
        0x0118 CTSIMTITR         L3 warn(0xFFFF) rw(Ctsi::mtitr_rd, Ctsi::mtitr_wr);
        0x011A CTSIMNFITR        L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x011C CTSITASTR         L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x011E CTSIFC2ITR        L2 off          rw(Ctsi::tdma_rd, Ctsi::tdma_wr);
        0x0120 CTSIFMCFR         L0 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
        0x0122 CTSISCFMR         L2 off          r(Ctsi::scfmr_rd);
        0x0124 CTSISCFMTR        L1 off          rw(Ctsi::lat_rd, Ctsi::lat_wr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_bus::Slot;

    /// Every name of the block map is a register of LLE mode's table at its offset, and nothing else is: 114
    /// registers, HLE mode's 33 holes reserved where [`super::REGS`] has them, the rest absent.
    #[test]
    fn the_lle_table_names_every_register_of_the_block_map() {
        let (mut regs, mut holes) = (0, 0);
        for off in (0..super::super::SIZE).step_by(2) {
            match REGS_LLE.slot(off) {
                Some(Slot::Reg(s)) => {
                    regs += 1;
                    let row = row_at(off).unwrap_or_else(|| panic!("+0x{off:03X} {} has no row", s.name));
                    assert_eq!((u32::from(row.off), row.name), (off, s.name));
                }
                Some(Slot::Reserved) => {
                    holes += 1;
                    assert!(
                        matches!(super::super::REGS.slot(off), Some(Slot::Reserved)),
                        "+0x{off:03X}"
                    );
                }
                _ => assert!(row_at(off).is_none(), "+0x{off:03X} has a row and no register"),
            }
        }
        assert_eq!((regs, holes), (114, 33));
        assert!(ROWS.windows(2).all(|w| w[0].off < w[1].off), "the rows in offset order");
        assert!(row_at(0x04B).is_none() && row_at(0x12E).is_none());
    }

    /// HLE mode's registers enter LLE mode's table as [`super::REGS`] declares them: the name, the rung, the contract
    /// and which accessors exist. The DSP half resets only the registers HLE mode's table does not have.
    #[test]
    fn hle_registers_keep_their_specs() {
        for off in (0..super::super::SIZE).step_by(2) {
            let Some(Slot::Reg(hle)) = super::super::REGS.slot(off) else {
                continue;
            };
            let Some(Slot::Reg(l)) = REGS_LLE.slot(off) else {
                panic!("+0x{off:03X} {} is not in LLE mode's table", hle.name)
            };
            assert_eq!(
                (
                    hle.name,
                    hle.rung,
                    hle.contract,
                    hle.legal_mask,
                    hle.read.is_some(),
                    hle.write.is_some()
                ),
                (
                    l.name,
                    l.rung,
                    l.contract,
                    l.legal_mask,
                    l.read.is_some(),
                    l.write.is_some()
                ),
                "+0x{off:03X}"
            );
            assert_eq!(
                row_at(off).and_then(|r| r.reset),
                None,
                "+0x{off:03X}: HLE mode's reset is HLE mode's"
            );
        }
        for row in &ROWS {
            let hle_s = matches!(super::super::REGS.slot(u32::from(row.off)), Some(Slot::Reg(_)));
            let half_s = row.reset.is_some() || matches!(row.rule, Rule::Clear { .. }) && !hle_s;
            assert!(
                hle_s != half_s,
                "+0x{:03X} {}: HLE mode's or the DSP half's, not both",
                row.off,
                row.name
            );
        }
    }

    /// Each pair's set half is followed by its clear half, and the DSP half's words start where the rows say.
    #[test]
    fn pairs_and_resets() {
        for (i, row) in ROWS.iter().enumerate() {
            if row.rule == Rule::Set {
                let next = ROWS[i + 1];
                assert!(
                    matches!(next.rule, Rule::Clear { .. }),
                    "{} then {}",
                    row.name,
                    next.name
                );
                assert_eq!(next.off, row.off + 2);
            }
        }
        let mut h = DspHalf::new(MasterId(2));
        assert_eq!((h.mask, h.cc1, h.cc2, h.rtc), ([0xFFFF; GROUPS], 0x0001, 0, 0));
        h.reset();
        assert_eq!(h.dsp, MasterId(2), "a reset keeps the wiring");
        assert_eq!(h.latch[(DSTR >> 1) as usize], 0x07FF, "CTSIDSTR");
        assert_eq!(row_at(DSTR).map(|r| r.name), Some("CTSIDSTR"));
        assert_eq!(row_at(HRFTCLR).map(|r| r.name), Some("CTSIHRFTCLR"));
        assert_eq!(h.latch[(0x048 >> 1) as usize], 0xFFFF, "CTSISCSBFTCR");
        assert_eq!(h.peek(DSPCCCR1), Some(0xFFFE), "the clear half reads the complement");
        assert_eq!(h.peek(dsp_imcr(4)), Some(0), "all masked: nothing enabled");
        assert_eq!(h.peek(0x040), None, "HLE mode's RETHR is Ctsi::peek_at's to peek");
    }
}
