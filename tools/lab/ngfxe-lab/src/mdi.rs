// SPDX-License-Identifier: MPL-2.0

//! **The MDI's interrupts, `DSP_DMIfCtrlR1` and the second API RAM window in the LLE runs**, an **experiment** run by
//! hand: `cargo run --profile gate -p ngfxe-lab -- mdi [FILTER]`.
//!
//! The machine is `lle_machine`'s (`--dsp lle --net off --wdt-permissive`, the MCU's unmodified boot, the rings' gate's
//! reading (a)), past the device sync: the MCU takes the DSP's records and the DSP the MCU's. The variants, each on
//! every tested LLE build (the lab's `NGFXE_LAB_BUILDS`, a comma list, names others; a filter picks a variant or a
//! build: `ngfxe-lab mdi noirq`):
//!
//! - **rule** — the machine as it is, `MdiIrq`'s rule \[S\] raising the MCU's `0x405` after a run of the DSP that
//!   posted and `0x406` after one that took; the MDI transcript (the records, the DSP's writes of the CTSI's and
//!   DSPMIF's registers, the raises) and the DR4T trace (every MMIO access and MCU memory write, the master column)
//!   to the budget (`NGFXE_MDI_BUDGET`, 30 M steps; family A's run stops sooner). It prints: the records each
//!   way; the raises; what the DSP writes around each post and each take (`CTSIIIDR5`: bit 1 `0x427`, bit 0 `0x428`);
//!   what the MCU writes to the CTSI's interrupt registers after each raise (its acknowledgement); both masters'
//!   accesses to DSPMIF (`DSP_DMIfCtrlR1..R3`); any write to the second API RAM window (`0x05100000`, 4 KiB) and the
//!   window's store at the end; the images' literal words in the two windows (a static count); the DSP's writes of
//!   STI's `STIDOAR` and `STIDODR` in bursts (their steps, the addresses it writes, the data words
//!   counted, never shown) with the MDI's records around each burst;
//! - **noirq** — the same machine with `MdiIrq` raising nothing (its counts kept): whether the MCU still takes the
//!   DSP's registration, and where the run ends (to 145 M steps, past the DevSync timer).
//!
//! What it prints are counts, steps, addresses, register names and values the firmware writes to registers; no
//! record's payload, no firmware byte.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_emu_core::MasterId;
use ngfxe_emu_instruments::trace as dr4t;
use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::dspmif;
use ngfxe_ip_upp::sti::{STI_BASE, STIDOAR, STIDODR};
use ngfxe_mdi as mdi;
use ngfxe_mdi::mdit::{self, Header, Mode};
use ngfxe_mdi::transcript::{Dir, Item, Record, Transcript};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::dsp_trace::machine;
use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::rig::{self, runner, upp};

/// The rule variant's budget: past the device sync, the power-on dialogue and the first L1 exchanges.
const BUDGET: u64 = 30_000_000;
/// The noirq variant's budget: past the DevSync timer's reset `0x18` (135.6–141.0 M steps).
const NOIRQ_BUDGET: u64 = 145_000_000;
/// Steps between checkpoints.
const CHUNK: u64 = 1_000_000;
/// The CTSI's base and its interrupt registers the experiment names (MCU bytes; `ngfxe_ip_upp::ctsi::dsp`'s table).
const CTSI: u32 = 0x0601_0000;
/// `CTSIIIDR1`..`7`'s offsets.
const IIDR: [(u32, &str); 7] = [
    (0x0B8, "CTSIIIDR1"),
    (0x0BA, "CTSIIIDR2"),
    (0x100, "CTSIIIDR3"),
    (0x102, "CTSIIIDR4"),
    (0x104, "CTSIIIDR5"),
    (0x106, "CTSIIIDR6"),
    (0x108, "CTSIIIDR7"),
];
/// `CTSIIIDR5` (MCU byte).
const IIDR5: u32 = CTSI + 0x104;
/// The second API RAM window (`ngfxe-parts`' `UPP8M_API_RAM[1]`) and the first.
const W51: (u32, u32) = (0x0510_0000, 0x1000);
const W50: (u32, u32) = (0x0500_0000, 0x800);
/// The CTSI writes listed after each of the first raises, and how far after.
const AFTER_RAISES: usize = 4;
const AFTER_STEPS: u64 = 3_000;
/// How far after a post or a take the DSP's own `CTSIIIDR5` write is looked for.
const ACK_WITHIN: u64 = 2_000;
/// The steps after a post's run in which every DSP port write is listed.
const POST_WINDOW: u64 = 40;
/// v27's crash record in the API RAM: DSP data words `0x6348`, `0x6349`, MCU bytes `+0x690..+0x693`.
const CRASH_RECORD: std::ops::Range<usize> = 0x690..0x694;
/// The DSP's STI writes less than this many steps apart are one burst.
const STI_GAP: u64 = 10_000;

