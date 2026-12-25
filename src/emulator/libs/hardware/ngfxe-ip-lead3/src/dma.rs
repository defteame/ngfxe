// SPDX-License-Identifier: MPL-2.0

//! The Lead3 megacell's DMA at DSP ports `0x1800`–`0x184F`, the private page `0x1800` ([`crate::pages`]) \[D: the
//! firmware's use\]. Four channels move words between the DSP's own RAM (the local port) and its data space (the
//! external port). Each start runs one transfer; at its end the channel's done bit is set and `HW_DSPDMAInt` raised (on
//! the UPP8M `0x424`, the CTSI's IIDR5 bit 4, the Lead3's vector 6) on the net the node wires
//! (`LEAD3_DMA` in each node's `wiring`: the UPP's and the WD2's).
//!
//! The speech code needs it \[C\]. The voice recorder's first request (`E8/19`) makes it load 6,192 words from bank 7
//! into its RAM in three transfers (RH-20 04.08: `0x20CDFB` → `0xB5F6`, 988 words; `0x20D1D7` → `0xCD26`, 256;
//! `0x20DBE6` → `0xB9D2`, 4,948; contiguous in RAM from `0xB5F6` to `0xCE26`) and poll bit 1 of its completion word
//! (`0x4297ED`–`0x42982E`, calling the L1's scheduler inside the loop). With latches alone no transfer ends and no
//! frame of the recording (`E8/1D`) is sent.
//!
//! The firmware's use, at RH-20 04.08's addresses \[C: the code, read; the machine's runs\]. Family B's code has the
//! same shape at its own: RM-37 03.10's driver forms a channel's port at `0x4202CF`, its `HW_DSPDMAInt` handler reads
//! `0x1802` twice at `0x041E40`, and its initialisation reads `0x1802` and `0x1804` at `0x83DA61`. So do the WD2
//! programs' (`ngfxe-node-wd2`'s `src/dma.rs` has their addresses).
//!
//! | Port | The firmware | The model |
//! |---|---|---|
//! | `0x1801` | written `2` once by `main`'s initialisation (`0x84B809`) | a latch \[S: an enable no reached code clears\] |
//! | `0x1802` | read and discarded by the initialisation (`0x84B7F7`); read twice and OR-ed by the `HW_DSPDMAInt` handler (v6, `0x04377E`), bits 0–3 the channels whose transfers ended | the done bits, one per channel, cleared by a read \[D: the discarded read and the handler's pair of reads are that idiom\] |
//! | `0x1803` | written `0x0F` by the initialisation | the channels whose done raises `HW_DSPDMAInt` \[S\] |
//! | `0x1804` | read and discarded by the initialisation; read twice and OR-ed by the bus-error handler (v24, `0x043B43`), bits 0–3 passed to the same completion code with an error status | the error bits, cleared by a read and never set: the model's transfers do not fail \[S\] |
//! | `0x1805` | written `0x0F` by the initialisation | a latch \[S: the errors' enable\] |
//! | `0x1810 + 16c` | the channel's control (`c` 0–3; the driver refuses a fifth, `0x420394`): written `4` first, then `0x0201`-like words with bit 0 last (`0x42037D`); the abort writes `OR 3`, then `OR 4` (`0x4203A5`) | bit 0 starts the transfer the other registers describe, when bits 1 and 2 are clear; bit 1 or 2 stops the channel, abandoning a transfer in flight with no done \[D: the abort's sequence and the start's first write\]; bit 6 makes the local port the source, else the destination \[D: the driver sets it exactly when its caller's flag names the external address as the destination, `0x420328`–`0x42032E`\] |
//! | `+1` | read only on the error path (bits `0x08`, `0x10`, `0x20`: the fault's kind, `0x0437DD`) | reads 0 \[S\] |
//! | `+2` | the count in words (`0x3DC`, `0x100`, `0x1354` above) | the count |
//! | `+4` | the local address. RH-20's driver maps the CPU's word `w` to `w − 0x4000` for `0x4000 ≤ w < 0x6000` and `w − 0x5000` for `w ≥ 0x7000`, and spins on the rest (`w < 0x4000` and the API RAM's `0x6000`–`0x6FFF`, `0x4202E7`–`0x420319`); RM-37's maps to `w − 0x8000` with no check (03.10 `0x4202F1`) | the local word, mapped back to the CPU's by the silicon's map, [`LocalMap`] \[D\] |
//! | `+5`, `+6` | the external address's high and low words (`MOV HI(ACx)`, `MOV ACx`) | the external data word, 24 bits |
//!
//! The completion (v6 → `0x0437A6`) writes 3 to the word whose address the caller gave with the start, which the
//! speech code polls, and starts any start the driver queued while another channel ran (`0x7998`). The driver wakes the
//! DMA's idle domain before a start (clears `RHEA_ICR` bits 0–1 and executes `IDLE`, `0x420233`–`0x420247`) and idles
//! it again when no channel is busy (`0x043835`–`0x04384A`). The domains are not modelled: the DMA runs whenever
//! started \[S\].
//!
//! The model latches the registers. A start fixes the transfer (source, destination, count) from the channel's
//! registers at that write and makes it due [`TICKS_A_WORD`] machine ticks a word later \[S: the rate is not measured;
//! the firmware waits for the done\]. At the due tick the node, which owns the memory, moves the words through the
//! DSP's memory view (`ngfxe_subsys_lead3::dma`) and calls [`Dma::complete`]. A channel runs one transfer at a time; a
//! start while one is in flight replaces it \[S: the driver never does so; it queues\].
//!
//! The local port's map ([`LocalMap`]) is a fact of the die's DSP (`ngfxe_desc::Lead3MegacellFacts::local_map`),
//! which the node passes to [`Dma::with_map`]; the block reads no silicon id. RM-37 03.10's enhanced-full-rate speech
//! code loads 5,379 words from the flash to local `0x1FF0`, the CPU's `0x9FF0` by its driver's map; under RH-20's map
//! the same transfer would land on the API RAM's rings (the CPU's `0x5FF0` on).

