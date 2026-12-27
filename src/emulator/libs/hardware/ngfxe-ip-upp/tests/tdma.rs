// SPDX-License-Identifier: MPL-2.0

//! The CTSI's TDMA timing engine and the sleep controller's timing (`ngfxe_ip_upp::ctsi::tdma`), on a CTSI built as
//! the UPP node builds it (the 26 MHz machine tick, the 32,768 Hz sleep clock, the 13 MHz system clock) with its DSP
//! half attached (LLE mode). The tests program it through the DSP's side as the DSP's code does: a TDMA frame's limit
//! (45.002's 1,250 bits: 5,000 quarter bits), FTC loaded, a compare written.

use ngfxe_emu_core::{
    Access, AccessAttrs, AccessKind, AddrSpace, BusChange, Ctx, EffectSink, MasterId, NetId, Origin, Width,
};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock;
use ngfxe_ip_upp::ctsi::dsp::{self, DspHalf};
use ngfxe_ip_upp::ctsi::tdma::{self, CHANNELS, FC, FC2ITR, FCCR, FCITR, FTC, FTCCR, FTCITR, FTCLR, SETR, SFTCCR};
use ngfxe_ip_upp::ctsi::{self, Ctsi, CtsiConfig};

const DSP: MasterId = MasterId(2);
/// The machine tick: 26 MHz.
const MACHINE_HZ: u64 = 26_000_000;
/// A quarter bit: 12 system clocks of 13 MHz, 24 machine ticks \[D\].
const QB: u64 = 24;
/// A TDMA frame in quarter bits (45.002: 1,250 bits).
const FRAME: u64 = 5_000;
/// The frame counter's limit as the register list resets it (its modulus is one more).
const FC_MOD: u64 = 0x7FFF;

/// The fabric's side: the engine's raises applied to the block, as the node's drain applies them.
struct Apply<'a>(&'a mut Ctsi);

impl EffectSink for Apply<'_> {
    fn raise(&mut self, net: NetId) {
        self.0.raise_source(u32::from(net.0)).unwrap();
    }
    fn lower(&mut self, net: NetId) {
        self.0.lower_source(u32::from(net.0));
    }
    fn bus_change(&mut self, _: BusChange) {}
}

struct Rig {
    ctsi: Ctsi,
    cx: Ctx,
    /// The machine tick of the accesses and ticks.
    now: u64,
}

impl Rig {
    /// The block as the node builds it, at the sleep clock `input_hz`, in LLE mode (`lle`) or HLE mode.
    fn with(input_hz: u32, lle: bool) -> Rig {
        let mut ctsi = Ctsi::build(&CtsiConfig::machine(MACHINE_HZ), 0).unwrap();
        ctsi.set_clock(MACHINE_HZ, input_hz).unwrap();
        if lle {
            ctsi.attach_dsp_half(DSP);
        }
        Rig {
            ctsi,
            cx: Ctx::new("tdma"),
            now: 0,
        }
    }

    fn new() -> Rig {
        Rig::with(32_768, true)
    }

    fn access(&self, off: u32, kind: AccessKind) -> Access {
        Access {
            master: DSP,
            space: AddrSpace::Io,
            off,
            width: Width::W16,
            kind,
            attrs: AccessAttrs::CPU,
            origin: Origin {
                pc: 0x01_DA42,
                lr: 0,
                mode: 0,
            },
            time: clock::time(self.now),
        }
    }

    fn drain(&mut self) {
        let mut sink = Apply(&mut self.ctsi);
        self.cx.drain(&mut sink);
    }

    fn wr(&mut self, off: u32, v: u16) {
        let a = self.access(off, AccessKind::Write);
        self.ctsi.write_with(&a, u32::from(v), &mut self.cx.fx, &mut ());
        self.drain();
    }

    fn rd(&mut self, off: u32) -> u16 {
        let a = self.access(off, AccessKind::Read);
        let v = self.ctsi.read_with(&a, &mut self.cx.fx, &mut ());
        self.drain();
        v as u16
    }

    /// The MCU's write.
    fn mcu_wr(&mut self, off: u32, v: u16) {
        let a = Access {
            master: MasterId(0),
            space: AddrSpace::Data,
            ..self.access(off, AccessKind::Write)
        };
        self.ctsi.write_with(&a, u32::from(v), &mut self.cx.fx, &mut ());
        self.drain();
    }

    /// The device phase at `now`, its raises applied.
    fn tick(&mut self, now: u64) {
        self.now = now;
        self.ctsi.tick(now, &mut self.cx.fx, &mut ());
        self.drain();
    }

    /// Device phases at every due up to `until`: the machine's time jumps as the node's quiet window lets it.
    fn run_to(&mut self, until: u64) {
        while self.now < until {
            let t = self.ctsi.tick_due().min(until).max(self.now + 1);
            self.tick(t);
        }
    }

    /// Runs device phase by device phase until `pending(g) & bit`, returning the tick it first showed there (the
    /// block's due, never skipped).
    fn run_until_pending(&mut self, g: usize, bit: u16, limit: u64) -> Option<u64> {
        while self.now < limit {
            let t = self.ctsi.tick_due().min(limit).max(self.now + 1);
            self.tick(t);
            if self.ctsi.pending[g] & bit != 0 {
                return Some(self.now);
            }
        }
        None
    }

    /// The DSP's timing initialisation, the part the engine's frame needs: the limit a frame, every compare disarmed,
    /// FTC loaded with 0, at `now` (04.08 `0x84B9BA`'s order \[C\]; values from 45.002, not the firmware).
    fn init_frame(&mut self, now: u64) {
        self.now = now;
        for c in &CHANNELS {
            self.wr(u32::from(c.off), 0xFFFF);
        }
        self.wr(FTC, 0);
        self.wr(FTCLR, (FRAME - 1) as u16);
    }

    fn half(&self) -> &DspHalf {
        self.ctsi.dsp_half().unwrap()
    }