/// The name of an MCU byte the experiment reads about.
fn name_of(addr: u32) -> String {
    if let Some((_, n)) = IIDR.iter().find(|(o, _)| CTSI + o == addr) {
        return (*n).to_owned();
    }
    // the CTSI's DSP masks: `CTSIDSPIMSRn` at `0x052 + 4(n - 1)`, `CTSIDSPIMCRn` two bytes on (`ctsi::dsp`'s table)
    let o = addr.wrapping_sub(CTSI);
    if (0x052..0x06E).contains(&o) {
        let (k, r) = ((o - 0x052) / 4 + 1, (o - 0x052) % 4);
        return format!("CTSIDSPIM{}R{k}", if r == 0 { "S" } else { "C" });
    }
    match addr.wrapping_sub(dspmif::BASE) {
        dspmif::UPPID => return "DSP_UPPIdR".to_owned(),
        dspmif::CTRL1 => return "DSP_DMIfCtrlR1".to_owned(),
        dspmif::CTRL2 => return "DSP_DMIfCtrlR2".to_owned(),
        dspmif::CTRL3 => return "DSP_DMIfCtrlR3".to_owned(),
        _ => {}
    }
    format!("0x{addr:08X}")
}

/// A value histogram's text.
fn hist(h: &BTreeMap<u32, u64>) -> String {
    let mut s = String::new();
    for (v, n) in h {
        let _ = write!(s, " 0x{v:04X}x{n}");
    }
    if s.is_empty() { " -".to_owned() } else { s }
}

/// What the DR4T records of the run showed.
#[derive(Default)]
struct Mmio {
    /// The MCU's writes to the CTSI's interrupt registers: (step, register, value).
    mcu_iidr: Vec<(u64, u32, u32)>,
    /// Both masters' DSPMIF accesses: (master, write, register) → value histogram.
    dspmif: BTreeMap<(u8, bool, u32), BTreeMap<u32, u64>>,
    /// Writes to the second API RAM window, by master.
    w51_writes: BTreeMap<u8, u64>,
    /// The first few of them: (step, master, pc, address, value, size).
    w51_first: Vec<(u64, u8, u32, u32, u32, u8)>,
    /// MMIO records of the second window (it is RAM; none expected).
    w51_mmio: u64,
    /// The DSP's port writes: (step, MCU byte of the register, value, the DSP's pc), in order.
    dsp_writes: Vec<(u64, u32, u32, u32)>,
    /// Records read.
    records: u64,
}

impl Mmio {
    fn take(&mut self, r: &ngfxe_emu_core::TraceRec) {
        self.records += 1;
        let in_w51 = r.addr.wrapping_sub(W51.0) < W51.1;
        if in_w51 {
            if r.is_write {
                *self.w51_writes.entry(r.master.0).or_default() += 1;
                if self.w51_first.len() < 8 {
                    self.w51_first.push((r.ts, r.master.0, r.pc, r.addr, r.value, r.size));
                }
            }
            if r.tag == ngfxe_emu_core::trace::tag::MMIO {
                self.w51_mmio += 1;
            }
        }
        if r.tag != ngfxe_emu_core::trace::tag::MMIO {
            return;
        }
        if r.master == MasterId::MCU && r.is_write && IIDR.iter().any(|(o, _)| CTSI + o == r.addr) {
            self.mcu_iidr.push((r.ts, r.addr, r.value));
        }
        if r.master == ngfxe_node_upp::masters::DSP && r.is_write {
            self.dsp_writes.push((r.ts, r.addr, r.value, r.pc));
        }
        if r.addr.wrapping_sub(dspmif::BASE) < dspmif::SPAN {
            *self
                .dspmif
                .entry((r.master.0, r.is_write, r.addr))
                .or_default()
                .entry(r.value)
                .or_default() += 1;
        }
    }
}