use ngfxe_emu_bus::{Device, Fidelity, Rung, Side};
use ngfxe_emu_core::{Access, Ctx, Effects, MasterId, ResetKind, Stream, Width};
use ngfxe_emu_state::Visit;

/// The DMA's first port \[C: the page's census\].
pub const BASE: u16 = 0x1800;
/// Its channels \[C: the driver refuses a channel number of 4 or more\].
pub const CHANNELS: usize = 4;
/// A channel's first port: `CH0 + 16c` \[C\].
pub const CH0: u16 = 0x1810;
/// A channel's ports.
pub const CH_WORDS: usize = 16;
/// The global registers' ports (`0x1800`–`0x180F`).
pub const GLOBAL_WORDS: usize = 16;
/// The ports the device answers: the global registers and the four channels.
pub const WORDS: usize = GLOBAL_WORDS + CHANNELS * CH_WORDS;
/// The global control's offset (`0x1801`).
pub const GCR: usize = 0x1;
/// The done bits (`0x1802`): cleared by a read.
pub const DONE: usize = 0x2;
/// The done bits' interrupt enable (`0x1803`).
pub const DONE_EN: usize = 0x3;
/// The error bits (`0x1804`): cleared by a read; never set by the model.
pub const ERR: usize = 0x4;
/// The error bits' enable (`0x1805`).
pub const ERR_EN: usize = 0x5;
/// A channel's control (`+0`).
pub const CTRL: usize = 0x0;
/// Its status (`+1`): reads 0.
pub const STAT: usize = 0x1;
/// Its count, words (`+2`).
pub const COUNT: usize = 0x2;
/// Its local address (`+4`).
pub const LOCAL: usize = 0x4;
/// Its external address's high word (`+5`).
pub const EXT_HI: usize = 0x5;
/// Its external address's low word (`+6`).
pub const EXT_LO: usize = 0x6;
/// The control's start bit.
pub const START: u16 = 0x0001;
/// The control's stop bits (either).
pub const STOP: u16 = 0x0006;
/// The control's direction: the local port is the source.
pub const LOCAL_TO_EXT: u16 = 0x0040;
/// Machine ticks a word moved \[S\].
pub const TICKS_A_WORD: u64 = 1;
/// The section's leaf (LLE mode only; `lead3.dma` on the UPP node, a flat name its format keeps, and on the WD2 node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lead3.dma", STATE_VERSION);
/// Its version.
pub const STATE_VERSION: u32 = 2;