    /// The group-`g` bits pending, acknowledged (written 1 to clear through the DSP's side).
    fn ack(&mut self, g: u32, bits: u16) {
        self.wr(ctsi::iidr_off(g), bits);
    }
}

/// The quarter-bit edge index of machine tick `t`: the engine's edges are 24 ticks apart from its epoch (the CTSI's
/// reset, tick 0).
const fn edge_of(t: u64) -> u64 {
    t / QB
}

/// FTC counts quarter bits of 24 machine ticks and wraps at its limit, stepping FC; a load of FTC keeps the
/// prescaler's phase; FC counts to its limit and wraps.
#[test]
fn the_quarter_bit_and_the_frame() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000); // FTC = 0 after the edge at or before tick 1,000
    for k in [0u64, 1, 2, 7, 4_998, 4_999] {
        r.now = (base + k) * QB + 5;
        assert_eq!(u64::from(r.rd(FTC)), k, "FTC at quarter bit {k}");
        assert_eq!(r.rd(FC), 0);
    }
    r.now = (base + FRAME) * QB;
    assert_eq!((r.rd(FTC), r.rd(FC)), (0, 1), "the wrap steps FC");
    r.now = (base + 3 * FRAME + 17) * QB + 23;
    assert_eq!((r.rd(FTC), r.rd(FC)), (17, 3));
    // FC wraps at its limit: load it with the limit, and the next frame counts from 0
    r.wr(FC, (FC_MOD - 1) as u16);
    r.now = (base + 4 * FRAME) * QB;
    assert_eq!((r.rd(FTC), r.rd(FC)), (0, 0), "FC wraps at FCLR");
    let h = r.half();
    assert_eq!(h.tdma.qb_sys, 12, "PSFTCWCR's reset: 12 system clocks a quarter bit");
    assert_eq!(h.tdma.n_frames, 4);
}

/// Each compare interrupt (`GPFTCITR0..8` for `HW_GenFTCInt0..8`, IIDR7 bits 0–8; `NMFTCITR`, bit 11; `FTCITR`,
/// bit 10) pends its source at its own machine tick, never a tick early, again one frame later while armed, and never
/// again once written past the limit; its due is the block's due.
#[test]
fn each_compare_fires_at_its_exact_step() {
    let mut cases: Vec<(u32, u16)> = (0..9).map(|k| (tdma::gpftcitr(k), 1 << k)).collect();
    cases.push((tdma::NMFTCITR, 1 << 11));
    cases.push((FTCITR, 1 << 10));
    for (i, &(off, bit)) in cases.iter().enumerate() {
        let mut r = Rig::new();
        r.init_frame(1_000);
        let base = edge_of(1_000);
        let v = 100 + 373 * i as u64;
        r.wr(off, v as u16);
        let want = (base + v) * QB;
        let h = r.half();
        assert_eq!(h.tdma.due(&h.latch), want, "+0x{off:03X}: due at its edge");
        let at = r.run_until_pending(6, bit, want + 10).unwrap();
        assert_eq!(at, want, "+0x{off:03X}: at FTC = {v}");
        assert_eq!(r.ctsi.pending[6], bit, "+0x{off:03X}: its source alone");
        r.ack(6, bit);
        let again = r.run_until_pending(6, bit, want + FRAME * QB + 10).unwrap();
        assert_eq!(again, want + FRAME * QB, "+0x{off:03X}: a frame later");
        r.ack(6, bit);
        // disarmed as the DSP disarms a compare that has fired: a value past the limit
        r.wr(off, (FRAME + 10_000) as u16);
        assert_eq!(
            r.run_until_pending(6, bit, want + 3 * FRAME * QB),
            None,
            "+0x{off:03X}: disarmed"
        );
        assert_eq!(
            r.half().tdma.due(&r.half().latch),
            u64::MAX,
            "nothing armed, nothing due"
        );
    }
}

/// The frame counter's compares at their wraps: `FCITR` pends `HW_FrameCounterInt` (IIDR7 bit 9) when FC becomes
/// its value, `FC2ITR` `HW_FC2Int` (bit 13).
#[test]
fn the_frame_counter_s_compares() {
    for (off, bit) in [(FCITR, 1u16 << 9), (FC2ITR, 1 << 13)] {
        let mut r = Rig::new();
        r.init_frame(1_000);
        let base = edge_of(1_000);
        r.wr(off, 3);
        let at = r.run_until_pending(6, bit, (base + 4 * FRAME) * QB).unwrap();
        assert_eq!(at, (base + 3 * FRAME) * QB, "+0x{off:03X}: the third wrap");
        assert_eq!(r.rd(FC), 3);
    }
}

/// `HW_SleepInt` (IIDR5 bit 8) is FTC reaching FTCITR in the frame FCITR names, the deep sleep's pair: FTCITR's own
/// source pends every frame, the frame counter's at the frame's start, the sleep's once.
#[test]
fn the_sleep_s_end_is_ftcitr_in_the_frame_fcitr_names() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.wr(FCITR, 2);
    r.wr(FTCITR, 1_234);
    let first_ftc = r.run_until_pending(6, 1 << 10, (base + FRAME) * QB).unwrap();
    assert_eq!(first_ftc, (base + 1_234) * QB);
    assert_eq!(r.ctsi.pending[4] & 0x0100, 0, "not in frame 0");
    let at = r.run_until_pending(4, 0x0100, (base + 3 * FRAME) * QB).unwrap();
    assert_eq!(at, (base + 2 * FRAME + 1_234) * QB, "frame 2, quarter bit 1,234");
    assert_eq!(
        r.ctsi.pending[6] & 0x0600,
        0x0600,
        "FTCITR's and FCITR's own sources pend with it (v9's 0x4219CB acknowledges both)"
    );
    assert_eq!(r.half().tdma.n_sleep, 1);
}