/// Runs `a` to `to` or its stop in chunks, the transcript and the DR4T records drained on the way.
fn run(a: &mut Assembled, r: &mut BasicRunner, to: u64, mmio: &mut Mmio) -> (RunStop, Vec<u8>) {
    let mut t = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut header = true;
    let mut at = 0;
    let stop = loop {
        at = (at + CHUNK).min(to);
        let s = a.machine.run(r, at);
        let n = upp(a);
        let _ = n.drain_mdi_transcript(|b| t.extend_from_slice(b));
        n.drain_trace(|b| pending.extend_from_slice(b));
        let mut from = 0;
        if header && pending.len() >= dr4t::RECORD_BYTES {
            from = dr4t::RECORD_BYTES;
            header = false;
        }
        let whole = (pending.len() - from) / dr4t::RECORD_BYTES_V2 * dr4t::RECORD_BYTES_V2;
        for c in pending[from..from + whole].chunks(dr4t::RECORD_BYTES_V2) {
            if let Some(rec) = dr4t::decode_v2(c) {
                mmio.take(&rec);
            }
        }
        pending.drain(..from + whole);
        if !matches!(s, RunStop::Reached) || at >= to {
            break s;
        }
    };
    (stop, t)
}

/// The machine for a variant, recording the transcript (and DR4T when `traced`).
fn prepared(image: &[u8], traced: bool) -> Result<Box<Assembled>, Failed> {
    let mut a = machine(image).map_err(fail)?;
    let n = upp(&mut a);
    n.record_mdi_transcript(&Header {
        mode: Mode::Lle,
        firmware: 0,
    });
    if traced {
        n.open_trace(&dr4t::Header::v2(1, 2));
    }
    Ok(a)
}

/// The reset the landmark set intercepted, if any.
fn reset_of(r: &BasicRunner) -> Option<String> {
    r.lines
        .iter()
        .map(|l| l.text.as_str())
        .find(|t| t.starts_with("RESET"))
        .map(str::to_owned)
}

/// The records' headers each way: (count, the first few as resource/id).
fn records(t: &Transcript, dir: Dir) -> (usize, String) {
    let rs: Vec<_> = t.records().filter(|x| x.dir == dir).collect();
    let mut s = String::new();
    for x in rs.iter().take(12) {
        let e = x.as_entry();
        let _ = write!(s, " {:02X}/{:02X}@{}", e.resource(), e.msg_id(), x.at);
    }
    (rs.len(), s)
}