/// How the DMA's local port reaches the CPU's data words, the silicon's \[D: each family's driver\]. There is no
/// default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalMap {
    /// UPP8M v3 (RH-20), around the API RAM: local `0x0000`–`0x1FFF` is the words `0x4000`–`0x5FFF`, `0x2000`–`0xAFFF`
    /// the words `0x7000`–`0xFFFF`.
    AroundApi,
    /// UPP8M v2.2 (RM-37) and UPP_WD2: local `0x0000`–`0x7FFF` the words `0x8000`–`0xFFFF`.
    High,
}

impl LocalMap {
    /// Its value in the section's fact.
    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            LocalMap::AroundApi => 0,
            LocalMap::High => 1,
        }
    }

    /// The CPU's data word at local address `local`, or `None` past the port's reach.
    #[must_use]
    pub const fn word(self, local: u32) -> Option<u32> {
        match self {
            LocalMap::AroundApi if local < 0x2000 => Some(local + 0x4000),
            LocalMap::AroundApi if local < 0xB000 => Some(local + 0x5000),
            LocalMap::High if local < 0x8000 => Some(local + 0x8000),
            _ => None,
        }
    }

    /// The local address of the CPU's data word `w` ([`LocalMap::word`]'s inverse), or `None` outside the port's
    /// reach.
    #[must_use]
    pub const fn local(self, w: u32) -> Option<u32> {
        match self {
            LocalMap::AroundApi if w >= 0x4000 && w < 0x6000 => Some(w - 0x4000),
            LocalMap::AroundApi if w >= 0x7000 && w <= 0xFFFF => Some(w - 0x5000),
            LocalMap::High if w >= 0x8000 && w <= 0xFFFF => Some(w - 0x8000),
            _ => None,
        }
    }
}

/// One transfer a start fixed. `src` and `dst` are CPU data words, the local side already mapped by [`LocalMap`];
/// `None` is out of the local port's reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Transfer {
    /// The channel.
    pub channel: u8,
    /// The first source word.
    pub src: Option<u32>,
    /// The first destination word.
    pub dst: Option<u32>,
    /// Words.
    pub count: u16,
    /// Whether the source is the local port (the control's bit 6); else the destination is.
    pub local_src: bool,
    /// The local port's map.
    pub map: LocalMap,
}

impl Transfer {
    /// Word `k`'s source and destination, `k` words on. The local side counts in the local port's addresses, so
    /// through local `0x1FFF` under RH-20's map it goes on at the CPU's `0x7000` \[S: the port's addresses are its
    /// own; no transfer seen crosses there\]; it is `None` past the port's reach.
    #[must_use]
    pub fn word(&self, k: u32) -> (Option<u32>, Option<u32>) {
        let map = self.map;
        let local = |w: Option<u32>| w.and_then(|w| map.local(w)).and_then(|l| map.word(l.wrapping_add(k)));
        let ext = |w: Option<u32>| w.map(|w| w.wrapping_add(k));
        if self.local_src {
            (local(self.src), ext(self.dst))
        } else {
            (ext(self.src), local(self.dst))
        }
    }
}

/// A channel's transfer in flight.
#[derive(Visit, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct InFlight {
    /// Whether one is.
    #[state]
    pub busy: bool,
    /// The machine tick it ends at.
    #[state]
    pub due: u64,
    /// The source's first data word (`u32::MAX`: out of the local port's reach).
    #[state]
    pub src: u32,
    /// The destination's.
    #[state]
    pub dst: u32,
    /// Words.
    #[state]
    pub count: u16,
    /// Whether the source is the local port.
    #[state]
    pub local_src: bool,
}