/// `SCSBFTCR` pends the DSP-only IIDR6 bit 1 at its edge. No MCU table names the source, so the MCU's line stays low
/// even with every MCU mask open.
#[test]
fn scsbftcr_raises_the_dsp_only_source() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    // the MCU opens its IIDR6 masks (group 2 stays masked: its software interrupts are always pending)
    let a = Access {
        master: MasterId::MCU,
        space: AddrSpace::Data,
        ..r.access(ctsi::imcr(tdma::SCSB_GROUP as u32), AccessKind::Write)
    };
    r.ctsi.write_with(&a, 0xFFFF, &mut r.cx.fx, &mut ());
    r.wr(tdma::SCSBFTCR, 777);
    let at = r
        .run_until_pending(tdma::SCSB_GROUP, tdma::SCSB_BIT, (base + FRAME) * QB)
        .unwrap();
    assert_eq!(at, (base + 777) * QB);
    assert!(!r.ctsi.irq_active(), "IIDR6 bit 1 is not the MCU's");
    assert_eq!(r.ctsi.poll_irq(), ctsi::IRQ_NONE);
    // the DSP's mask of it gates its request
    assert_eq!(
        r.ctsi.dsp_requests()[tdma::SCSB_GROUP] & tdma::SCSB_BIT,
        0,
        "masked at reset"
    );
    r.wr(dsp::dsp_imcr(tdma::SCSB_GROUP as u32), tdma::SCSB_BIT);
    assert_eq!(r.ctsi.dsp_requests()[tdma::SCSB_GROUP], tdma::SCSB_BIT);
}

/// The strobes, each at its exact tick: an on/off pair drives its line from the on edge to the off edge (GenIO A here),
/// the TX window from TTR to TSTR, and RTR counts an RX window's start.
#[test]
fn the_strobes_switch_at_their_edges() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.wr(tdma::GIOONTRA, 200);
    r.wr(tdma::GIOOFFTRA, 300);
    r.wr(tdma::TTR, 1_000);
    r.wr(tdma::TSTR, 1_600);
    r.wr(tdma::RTR, 2_500);
    let line = |r: &Rig, l: u8| r.ctsi.tdma_outputs().unwrap().0 & (1 << l) != 0;
    let mut seen = Vec::new();
    while r.now < (base + FRAME) * QB {
        let t = r.ctsi.tick_due();
        r.tick(t);
        seen.push((
            (r.now / QB) - base,
            line(&r, tdma::LINE_GIO_A),
            line(&r, tdma::LINE_TX),
            r.ctsi.tdma_outputs().unwrap().1[0],
        ));
    }
    let at = |qb: u64| seen.iter().find(|s| s.0 == qb).copied();
    assert_eq!(at(200), Some((200, true, false, 0)), "GenIO A on");
    assert_eq!(at(300), Some((300, false, false, 0)), "GenIO A off");
    assert_eq!(at(1_000), Some((1_000, false, true, 0)), "the TX window opens");
    assert_eq!(at(1_600), Some((1_600, false, false, 0)), "and closes");
    assert_eq!(at(2_500), Some((2_500, false, false, 1)), "an RX window starts");
    assert_eq!(r.half().tdma.rises[usize::from(tdma::LINE_GIO_A)], 1);
}

/// A frame stretched as the DSP adjusts its timing: FTCLR written with the frame's limit plus a correction wraps that
/// many quarter bits later; written back, the next frame is 5,000 again.
#[test]
fn a_stretched_frame() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.now = (base + 1_000) * QB;
    r.wr(FTCLR, (FRAME - 1 + 7) as u16);
    r.wr(FCITR, 1);
    let at = r.run_until_pending(6, 1 << 9, (base + 2 * FRAME) * QB).unwrap();
    assert_eq!(at, (base + FRAME + 7) * QB, "the first wrap 7 quarter bits late");
    r.wr(FTCLR, (FRAME - 1) as u16);
    r.wr(FCITR, 2);
    r.ack(6, 1 << 9);
    let at = r.run_until_pending(6, 1 << 9, (base + 3 * FRAME + 7) * QB + 1).unwrap();
    assert_eq!(at, (base + 2 * FRAME + 7) * QB, "the next frame a frame long");
}

/// The quarter bit's prescaler: `CTSIPSFTCWCR` + 1 system clocks a quarter bit, from the last edge on.
#[test]
fn the_prescaler_sets_the_quarter_bit() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    let t = (base + 10) * QB;
    r.now = t;
    r.wr(tdma::PSFTCWCR, 5); // 6 system clocks: 12 ticks
    r.wr(tdma::gpftcitr(4), 20);
    let at = r.run_until_pending(6, 1 << 4, t + 1_000).unwrap();
    assert_eq!(at, t + 10 * 12, "ten quarter bits of 12 ticks after the edge at {t}");
}

/// The sleep clock in LLE mode restarts after each registered event: RET written as a count from the last event, an
/// arrival RET + 1 edges after it. Each arrival pends the MCU's `0x407`, the DSP's `0x41F` and `HW_LatchTimingInt`
/// (IIDR5 bit 10) and captures the timing; the MCU then reads SCC counting from 0 again.
#[test]
fn registered_events_restart_the_sleep_clock_and_capture_the_timing() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    // RET ← SCC + 4, as the DSP writes it (0x421283): read SCC, add, write both halves
    let scc = (u32::from(r.rd(ctsi::SCCHR)) << 4) | u32::from(r.rd(ctsi::SCCLR));
    let ret = scc + 4;
    r.wr(ctsi::RETHR, (ret >> 4) as u16);
    r.wr(ctsi::RETLR, (ret & 0xF) as u16);
    let at = r.run_until_pending(4, 1 << 10, 1_000_000).unwrap();
    let c = &r.ctsi;
    assert_eq!(c.pending[2] & 0x0100, 0x0100, "0x407 for the MCU");
    assert_eq!(c.pending[4] & 0x0600, 0x0600, "0x41F and the latch for the DSP");
    let h = r.half();
    assert_eq!(h.tdma.n_captures, 1);
    let (ftc, fc) = (r.rd(FTCCR), r.rd(FCCR));
    let s = r.rd(SFTCCR);
    let pos = u64::from(ftc) * 12 + (u64::from(s) + 9) % 12; // the DSP's reading (0x421979: + 9 mod 12)
    assert_eq!(fc, 0);
    assert_eq!(
        pos,
        (at - edge_of(1_000) * QB) / 2,
        "the capture is the engine's position, in system clocks"
    );
    // the next event RET + 1 edges after this one: RET = 9 → the 10th edge
    r.wr(ctsi::RETHR, 0);
    r.wr(ctsi::RETLR, 9);
    r.ack(4, 0x0600);
    let edges0 = r.ctsi.n_input_edges;
    let _ = r.run_until_pending(4, 1 << 10, 10_000_000).unwrap();
    assert_eq!(r.ctsi.n_input_edges - edges0, 10, "RET + 1 edges");
    // the MCU reads SCC from 0 again: 3 edges on, SCC is 2 (the first edge restarts it)
    let edges = r.ctsi.n_input_edges;
    while r.ctsi.n_input_edges < edges + 3 {
        r.tick(r.ctsi.tick_due());
    }
    let scc = (u32::from(r.rd(ctsi::SCCHR)) << 4) | u32::from(r.rd(ctsi::SCCLR));
    assert_eq!(scc, 2, "restarted at 0, then 2 edges");
    assert_eq!(r.ctsi.scc_peek(r.now), 2);
}