/// The rule variant.
fn rule(build: &str, image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let mut a = prepared(image, true)?;
    let mut r = runner();
    let mut mmio = Mmio::default();
    let (stop, bytes) = run(&mut a, &mut r, knob::budget("NGFXE_MDI_BUDGET", BUDGET), &mut mmio);
    let steps = upp(&mut a).fab().ctx().steps;
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let (posts, post_list) = records(&t, Dir::D2m);
    let (takes, take_list) = records(&t, Dir::M2d);
    eprintln!(
        "{build} rule: to step {steps} ({stop:?}); DR4T {} record(s)",
        mmio.records
    );
    eprintln!("{build} rule: d2m {posts} record(s):{post_list} ...");
    eprintln!("{build} rule: m2d {takes} record(s):{take_list} ...");
    // the raises, and the DSP's own writes around each post and take
    let mut raises: BTreeMap<u16, Vec<u64>> = BTreeMap::new();
    let mut dsp_writes: BTreeMap<u32, BTreeMap<u32, u64>> = BTreeMap::new();
    let mut by_at: BTreeMap<u64, Vec<(u32, u16)>> = BTreeMap::new();
    for it in &t.items {
        match it {
            Item::Irq { at, net } => raises.entry(*net).or_default().push(*at),
            Item::RegWrite { at, addr, value } => {
                *dsp_writes
                    .entry(*addr)
                    .or_default()
                    .entry(u32::from(*value))
                    .or_default() += 1;
                by_at.entry(*at).or_default().push((*addr, *value));
            }
            _ => {}
        }
    }
    // for each record of `dir`, the steps to the DSP's next CTSIIIDR5 write with `bit` set (within ACK_WITHIN)
    let acks = |dir: Dir, bit: u16| {
        let mut d = Vec::new();
        for x in t.records().filter(|x| x.dir == dir) {
            let next = by_at
                .range(x.at..x.at + ACK_WITHIN)
                .find(|(_, w)| w.iter().any(|&(a, v)| a == IIDR5 && v & bit != 0))
                .map(|(at, _)| at - x.at);
            d.push(next);
        }
        let n = d.iter().filter(|x| x.is_some()).count();
        let (lo, hi) = d
            .iter()
            .flatten()
            .fold((u64::MAX, 0), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        (n, if n == 0 { (0, 0) } else { (lo, hi) })
    };
    eprintln!(
        "{build} rule: MdiIrq raised 0x405 x{} (first at {:?}), 0x406 x{} (first at {:?})",
        raises.get(&ngfxe_node_upp::wiring::MDI.d2m.0).map_or(0, Vec::len),
        raises.get(&ngfxe_node_upp::wiring::MDI.d2m.0).and_then(|v| v.first()),
        raises.get(&ngfxe_node_upp::wiring::MDI.m2d.0).map_or(0, Vec::len),
        raises.get(&ngfxe_node_upp::wiring::MDI.m2d.0).and_then(|v| v.first()),
    );
    let ((pn, (post_lo, post_hi)), (tn, (take_lo, take_hi))) = (acks(Dir::D2m, 0x2), acks(Dir::M2d, 0x1));
    eprintln!(
        "{build} rule: of the DSP's {posts} post(s), {pn} followed by its own CTSIIIDR5 bit-1 write (0x427) within \
         {ACK_WITHIN} steps ({post_lo}-{post_hi} steps after the post's run); of its {takes} take(s), {tn} by a bit-0 write \
         (0x428) ({take_lo}-{take_hi})",
    );
    for (addr, h) in &dsp_writes {
        if IIDR.iter().any(|(o, _)| CTSI + o == *addr) || addr.wrapping_sub(dspmif::BASE) < dspmif::SPAN {
            eprintln!("{build} rule: the DSP wrote {}:{}", name_of(*addr), hist(h));
        }
    }
    // every port write of the DSP's within POST_WINDOW steps of a post's or a take's run (DR4T: any block, not only the
    // ones the transcript logs), by register
    for (dir, what) in [(Dir::D2m, "post"), (Dir::M2d, "take")] {
        let mut around: BTreeMap<u32, BTreeMap<u32, u64>> = BTreeMap::new();
        for x in t.records().filter(|x| x.dir == dir) {
            let lo = mmio.dsp_writes.partition_point(|w| w.0 < x.at);
            for &(_, addr, v, _) in mmio.dsp_writes[lo..].iter().take_while(|w| w.0 < x.at + POST_WINDOW) {
                if addr.wrapping_sub(W50.0) >= W50.1 {
                    *around.entry(addr).or_default().entry(v).or_default() += 1;
                }
            }
        }
        for (addr, h) in &around {
            eprintln!(
                "{build} rule: within {POST_WINDOW} steps of a {what}'s run the DSP wrote {}:{}",
                name_of(*addr),
                hist(h)
            );
        }
    }
    // the MCU's acknowledgements after the first raises of each kind
    for (net, ats) in &raises {
        for &at in ats.iter().take(AFTER_RAISES) {
            let mut s = String::new();
            for (ts, addr, v) in mmio
                .mcu_iidr
                .iter()
                .filter(|(ts, _, _)| *ts >= at && *ts < at + AFTER_STEPS)
            {
                let _ = write!(s, " +{} {}<-0x{v:04X}", ts - at, name_of(*addr));
            }
            eprintln!(
                "{build} rule: raise 0x{net:03X} at {at}: the MCU's interrupt-register writes in the next {AFTER_STEPS} \
                 steps:{}",
                if s.is_empty() { " none".to_owned() } else { s }
            );
        }
    }
    let mut iidr_hist: BTreeMap<u32, BTreeMap<u32, u64>> = BTreeMap::new();
    for (_, addr, v) in &mmio.mcu_iidr {
        *iidr_hist.entry(*addr).or_default().entry(*v).or_default() += 1;
    }
    for (addr, h) in &iidr_hist {
        eprintln!("{build} rule: the MCU wrote {}:{}", name_of(*addr), hist(h));
    }
    for ((m, w, addr), h) in &mmio.dspmif {
        eprintln!(
            "{build} rule: DSPMIF, {} {} {}:{}",
            ngfxe_node_upp::masters::name(MasterId(*m)),
            if *w { "wrote" } else { "read" },
            name_of(*addr),
            hist(h)
        );
    }
    // DSPMIF's own account
    let n = upp(&mut a);
    let d = n.fab().devs().dspmif();
    if let Some(l) = d.lle.as_deref() {
        eprintln!(
            "{build} rule: DSPMIF's account -- starts {} (releases {}, while running {}), R1 now 0x{:04X}, other MCU R1 \
             values {}; the DSP's reads {:?} and writes {:?} by slot, its R2 hand-overs to the DSP {} and to the MCU {}",
            d.n_starts,
            l.releases,
            l.starts_running,
            d.reg[(dspmif::CTRL1 >> 1) as usize],
            l.r1_other,
            l.n_rd,
            l.n_wr,
            l.dsp_to_dsp,
            l.dsp_to_mcu
        );
    }
    // v27's crash record, words 0x6348/0x6349 of the API RAM (the DSP's other reading of that range)
    let api = n.fab().stores().bytes(n.fab().ids().mdi);
    eprintln!(
        "{build} rule: API RAM words 0x6348/0x6349 (v27's crash record) at the end: {}",
        if api.get(CRASH_RECORD).is_some_and(|b| b.iter().all(|x| *x == 0)) {
            "zero, never written"
        } else {
            "written"
        }
    );
    // the second API RAM window: writes seen, its store at the end, the images' literal words
    let w51 = n.fab().stores().bytes(n.fab().ids().w51);
    let nonzero = w51.iter().filter(|b| **b != 0).count();
    let words = |lo: u32, len: u32| {
        image
            .chunks_exact(4)
            .filter(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]]).wrapping_sub(lo) < len)
            .count()
    };
    eprintln!(
        "{build} rule: the second API RAM window 0x{:08X}+0x{:X}: writes by master {:?}, MMIO records {}, {nonzero} \
         non-zero byte(s) at the end; the image's aligned big-endian words inside it {}, inside the first window \
         (0x{:08X}+0x{:X}) {}",
        W51.0,
        W51.1,
        mmio.w51_writes,
        mmio.w51_mmio,
        words(W51.0, W51.1),
        W50.0,
        W50.1,
        words(W50.0, W50.1)
    );
    for (ts, m, pc, addr, v, size) in &mmio.w51_first {
        eprintln!(
            "{build} rule: a write to the second window at step {ts} by {} (pc 0x{pc:08X}): 0x{addr:08X}, {size} \
             byte(s), {} value; the first window's same offset 0x{:08X}",
            ngfxe_node_upp::masters::name(MasterId(*m)),
            if *v == 0 { "a zero" } else { "a non-zero" },
            W50.0 + (addr - W51.0),
        );
    }
    sti_bursts(build, &mmio, &t);
    c.ok("the DSP posted and took records", posts > 0 && takes > 0)
}