/// The DMA.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Dma {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// Master ticks a machine tick (an access's time over this is its machine tick).
    #[fact("master ticks a machine tick")]
    pub master_per_tick: u64,
    /// The local port's map, the silicon's ([`LocalMap::to_u8`]).
    #[fact("the local port's map (0 around the API RAM, UPP8M v3; 1 from 0x8000, v2.2)")]
    pub local_map: u8,
    /// The latches: the global registers, then each channel's sixteen.
    #[state]
    pub word: [u16; WORDS],
    /// Each channel's transfer in flight.
    #[state]
    pub run: [InFlight; CHANNELS],
    /// Reads of its ports: the MCU's, the DSP's.
    #[state]
    pub n_reads: [u64; 2],
    /// Writes: the MCU's, the DSP's.
    #[state]
    pub n_writes: [u64; 2],
    /// Transfers started.
    #[state]
    pub n_started: u64,
    /// Transfers ended (their done set).
    #[state]
    pub n_done: u64,
    /// Transfers stopped in flight.
    #[state]
    pub n_stopped: u64,
    /// Words moved.
    #[state]
    pub n_words: u64,
    /// Words the node could not move (an address its view does not map, or a store it may not write).
    #[state]
    pub n_refused: u64,
    /// `HW_DSPDMAInt` raised.
    #[state]
    pub n_irqs: u64,
    /// Accesses past the device's ports.
    #[state]
    pub n_past: u64,
}

impl Dma {
    /// The DMA at its reset, for a node whose DSP agent is bus master `dsp`, whose accesses carry `master_per_tick`
    /// master ticks a machine tick, and whose die's DSP facts give the local port's map `map`.
    #[must_use]
    pub fn with_map(dsp: MasterId, master_per_tick: u64, map: LocalMap) -> Dma {
        Dma {
            dsp,
            master_per_tick: master_per_tick.max(1),
            local_map: map.to_u8(),
            word: [0; WORDS],
            run: [InFlight::default(); CHANNELS],
            n_reads: [0; 2],
            n_writes: [0; 2],
            n_started: 0,
            n_done: 0,
            n_stopped: 0,
            n_words: 0,
            n_refused: 0,
            n_irqs: 0,
            n_past: 0,
        }
    }

    /// The latch of port `port`, as written (the done and error bits as they stand).
    #[must_use]
    pub fn latch(&self, port: u16) -> Option<u16> {
        self.word.get(usize::from(port.checked_sub(BASE)?)).copied()
    }

    /// Reads and writes of its ports by side: `[mcu reads, dsp reads, mcu writes, dsp writes]`.
    #[must_use]
    pub const fn counts(&self) -> [u64; 4] {
        [self.n_reads[0], self.n_reads[1], self.n_writes[0], self.n_writes[1]]
    }

    const fn ch(c: usize, reg: usize) -> usize {
        GLOBAL_WORDS + c * CH_WORDS + reg
    }

    /// The machine tick the earliest transfer in flight ends at; `u64::MAX` when none is.
    #[must_use]
    pub fn due(&self) -> u64 {
        self.run
            .iter()
            .filter(|r| r.busy)
            .map(|r| r.due)
            .min()
            .unwrap_or(u64::MAX)
    }

    /// The earliest transfer in flight that has ended by machine tick `now` (the lowest channel first at one tick), for
    /// the node to move its words and then [`Dma::complete`] it; `None` when none has.
    #[must_use]
    pub fn next_due(&self, now: u64) -> Option<Transfer> {
        let mut best: Option<usize> = None;
        for (c, r) in self.run.iter().enumerate() {
            if r.busy && r.due <= now && best.is_none_or(|b| r.due < self.run[b].due) {
                best = Some(c);
            }
        }
        let c = best?;
        let r = &self.run[c];
        let at = |w: u32| (w != u32::MAX).then_some(w);
        Some(Transfer {
            channel: c as u8,
            src: at(r.src),
            dst: at(r.dst),
            count: r.count,
            local_src: r.local_src,
            map: self.map(),
        })
    }