/// Runs a calibration as the DSP's code runs it (`0x421283`, `0x421925`, `0x4212BE`): RET ← SCC + 4, the capture;
/// RET ← the window less one, the capture; the ratio from the two by the DSP's arithmetic (frames × 5,000 plus quarter
/// bits, times 12, plus the normalised prescaler reads). The system clocks per 2¹⁶ sleep clocks.
fn measure(input_hz: u32) -> (u64, u64) {
    let mut r = Rig::with(input_hz, true);
    r.init_frame(1_000);
    let scc = (u32::from(r.rd(ctsi::SCCHR)) << 4) | u32::from(r.rd(ctsi::SCCLR));
    let ret = scc + 4;
    r.wr(ctsi::RETHR, (ret >> 4) as u16);
    r.wr(ctsi::RETLR, (ret & 0xF) as u16);
    let _ = r.run_until_pending(4, 1 << 10, 10_000_000).unwrap();
    let cap = |r: &mut Rig| (r.rd(SFTCCR), r.rd(FTCCR), r.rd(FCCR));
    let (s1, f1, c1) = cap(&mut r);
    let window: u32 = 1 << 16;
    r.wr(ctsi::RETHR, ((window - 1) >> 4) as u16);
    r.wr(ctsi::RETLR, ((window - 1) & 0xF) as u16);
    r.ack(4, 0x0600);
    let e0 = r.ctsi.n_input_edges;
    let _ = r.run_until_pending(4, 1 << 10, u64::MAX / 2).unwrap();
    assert_eq!(
        r.ctsi.n_input_edges - e0,
        u64::from(window),
        "the window: 2^16 sleep clocks"
    );
    let (s2, f2, c2) = cap(&mut r);
    let frames = (i64::from(c2) + FC_MOD as i64 - i64::from(c1)) % FC_MOD as i64;
    let qbs = frames * FRAME as i64 + i64::from(f2) - i64::from(f1);
    let phase = |s: u16| (i64::from(s) + 9) % 12;
    let ratio = qbs * 12 + phase(s2) - phase(s1);
    (u64::try_from(ratio).unwrap(), r.now)
}

/// The sleep-clock meter against the model's clock: the DSP's calibration over two registered events 2¹⁶ sleep clocks
/// apart reads 26,000,000 system clocks per 2¹⁶ sleep clocks at 32,768 Hz (13 MHz exactly, as the 16.16 value the
/// MCU's `F2/04` checks), inside the window the MCU's time server accepts (±150 ppm). On a sleep clock 12 Hz fast it
/// reads that clock's ratio to within one system clock, outside the window (the negative control).
#[test]
fn the_sleep_clock_meter_reads_the_model_s_clock() {
    let (exact, _) = measure(32_768);
    assert_eq!(exact, 26_000_000, "13 MHz × 2^16 / 32,768");
    let window = 26_000_000u64 * 150 / 1_000_000;
    assert!(exact.abs_diff(26_000_000) <= window);
    let (fast, _) = measure(32_780);
    let want = 13_000_000u64 * 65_536 / 32_780;
    assert!(fast.abs_diff(want) <= 1, "{fast} against {want}");
    assert!(fast.abs_diff(26_000_000) > window, "a 366 ppm crystal is rejected");
}