/// The DSP's STI writes in bursts (writes less than [`STI_GAP`] steps apart): each burst's steps, the addresses it
/// writes to `STIDOAR` (the messages' addresses, values the firmware writes to a register), its `STIDODR` writes
/// counted (the words never shown), the DSP's pc at each write, and the MDI's records just before and after it.
fn sti_bursts(build: &str, mmio: &Mmio, t: &Transcript) {
    let (oar, odr) = (STI_BASE + STIDOAR, STI_BASE + STIDODR);
    let mut bursts: Vec<Vec<(u64, u32, u32, u32)>> = Vec::new();
    for &w in mmio.dsp_writes.iter().filter(|w| w.1 == oar || w.1 == odr) {
        match bursts.last_mut() {
            Some(b) if b.last().is_some_and(|l| w.0 - l.0 < STI_GAP) => b.push(w),
            _ => bursts.push(vec![w]),
        }
    }
    let rec = |x: &Record| {
        let e = x.as_entry();
        format!("{} {:02X}/{:02X}@{}", x.dir.name(), e.resource(), e.msg_id(), x.at)
    };
    for b in &bursts {
        let (first, last) = (b[0].0, b[b.len() - 1].0);
        let addrs: Vec<String> = b
            .iter()
            .filter(|w| w.1 == oar)
            .map(|w| format!("0x{:04X}@{}", w.2, w.0))
            .collect();
        let words = b.iter().filter(|w| w.1 == odr).count();
        // the writing sites: the DSP's pc at each write, by register, in order
        let sites: Vec<String> = b
            .iter()
            .map(|w| format!("{}@0x{:06X}", if w.1 == oar { "A" } else { "D" }, w.3))
            .collect();
        let before: Vec<String> = {
            let v: Vec<_> = t.records().filter(|x| x.at <= first).collect();
            v[v.len().saturating_sub(3)..].iter().map(|x| rec(x)).collect()
        };
        let after: Vec<String> = t.records().filter(|x| x.at > last).take(2).map(rec).collect();
        eprintln!(
            "{build} rule: the DSP wrote STI from step {first} to {last}: STIDOAR {addrs:?}, STIDODR x{words}; the MDI's \
             records before {before:?}, after {after:?}; the sites (A address, D data) {sites:?}"
        );
    }
    if bursts.is_empty() {
        eprintln!("{build} rule: the DSP wrote no STI register");
    }
}