    /// The local port's map.
    #[must_use]
    pub const fn map(&self) -> LocalMap {
        if self.local_map == LocalMap::High.to_u8() {
            LocalMap::High
        } else {
            LocalMap::AroundApi
        }
    }

    /// Ends channel `channel`'s transfer, `moved` words moved and `refused` not: sets its done bit and returns whether
    /// to raise `HW_DSPDMAInt` (the channel's bit set in `0x1803`).
    pub fn complete(&mut self, channel: u8, moved: u64, refused: u64) -> bool {
        let c = usize::from(channel) % CHANNELS;
        if !self.run[c].busy {
            return false;
        }
        self.run[c].busy = false;
        self.n_done = self.n_done.wrapping_add(1);
        self.n_words = self.n_words.wrapping_add(moved);
        self.n_refused = self.n_refused.wrapping_add(refused);
        self.word[DONE] |= 1 << c;
        let raise = self.word[DONE_EN] & (1 << c) != 0;
        if raise {
            self.n_irqs = self.n_irqs.wrapping_add(1);
        }
        raise
    }

    /// A control write to channel `c` at machine tick `now`: a start fixes the transfer, a stop abandons one.
    fn control(&mut self, c: usize, v: u16, now: u64) {
        if v & STOP != 0 {
            if self.run[c].busy {
                self.run[c].busy = false;
                self.n_stopped = self.n_stopped.wrapping_add(1);
            }
            return;
        }
        if v & START == 0 {
            return;
        }
        let r = |reg: usize| self.word[Self::ch(c, reg)];
        let count = r(COUNT);
        let local = self.map().word(u32::from(r(LOCAL))).unwrap_or(u32::MAX);
        let ext = (u32::from(r(EXT_HI)) << 16 | u32::from(r(EXT_LO))) & 0x00FF_FFFF;
        let local_src = v & LOCAL_TO_EXT != 0;
        let (src, dst) = if local_src { (local, ext) } else { (ext, local) };
        self.run[c] = InFlight {
            busy: true,
            due: now.saturating_add(u64::from(count).saturating_mul(TICKS_A_WORD)),
            src,
            dst,
            count,
            local_src,
        };
        self.n_started = self.n_started.wrapping_add(1);
    }

    /// One report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "lead3.dma  {} transfer(s) started, {} done, {} stopped in flight, {} in flight; {} word(s) moved, {} \
             refused; HW_DSPDMAInt raised {} time(s); GCR=0x{:04X} done=0x{:04X} enable=0x{:04X}",
            self.n_started,
            self.n_done,
            self.n_stopped,
            self.run.iter().filter(|r| r.busy).count(),
            self.n_words,
            self.n_refused,
            self.n_irqs,
            self.word[GCR],
            self.word[DONE],
            self.word[DONE_EN]
        )
    }
}