/// The load a registered event schedules. In the firmware's order, the DSP writes SETR, RET = D − SETR − 2 counted
/// from its capture, then the timing it predicts for a point D sleep clocks after the capture (0x421171's arithmetic on
/// an exact calibration). The event comes; `SETR + 1` edges later the load pends `HW_LoadTimingInt` (IIDR5 bit 11) and
/// lands on the running timing within the prediction's rounding. A prediction ten quarter bits off moves the timing by
/// that much.
#[test]
fn the_load_lands_on_the_running_timing() {
    for (miss, want_skew) in [(0i64, 0i64), (10, 120)] {
        let mut r = Rig::new();
        r.init_frame(1_000);
        let scc = (u32::from(r.rd(ctsi::SCCHR)) << 4) | u32::from(r.rd(ctsi::SCCLR));
        r.wr(ctsi::RETHR, ((scc + 4) >> 4) as u16);
        r.wr(ctsi::RETLR, ((scc + 4) & 0xF) as u16);
        let _ = r.run_until_pending(4, 1 << 10, 10_000_000).unwrap();
        let (s, f, c) = (r.rd(SFTCCR), r.rd(FTCCR), r.rd(FCCR));
        // the prediction (0x421171), on the exact ratio 26,000,000
        let d: u64 = 20_000;
        let setr: u64 = 100;
        let p = d * 26_000_000 / 65_536 + 4;
        let (q, rem) = (p / 60_000, p % 60_000);
        let (qb, r12) = (rem / 12, rem % 12);
        let x = r12 + (u64::from(s) + 9) % 12;
        let ftc_w = u64::from(f) + qb + x / 12 + 1;
        let fccr = (u64::from(c) + q + ftc_w / FRAME) % FC_MOD;
        let ftccr = ((ftc_w % FRAME) as i64 + miss).rem_euclid(FRAME as i64) as u16;
        // the firmware's order: SETR at the initialisation, then RET, then the three (03.10 `0x424B73`, `0x424B81`)
        r.wr(SETR, setr as u16);
        let ret = d - setr - 2;
        r.wr(ctsi::RETHR, (ret >> 4) as u16);
        r.wr(ctsi::RETLR, (ret & 0xF) as u16);
        r.wr(SFTCCR, ((x + 2) % 12) as u16);
        r.wr(FTCCR, ftccr);
        r.wr(FCCR, fccr as u16);
        r.ack(4, 0x0E00);
        let e0 = r.ctsi.n_input_edges;
        let _ = r.run_until_pending(4, 1 << 9, u64::MAX / 2).unwrap();
        assert_eq!(
            r.ctsi.n_input_edges - e0,
            ret + 1,
            "the wake event RET + 1 edges after the capture"
        );
        let _ = r.run_until_pending(4, 1 << 11, u64::MAX / 2).unwrap();
        assert_eq!(
            r.ctsi.n_input_edges - e0,
            d,
            "the load SETR + 1 edges later: D after the capture"
        );
        let h = r.half();
        assert_eq!(h.tdma.n_loads, 1);
        let skew = i64::from(h.tdma.load_skew);
        assert!(
            (skew - want_skew).abs() <= 1,
            "miss {miss}: the load moved the timing by {skew} system clocks"
        );
    }
}

/// A write of RET disarms a load not yet triggered. The DSP arms a sleep's load as the firmware does (RET, then the
/// three, with a prediction 500 frames off so that a load would show), then abandons the sleep by writing RET alone
/// (the heartbeat's 2¹⁶, RM-37 03.10 `0x424AE4`): the next event captures the timing, nothing loads, and the frame
/// count runs on. A load an event has already scheduled still lands when RET is written between that event and the
/// load.
#[test]
fn a_ret_write_disarms_a_load_not_yet_triggered() {
    let arm = |r: &mut Rig, ret: u32| {
        r.wr(SETR, 10);
        r.wr(ctsi::RETHR, (ret >> 4) as u16);
        r.wr(ctsi::RETLR, (ret & 0xF) as u16);
        let fc = r.rd(FC);
        r.wr(SFTCCR, 0);
        r.wr(FTCCR, 1_234);
        r.wr(FCCR, (u64::from(fc) + 500) as u16 % FC_MOD as u16);
    };
    // abandoned: armed, then RET alone; the next event (2^16 edges on) loads nothing
    let mut r = Rig::new();
    r.init_frame(1_000);
    arm(&mut r, 50);
    r.wr(ctsi::RETHR, 0x1000);
    r.wr(ctsi::RETLR, 0);
    r.ack(4, 0x0E00);
    let fc0 = u64::from(r.rd(FC));
    let t0 = r.now;
    let at = r.run_until_pending(4, 1 << 10, u64::MAX / 2).unwrap();
    assert_eq!(r.half().tdma.n_captures, 1, "the heartbeat's event captured the timing");
    // well past SETR + 1 edges: no load pends, the count runs on
    let end = at + 200 * 800;
    assert_eq!(r.run_until_pending(4, 1 << 11, end), None, "no HW_LoadTimingInt");
    assert_eq!(r.half().tdma.n_loads, 0, "nothing loaded");
    let frames = (r.now - t0) / (FRAME * QB);
    let fc = u64::from(r.rd(FC));
    assert!(
        (fc - fc0).abs_diff(frames) <= 1,
        "the frame count ran on ({fc0} to {fc} over {frames} frames), not loaded 500 frames on"
    );
    // scheduled: the event comes first, then RET is written; the load still lands SETR + 1 edges after the event
    let mut r = Rig::new();
    r.init_frame(1_000);
    arm(&mut r, 50);
    r.ack(4, 0x0E00);
    let _ = r.run_until_pending(4, 1 << 10, u64::MAX / 2).unwrap();
    r.wr(ctsi::RETHR, 0x1000);
    r.wr(ctsi::RETLR, 0);
    assert!(
        r.run_until_pending(4, 1 << 11, u64::MAX / 2).is_some(),
        "HW_LoadTimingInt"
    );
    assert_eq!(r.half().tdma.n_loads, 1, "the scheduled load landed");
}

/// HLE mode's sleep clock runs free: with no DSP half there is no restart, and after an arrival SCC runs on past RET.
#[test]
fn hle_mode_s_sleep_clock_runs_free() {
    let mut r = Rig::with(32_768, false);
    let mut fx = ngfxe_emu_core::Effects::new(ngfxe_emu_core::FaultPolicy::Zero);
    let _ = r.ctsi.dsp_write_ret(0, &mut fx, 5);
    while r.ctsi.n_regev == 0 {
        r.tick(r.ctsi.tick_due());
    }
    for _ in 0..3 {
        r.tick(r.ctsi.tick_due());
    }
    assert_eq!(r.ctsi.scc, 8, "RET 5, then three edges on: a free-running counter");
    assert!(r.ctsi.dsp_half().is_none());
}