/// The noirq variant.
fn noirq(build: &str, image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let mut a = prepared(image, false)?;
    {
        let n = upp(&mut a);
        let l = n
            .fab_mut()
            .devs_mut()
            .lle_mut()
            .ok_or_else(|| fail("LLE mode's blocks"))?;
        l.irq.raise = false;
    }
    let mut r = runner();
    let mut mmio = Mmio::default();
    let (stop, bytes) = run(
        &mut a,
        &mut r,
        knob::budget("NGFXE_MDI_BUDGET", NOIRQ_BUDGET),
        &mut mmio,
    );
    let steps = upp(&mut a).fab().ctx().steps;
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let (posts, post_list) = records(&t, Dir::D2m);
    let (takes, take_list) = records(&t, Dir::M2d);
    let n = upp(&mut a);
    let ram = n.fab().stores().bytes(n.fab().ids().mdi);
    let cursor = |addr| mdi::rd16(ram, mdi::MACHINE_MASK, addr);
    let l = n.fab().devs().lle().ok_or_else(|| fail("LLE mode's blocks"))?;
    eprintln!(
        "{build} noirq: to step {steps} ({stop:?}){}; MdiIrq heard {} run(s), would have raised 0x405 x{} and \
         0x406 x{}; d2m {posts} record(s):{post_list}; m2d {takes} record(s):{take_list}; the cursors at the end: m2d \
         head {} tail {}, d2m head {} tail {}",
        reset_of(&r).map_or_else(String::new, |t| format!(": {t}")),
        l.irq.n_runs,
        l.irq.n_d2m,
        l.irq.n_m2d,
        cursor(mdi::M2D_HEAD),
        cursor(mdi::M2D_TAIL),
        cursor(mdi::D2M_HEAD),
        cursor(mdi::D2M_TAIL),
    );
    c.ok("the DSP posted its registration", posts > 0)
}

pub(crate) fn trials() -> Vec<Trial> {
    let mut trials = Vec::new();
    for build in crate::builds(rig::builds()) {
        for v in ["rule", "noirq"] {
            let name = format!("mdi {v} {build}");
            let b = build.clone();
            trials.push(trial::on_die(&name, &build, false, move |c| {
                let image = ngfxe_tests::read_image(&b)?;
                if v == "rule" {
                    rule(&b, &image, c)
                } else {
                    noirq(&b, &image, c)
                }
            }));
        }
    }
    trials
}