impl Device for Dma {
    // the idle domain, the rate and the error paths are not modelled
    const FIDELITY: Fidelity = Fidelity {
        device: "lead3.dma",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let i = (a.off >> 1) as usize;
        if i >= WORDS {
            self.n_past += 1;
            fx.count_unknown(false);
            return fx.fault_value(a.size());
        }
        self.n_reads[Side::of(a, self.dsp).index()] += 1;
        let v = self.word[i];
        match i {
            // the done and error bits clear on a read
            DONE | ERR => self.word[i] = 0,
            _ if i >= GLOBAL_WORDS && (i - GLOBAL_WORDS) % CH_WORDS == STAT => return 0,
            _ => {}
        }
        u32::from(v)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        let i = (a.off >> 1) as usize;
        if i >= WORDS {
            self.n_past += 1;
            fx.count_unknown(true);
            fx.print(
                Stream::Stderr,
                format_args!(
                    "LATCH  lead3.dma +0x{:03X}: past the DMA's {} ports (pc=0x{:08X})",
                    a.off, WORDS, a.origin.pc
                ),
            );
            return;
        }
        self.n_writes[Side::of(a, self.dsp).index()] += 1;
        let v = value as u16;
        match i {
            // a write changes neither the done nor the error bits [S]; the rest latch
            DONE | ERR => {}
            _ => self.word[i] = v,
        }
        if i >= GLOBAL_WORDS && (i - GLOBAL_WORDS) % CH_WORDS == CTRL {
            let now = a.time.0 / self.master_per_tick;
            self.control((i - GLOBAL_WORDS) / CH_WORDS, v, now);
        }
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.word.get((off >> 1) as usize).map_or(0, |&v| u32::from(v)))
    }

    /// The UPP reset: the latches to 0 and every transfer abandoned \[S\]; the counters stay.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.word = [0; WORDS];
        self.run = [InFlight::default(); CHANNELS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_core::{AccessAttrs, AccessCtx, AccessKind, AddrSpace, Origin, Time};

    const DSP: MasterId = MasterId(2);

    fn acc(port: u16, t: u64, write: bool) -> Access {
        let ctx = AccessCtx {
            master: DSP,
            origin: Origin { pc: 0, lr: 0, mode: 0 },
            attrs: AccessAttrs::NONE,
            time: Time(t),
        };
        let kind = if write { AccessKind::Write } else { AccessKind::Read };
        Access::new(&ctx, AddrSpace::Io, 2 * u32::from(port - BASE), Width::W16, kind)
    }

    #[test]
    fn a_start_is_due_a_word_a_tick_later_and_its_done_is_read_once() {
        let mut d = Dma::with_map(DSP, 1, LocalMap::AroundApi);
        let mut fx = Effects::default();
        let w = |d: &mut Dma, fx: &mut Effects, port: u16, v: u16, t: u64| {
            Device::write(d, &acc(port, t, true), u32::from(v), fx)
        };
        w(&mut d, &mut fx, 0x1803, 0x0F, 0);
        w(&mut d, &mut fx, 0x1810, 0x0004, 10);
        w(&mut d, &mut fx, 0x1812, 0x03DC, 10);
        w(&mut d, &mut fx, 0x1816, 0xCDFB, 10);
        w(&mut d, &mut fx, 0x1815, 0x0020, 10);
        w(&mut d, &mut fx, 0x1814, 0x65F6, 10);
        assert_eq!(d.due(), u64::MAX, "no start yet");
        w(&mut d, &mut fx, 0x1810, 0x0201, 100);
        assert_eq!(d.due(), 100 + 0x3DC);
        assert_eq!(d.next_due(100 + 0x3DB), None);
        let t = d.next_due(100 + 0x3DC).unwrap();
        assert_eq!(
            (t.channel, t.src, t.dst, t.count),
            (0, Some(0x20_CDFB), Some(0xB5F6), 0x3DC)
        );
        assert!(d.complete(0, 0x3DC, 0), "enabled: raised");
        assert_eq!(d.due(), u64::MAX);
        let r = |d: &mut Dma, fx: &mut Effects, port: u16| Device::read(d, &acc(port, 2000, false), fx);
        assert_eq!(r(&mut d, &mut fx, 0x1802), 1);
        assert_eq!(r(&mut d, &mut fx, 0x1802), 0, "cleared by the read");
    }

    #[test]
    fn a_stop_abandons_a_transfer_and_the_direction_bit_swaps_the_ports() {
        let mut d = Dma::with_map(DSP, 1, LocalMap::AroundApi);
        let mut fx = Effects::default();
        let w =
            |d: &mut Dma, fx: &mut Effects, port: u16, v: u16| Device::write(d, &acc(port, 0, true), u32::from(v), fx);
        w(&mut d, &mut fx, 0x1832, 4);
        w(&mut d, &mut fx, 0x1834, 0x0010);
        w(&mut d, &mut fx, 0x1836, 0x1234);
        w(&mut d, &mut fx, 0x1830, 0x0041);
        let t = d.next_due(4).unwrap();
        assert_eq!((t.channel, t.src, t.dst), (2, Some(0x4010), Some(0x1234)));
        w(&mut d, &mut fx, 0x1830, 0x0003);
        assert_eq!((d.due(), d.n_stopped), (u64::MAX, 1));
        assert!(!d.complete(2, 0, 0), "nothing in flight: no done");
        assert_eq!(d.latch(0x1802), Some(0));
    }

    #[test]
    fn the_local_port_skips_the_api_ram() {
        let around = LocalMap::AroundApi;
        assert_eq!(around.word(0), Some(0x4000));
        assert_eq!(around.word(0x1FFF), Some(0x5FFF));
        assert_eq!(around.word(0x2000), Some(0x7000));
        assert_eq!(around.word(0x65F6), Some(0xB5F6));
        assert_eq!(around.word(0xAFFF), Some(0xFFFF));
        assert_eq!(around.word(0xB000), None);
        for m in [LocalMap::AroundApi, LocalMap::High] {
            for w in [0x4000, 0x5FFF, 0x7000, 0x8000, 0x9FF0, 0xB5F6, 0xFFFF] {
                if let Some(l) = m.local(w) {
                    assert_eq!(m.word(l), Some(w), "{m:?} {w:#X}");
                }
            }
            for w in [0x3FFF, 0x6000, 0x6FFF, 0x1_0000] {
                assert_eq!(m.local(w), None, "{m:?} {w:#X}");
            }
        }
    }

    /// UPP8M v2.2's local port (RM-37): local `0x1FF0` is the CPU's `0x9FF0` (the enhanced full rate's 5,379-word
    /// load from the flash), and the port ends at local `0x7FFF`.
    #[test]
    fn upp8m_v2s_local_port_starts_at_0x8000() {
        let mut d = Dma::with_map(DSP, 1, LocalMap::High);
        let mut fx = Effects::default();
        let w =
            |d: &mut Dma, fx: &mut Effects, port: u16, v: u16| Device::write(d, &acc(port, 0, true), u32::from(v), fx);
        w(&mut d, &mut fx, 0x1812, 0x1503);
        w(&mut d, &mut fx, 0x1814, 0x1FF0);
        w(&mut d, &mut fx, 0x1815, 0x0043);
        w(&mut d, &mut fx, 0x1816, 0x6A5A);
        w(&mut d, &mut fx, 0x1810, 0x0201);
        let t = d.next_due(0x1503).unwrap();
        assert_eq!(
            (t.src, t.dst, t.count, t.local_src),
            (Some(0x43_6A5A), Some(0x9FF0), 0x1503, false)
        );
        assert_eq!(t.word(0x1502), (Some(0x43_7F5C), Some(0xB4F2)));
        assert_eq!(LocalMap::High.word(0x7FFF), Some(0xFFFF));
        assert_eq!(LocalMap::High.word(0x8000), None);
    }

    /// Under RH-20's map a transfer through local `0x1FFF` goes on at the CPU's `0x7000`, never into the API RAM, and
    /// the local side ends with the port's reach.
    #[test]
    fn a_transfer_runs_through_the_local_ports_addresses() {
        let mut d = Dma::with_map(DSP, 1, LocalMap::AroundApi);
        let mut fx = Effects::default();
        let w =
            |d: &mut Dma, fx: &mut Effects, port: u16, v: u16| Device::write(d, &acc(port, 0, true), u32::from(v), fx);
        // channel 1, the local port the source from local 0x1FF8
        w(&mut d, &mut fx, 0x1822, 0x20);
        w(&mut d, &mut fx, 0x1824, 0x1FF8);
        w(&mut d, &mut fx, 0x1826, 0x1234);
        w(&mut d, &mut fx, 0x1820, 0x0041);
        let t = d.next_due(0x20).unwrap();
        assert_eq!((t.channel, t.local_src), (1, true));
        assert_eq!(t.word(7), (Some(0x5FFF), Some(0x123B)));
        assert_eq!(t.word(8), (Some(0x7000), Some(0x123C)), "past the API RAM");
        // channel 2 into local 0xAFFE
        w(&mut d, &mut fx, 0x1832, 4);
        w(&mut d, &mut fx, 0x1834, 0xAFFE);
        w(&mut d, &mut fx, 0x1830, 0x0001);
        let t = d.next_due(4).unwrap();
        assert_eq!(t.channel, 2);
        assert_eq!((t.word(1).1, t.word(2).1), (Some(0xFFFF), None));
    }
}