/// LLE mode's sleep clock, projected (`scc_peek`, the debugger's and the peek's) and counted (the sync at a tick),
/// agrees over RETs small, large and equal to SCC, written before and after arrivals at seeded times: the restart's
/// closed form against its edge-by-edge count. The arrivals are `RET + 1` edges apart.
#[test]
fn the_sleep_clock_s_projection_is_its_count() {
    let mut r = Rig::new();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = move |m: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    };
    for _ in 0..400 {
        if rnd(3) == 0 {
            let scc = u32::from(r.rd(ctsi::SCCHR)) << 4 | u32::from(r.rd(ctsi::SCCLR));
            let ret = match rnd(4) {
                0 => scc,
                1 => scc + 1 + rnd(8) as u32,
                2 => rnd(12) as u32,
                _ => rnd(40) as u32,
            };
            r.wr(ctsi::RETHR, (ret >> 4) as u16);
            r.wr(ctsi::RETLR, (ret & 0xF) as u16);
        }
        let t = r.now + 1 + rnd(30_000);
        let projected = r.ctsi.scc_peek(t);
        r.tick(t);
        assert_eq!(r.ctsi.scc, projected, "at {t}");
    }
    // the spacing, measured on a steady RET
    let mut r = Rig::new();
    r.wr(ctsi::RETHR, 0);
    r.wr(ctsi::RETLR, 6);
    let mut at = Vec::new();
    while at.len() < 4 {
        let regev = r.ctsi.n_regev;
        r.tick(r.ctsi.tick_due());
        if r.ctsi.n_regev != regev {
            at.push(r.ctsi.n_input_edges);
        }
    }
    assert!(
        at.windows(2).all(|w| w[1] - w[0] == 7),
        "RET 6: every 7th edge ({at:?})"
    );
}

/// A snapshot of the DSP half mid-frame, compares and a load armed, continues exactly: the same raises at the same
/// ticks as the run that was not interrupted.
#[test]
fn a_snapshot_continues_exactly() {
    let program = |r: &mut Rig| {
        r.init_frame(1_000);
        r.wr(tdma::gpftcitr(2), 321);
        r.wr(FTCITR, 4_321);
        r.wr(tdma::GIOONTRB, 100);
        r.wr(tdma::GIOOFFTRB, 4_000);
        // the firmware's order: SETR, RET, then the three (a RET write after them would disarm the load)
        r.wr(SETR, 3);
        r.wr(ctsi::RETHR, 0);
        r.wr(ctsi::RETLR, 7);
        r.wr(SFTCCR, 5);
        r.wr(FTCCR, 44);
        r.wr(FCCR, 3);
    };
    let mut a = Rig::new();
    program(&mut a);
    a.run_to(3 * FRAME * QB / 2);
    let mut b = Rig::new();
    program(&mut b);
    b.run_to(3 * FRAME * QB / 2);
    let upp = save(ctsi::SECTION.name, &mut b.ctsi).unwrap();
    let half = save(dsp::SECTION.name, b.ctsi.dsp_half_mut().unwrap()).unwrap();
    let mut c = Rig::new();
    load(ctsi::SECTION.name, &mut c.ctsi, &upp).unwrap();
    load(dsp::SECTION.name, c.ctsi.dsp_half_mut().unwrap(), &half).unwrap();
    c.now = b.now;
    let mut log = [Vec::new(), Vec::new()];
    for (k, r) in [&mut a, &mut c].into_iter().enumerate() {
        for _ in 0..200 {
            let t = r.ctsi.tick_due();
            r.tick(t);
            log[k].push((t, r.ctsi.pending, r.ctsi.scc, r.half().tdma.lines));
        }
    }
    assert_eq!(log[0], log[1], "the restored half continues as the uninterrupted one");
    assert!(a.half().tdma.n_loads >= 1, "the load happened in the run");
}

/// The timing engine keeps its due from one match to the next. `r`'s, the engine's and the block's, once they are found
/// to be what every compare gives: a copy of the block whose engine has forgotten its due looks for it.
fn due(r: &Rig) -> u64 {
    let h = r.half();
    let kept = h.tdma.due(&h.latch);
    let mut c = r.ctsi.clone();
    let h = c.dsp_half_mut().unwrap();
    assert_eq!(kept, h.tdma.due(&h.latch), "the engine's due at tick {}", r.now);
    assert_eq!(r.ctsi.tick_due(), c.tick_due(), "the block's due at tick {}", r.now);
    kept
}

/// A snapshot loaded into a block that ran on: its own due, kept for other compares and another position, is gone, and
/// the snapshot's compare fires at its tick.
#[test]
fn a_loaded_snapshot_brings_its_own_due() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.wr(tdma::gpftcitr(2), 321);
    r.run_to((base + 50) * QB);
    let then = r.now;
    let want = (base + 321) * QB;
    assert_eq!(due(&r), want);
    let upp = save(ctsi::SECTION.name, &mut r.ctsi).unwrap();
    let half = save(dsp::SECTION.name, r.ctsi.dsp_half_mut().unwrap()).unwrap();
    // on past the match, another compare armed, its due kept
    r.run_to((base + 400) * QB);
    r.wr(tdma::gpftcitr(2), 0xFFFF);
    r.wr(tdma::gpftcitr(5), 450);
    assert_eq!(due(&r), (base + 450) * QB);
    // back, and into a block whose engine never started
    let mut fresh = Rig::new();
    for r in [&mut r, &mut fresh] {
        load(ctsi::SECTION.name, &mut r.ctsi, &upp).unwrap();
        load(dsp::SECTION.name, r.ctsi.dsp_half_mut().unwrap(), &half).unwrap();
        r.now = then;
        assert_eq!(due(r), want, "the snapshot's compare");
        assert_eq!(r.run_until_pending(6, 1 << 2, want + 10), Some(want));
        assert_eq!(due(r), want + FRAME * QB, "and a frame later");
        assert_eq!(r.ctsi.pending[6], 1 << 2, "nothing of the run left behind");
    }
}

/// A reset leaves nothing due, whatever was kept, and the engine starts again from the reset's tick.
#[test]
fn a_reset_leaves_nothing_due() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    r.wr(tdma::gpftcitr(2), 321);
    let at = 7 * FRAME * QB + 5;
    r.run_to(at);
    assert_ne!(due(&r), u64::MAX);
    r.ctsi.reset_at(at);
    assert_eq!(due(&r), u64::MAX, "not started");
    r.init_frame(at + 1_000);
    assert_eq!(due(&r), u64::MAX, "nothing armed");
    r.wr(tdma::gpftcitr(7), 60);
    let want = at + (edge_of(1_000) + 60) * QB;
    assert_eq!(due(&r), want);
    assert_eq!(r.run_until_pending(6, 1 << 7, want + 10), Some(want));
}

/// The due follows a counter written, the frame's limit moved, the quarter bit and the machine's clock changed.
#[test]
fn the_due_follows_a_jump_of_the_counters_and_of_the_clocks() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.wr(tdma::gpftcitr(1), 100);
    r.wr(FC2ITR, 3);
    assert_eq!(due(&r), (base + 100) * QB);
    // FTC at 90, at quarter bit 10: ten more; past the compare: the next frame's; above the limit: on to
    // 0xFFFF, where the disarmed compares stand
    let t = (base + 10) * QB;
    r.now = t;
    r.wr(FTC, 90);
    assert_eq!(due(&r), t + 10 * QB);
    r.wr(FTC, 101);
    assert_eq!(due(&r), t + (FRAME - 1) * QB);
    r.wr(FTC, 0xFFF0);
    assert_eq!(due(&r), t + 15 * QB);
    // the compare out of the frame: the frame counter's is next, its count written too
    r.wr(FTC, 0);
    r.wr(FTCLR, 49);
    assert_eq!(due(&r), t + 3 * 50 * QB);
    r.wr(FC, 2);
    assert_eq!(due(&r), t + 50 * QB);
    r.wr(FTCLR, (FRAME - 1) as u16);
    assert_eq!(due(&r), t + 100 * QB);
    // half the quarter bit, then twice the machine's clock: the edges left take their new time from here
    r.wr(tdma::PSFTCWCR, 5);
    assert_eq!(due(&r), t + 100 * QB / 2);
    r.ctsi.set_clock(2 * MACHINE_HZ, 32_768).unwrap();
    assert_eq!(due(&r), t + 100 * QB);
    assert_eq!(r.run_until_pending(6, 1 << 1, t + 200 * QB), Some(t + 100 * QB));
}

/// Time passed over at once, with no device phase between: the matches in it are taken in one sync, and the due is the
/// next one after it.
#[test]
fn the_due_after_a_stretch_passed_over() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.wr(tdma::gpftcitr(1), 100);
    r.wr(tdma::gpftcitr(3), 4_000);
    for (frames, quarter, next) in [
        (0, 50, 100),
        (12, 2_000, 4_000),
        (13, 4_999, FRAME + 100),
        (90, 100, 4_000),
    ] {
        r.tick((base + frames * FRAME + quarter) * QB + 7);
        assert_eq!(due(&r), (base + frames * FRAME + next) * QB, "after {frames} frames");
    }
    assert_eq!(r.half().tdma.hits[1], 91, "GPFTCITR1 matched once a frame");
}

/// A deep sleep: only device phases, at the block's dues, while the engine counts on. The due is right at each of them,
/// through the captures, the load that moves the counters at the sleep's end, and the match after it.
#[test]
fn the_due_through_a_sleep_with_the_timer_going_on() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    r.wr(FCITR, 5);
    r.wr(FTCITR, 1_234);
    // a load that throws FTC and FC far off: to frame 40, 1,700 quarter bits before the next compare
    r.wr(tdma::gpftcitr(6), 3_000);
    r.wr(SETR, 200);
    r.wr(ctsi::RETHR, 1_000 >> 4);
    r.wr(ctsi::RETLR, 1_000 & 0xF);
    r.wr(SFTCCR, 6);
    r.wr(FTCCR, 1_301);
    r.wr(FCCR, 40);
    let (mut phases, mut before) = (0, 0);
    while r.half().tdma.n_loads == 0 {
        before = due(&r);
        r.tick(r.ctsi.tick_due());
        phases += 1;
        assert!(phases < 10_000, "no load");
    }
    let h = r.half();
    assert_eq!(
        (h.tdma.n_sleep, h.tdma.n_captures),
        (1, 1),
        "the sleep's end and its capture"
    );
    assert_eq!((h.tdma.fc, h.tdma.ftc), (40, 1_300), "where the load put it");
    let after = due(&r);
    assert_eq!(after, r.now + 1_700 * QB);
    assert_ne!(after, before);
    r.ack(6, 1 << 6);
    assert_eq!(r.run_until_pending(6, 1 << 6, after + 10), Some(after));
    due(&r);
}

/// The ticks foretold quiet ([`Ctsi::quiet_ticks`]) are the block's own dues one after the other and move no line; the
/// first one not foretold is the due after them.
#[test]
fn the_ticks_foretold_quiet_are_the_dues() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    r.wr(tdma::gpftcitr(1), 100);
    r.wr(tdma::GIOONTRA, 2_000);
    r.wr(tdma::GIOOFFTRA, 4_990);
    r.wr(ctsi::RETHR, 0);
    r.wr(ctsi::RETLR, 13);
    let outputs = |r: &Rig| (r.ctsi.pending, r.half().tdma.lines, r.half().tdma.pulses);
    let (mut quiet, mut moved) = (0, 0);
    while r.now < 20 * FRAME * QB {
        let mut out = [0; 8];
        let from = r.ctsi.tick_due();
        let (n, until) = r.ctsi.quiet_ticks(from, u64::MAX, 0, u64::MAX, &mut out);
        let before = outputs(&r);
        for &t in &out[..n] {
            assert_eq!(r.ctsi.tick_due(), t);
            r.tick(t);
            assert_eq!(outputs(&r), before, "tick {t} was foretold quiet");
            quiet += 1;
        }
        assert_eq!(r.ctsi.tick_due(), until);
        r.tick(until);
        moved += u32::from(outputs(&r) != before);
        // what pends is acknowledged, so that the next raise shows
        for g in [2, 4, 6] {
            let bits = r.ctsi.pending[g as usize];
            r.ack(g, bits);
        }
    }
    assert!(quiet > 100 && moved > 60, "{quiet} {moved}");
}

/// An idle tick changes nothing (the audit's rule 2): a device phase before the block's next due leaves the DSP half's
/// section as it was. A read still projects FTC at its tick, and the compare still fires at its due.
#[test]
fn an_idle_tick_changes_nothing() {
    let mut r = Rig::new();
    r.init_frame(1_000);
    let base = edge_of(1_000);
    r.wr(tdma::gpftcitr(1), 100);
    let due = r.ctsi.tick_due();
    let before = save(dsp::SECTION.name, r.ctsi.dsp_half_mut().unwrap()).unwrap();
    for t in [1_100, 1_300, 1_500] {
        assert!(t < due, "tick {t} is before the block's due {due}");
        r.tick(t);
    }
    let after = save(dsp::SECTION.name, r.ctsi.dsp_half_mut().unwrap()).unwrap();
    assert_eq!(before, after, "idle ticks leave the DSP half's section as it was");
    r.now = (base + 60) * QB + 1;
    assert_eq!(u64::from(r.rd(FTC)), 60, "a read projects FTC at its tick");
    let fired = r.run_until_pending(6, 1 << 1, (base + 200) * QB);
    assert_eq!(fired, Some((base + 100) * QB), "GPFTCITR1 fires at FTC = 100");
}

// the sleep clock's meter: the registers and the values of the modem software that uses it (`ctsi::meter`)
const SCFMR: u32 = 0x122;
const SCFMTR: u32 = 0x124;
const MCUCCSR2: u32 = 0x034;
const MCUCCCR2: u32 = 0x036;
const METER_CLOCK: u16 = 0x0200;
/// Source `0x410`: group 3 bit 8.
const METER: (usize, u16) = (3, 1 << 8);

/// The self-test's measurement, started at any phase of the sleep clock: the result is one period in system clocks
/// (395 to 398 pass), the source is raised at the second edge, and the register reads 0 until then. The meter stops
/// there: no second interrupt comes. On a sleep clock 1% fast the result is outside the window (the negative control).
#[test]
fn the_sleep_clock_s_meter_counts_one_period() {
    let period = MACHINE_HZ / 32_768;
    for (hz, pass) in [(32_768, true), (33_100, false)] {
        for phase in [0, 1, 399, 792, 793] {
            let mut r = Rig::with(hz, true);
            r.run_to(10 * period + phase);
            r.mcu_wr(SCFMTR, 2);
            r.mcu_wr(MCUCCSR2, METER_CLOCK);
            assert_eq!(r.rd(SCFMR), 0, "it runs");
            let from = r.now;
            let at = r
                .run_until_pending(METER.0, METER.1, from + 10 * period)
                .expect("the meter's interrupt");
            assert!(
                at - from > period - 8 && at - from <= 2 * period + 2,
                "{} ticks",
                at - from
            );
            let n = r.rd(SCFMR);
            assert_eq!((395..=398).contains(&n), pass, "{hz} Hz, phase {phase}: {n}");
            // the handler's acknowledgement and its stop
            r.mcu_wr(
                dsp::ROWS
                    .iter()
                    .find(|x| x.name == "CTSIIIDR4")
                    .map(|x| u32::from(x.off))
                    .unwrap(),
                METER.1,
            );
            r.mcu_wr(MCUCCCR2, METER_CLOCK);
            assert_eq!(r.run_until_pending(METER.0, METER.1, at + 10 * period), None);
            assert_eq!(r.rd(SCFMR), n, "the result stays");
        }
    }
}

/// The meter runs by its clock and its count alone: the other bits of the register other builds write start nothing, a
/// count without the clock nothing, the clock without a count nothing, and the clock turned off stops a measurement.
#[test]
fn the_sleep_clock_s_meter_stops_with_its_clock() {
    let writes: [&[(u32, u16)]; 4] = [
        &[(SCFMTR, 2), (MCUCCSR2, 0x1100)],
        &[(SCFMTR, 2)],
        &[(MCUCCSR2, METER_CLOCK)],
        &[(SCFMTR, 2), (MCUCCSR2, METER_CLOCK), (MCUCCCR2, METER_CLOCK)],
    ];
    for w in writes {
        let mut r = Rig::new();
        r.run_to(5_000);
        for &(off, v) in w {
            r.mcu_wr(off, v);
        }
        assert_eq!(r.run_until_pending(METER.0, METER.1, 200_000), None, "{w:x?}");
        assert_eq!(r.rd(SCFMR), 0, "{w:x?}");
    }
}

/// A measurement saved while it runs ends as the uninterrupted one, and the phases predicted quiet stop before its end.
#[test]
fn the_sleep_clock_s_meter_is_saved_and_never_skipped() {
    let mut a = Rig::new();
    a.init_frame(1_000);
    a.mcu_wr(SCFMTR, 2);
    a.mcu_wr(MCUCCSR2, METER_CLOCK);
    let upp = save(ctsi::SECTION.name, &mut a.ctsi).unwrap();
    let half = save(dsp::SECTION.name, a.ctsi.dsp_half_mut().unwrap()).unwrap();
    let mut b = Rig::new();
    load(ctsi::SECTION.name, &mut b.ctsi, &upp).unwrap();
    load(dsp::SECTION.name, b.ctsi.dsp_half_mut().unwrap(), &half).unwrap();
    b.now = a.now;
    let mut dues = [0u64; 64];
    let (n, next) = a.ctsi.quiet_ticks(a.ctsi.tick_due(), u64::MAX, 0, u64::MAX, &mut dues);
    let (x, y) = (
        a.run_until_pending(METER.0, METER.1, 100_000).unwrap(),
        b.run_until_pending(METER.0, METER.1, 100_000).unwrap(),
    );
    assert_eq!((x, a.rd(SCFMR)), (y, b.rd(SCFMR)));
    assert!(
        dues[..n].iter().all(|&t| t < x) && next <= x,
        "{:?} {next} {x}",
        &dues[..n]
    );
}
