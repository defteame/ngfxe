// SPDX-License-Identifier: MPL-2.0

//! The receive path on the tested LLE builds' dies, an **experiment** run by hand:
//! `cargo run --release -p ngfxe-lab -- receive [FILTER]`.
//!
//! The machine is the trials' rig's: `--dsp lle --net off --wdt-permissive`, the MCU's unmodified boot, the built-in
//! landmark set, agent 1 unheld — the rings' gate holds the DSP until the MCU's `CTSISSSR ← 1` ("the rings are ready"),
//! and the device sync follows. Past the device sync the DSP's L1 starts the power-on search or the band scan and waits
//! for receive samples; the machine's MFI now hands them over (`ngfxe_ip_upp::mfi::MfiRx`: a request to the Lead3's v2
//! every 16 samples of an RX window the CTSI opens, the samples the noise floor, `ngfxe_subsys_lead3::rx`). The
//! variants:
//!
//! - **model**: the machine as built;
//! - **skip**: `model`, with the soft-dual instruction on v2's discard path stepped over (the first interrupt of every
//!   window, and three after each gain change, take that path; the core decodes its `8Ch` head by the delta register's
//!   `L3-SD-FAMILY`): a DSP breakpoint on the handler's test of its discard count, where the trial runs the discard call
//!   in the core's place ([`Discard`]: the count spent and stored, the block's words taken, the FIR's buffers primed
//!   \[S\], the window's interrupt count set when the count is spent, the handler's exit). A stand-in for the
//!   soft-dual's decode, the trial's only, never the machine's; it is compared with `model`, where the core runs the
//!   discard path itself.
//!
//! Each run goes to the budget or the machine's stop. It prints the DSP's release and the rings' readiness (the gate's
//! steps), the DSP's pc at the checkpoints, the MFI's receive side and the air (windows, blocks, requests, words read,
//! overruns, underruns), the DSP's accesses to the MFI, SCU, CODER and `0x06011000` blocks by register (reads and
//! writes, never a value), the timing engine's RX strobes, each MDI record as the tap decoded it (the header's fields,
//! never the payload), the L1's answers — `NO_PSW_FOUND` per carrier searched, `ALL_RSSI_RESULTS` with how many
//! of its levels lie below −104 dBm (the levels are the DSP's measurements, reported as a count and a range) — the
//! m2d records the DSP has not taken, `PN_ALIVE` both ways, the watchdog's starvations, the DSP's stop and the reset
//! the phone took. The checks are the harness's own (the DSP released once, after the rings are ready, its first
//! `IDLE` reached); **what the runs reach is the experiment's finding: printed, not asserted**.
//!
//! `NGFXE_RX_BUDGET` (steps) narrows each run; the lab's `NGFXE_LAB_BUILDS` (a comma list) names the builds in place of
//! the tested LLE builds, and a filter picks a build or a variant (`ngfxe-lab receive skip`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_assembly::Assembled;
use ngfxe_emu_core::{Processor, RunExit};
use ngfxe_emu_machine::RunStop;
use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
use ngfxe_ip_upp::lle::Latches;
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_mdi::isi;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{l1, res};
use ngfxe_mdi::transcript::{Dir, Item, Transcript};
use ngfxe_mdi::{self as mdi, MACHINE_MASK};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{self, Keeping, Rig, between, reg_index, ti_num, upp};

/// The budget: 400 M steps, 15.4 s of phone time.
const BUDGET: u64 = 400_000_000;
/// Steps between the checkpoints.
const CHUNK: u64 = 10_000_000;
/// The bound for the band scan's levels at the noise floor, dBm.
const SCAN_BOUND_DBM: i8 = -104;
/// Records listed one by one; the rest are counted.
const LISTED: usize = 48;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Variant {
    Model,
    Skip,
}

impl Variant {
    const fn name(self) -> &'static str {
        match self {
            Variant::Model => "model",
            Variant::Skip => "skip",
        }
    }
}

/// The API RAM's cursors as the MCU reads them: m2d head and tail, d2m head and tail.
fn cursors(a: &mut Assembled) -> [u16; 4] {
    let f = upp(a).fab();
    let ram = f.stores().bytes(f.ids().mdi);
    [mdi::M2D_HEAD, mdi::M2D_TAIL, mdi::D2M_HEAD, mdi::D2M_TAIL].map(|at| mdi::rd16(ram, MACHINE_MASK, at))
}

/// The m2d records the DSP has not taken, from its tail to the MCU's head: each one's resource and message id.
fn untaken(a: &mut Assembled) -> Vec<String> {
    let f = upp(a).fab();
    let ram = f.stores().bytes(f.ids().mdi);
    let ring = &ngfxe_mdi::Ring::M2D;
    let (head, mut at) = (ring.head(ram, MACHINE_MASK), ring.tail(ram, MACHINE_MASK));
    let slots = ngfxe_mdi::SLOTS;
    let mut out = Vec::new();
    while at != head && out.len() < 64 {
        let mut h = [0u16; 5];
        ring.read_elems(ram, MACHINE_MASK, at, &mut h);
        let len = u32::from(h[2]);
        let (res, msg) = (h[1] as u8, h[4] as u8);
        out.push(format!("{res:02X}/{msg:02X}"));
        let elems = ((len + 7) >> 1).max(1) as u16;
        at = (at + elems) % slots;
    }
    out
}

fn record_line(out: &mut String, r: &ngfxe_mdi::transcript::Record) {
    let e = r.as_entry();
    let b = |i: usize| r.bytes.get(i).copied().unwrap_or(0);
    let _ = write!(
        out,
        "\n    @{} {} {:02X}->{:02X} res {:02X} msg {:02X} len {}",
        r.at,
        r.dir.name(),
        b(isi::OFF_SEND_DEV),
        b(isi::OFF_RECV_DEV),
        e.resource(),
        e.msg_id(),
        e.len_field(),
    );
}

/// What the L1 and the liveness probe got: the transcript's counts.
#[derive(Default, Debug)]
struct Answers {
    alive_m2d: u64,
    alive_d2m: u64,
    audio_taken: u64,
    no_psw: u64,
    first_no_psw: Option<u64>,
    scans: u64,
    first_scan: Option<u64>,
    levels: u64,
    below: u64,
    lo: Option<i8>,
    hi: Option<i8>,
}

/// What the transcript says: the records listed and counted, the wipes, the L1's answers, `PN_ALIVE` both ways.
fn describe(t: &Transcript, out: &mut String) -> Answers {
    let mut by: BTreeMap<(&str, u8, u8), u64> = BTreeMap::new();
    let mut listed = 0usize;
    let mut a = Answers::default();
    for i in &t.items {
        match i {
            Item::Record(r) => {
                let e = r.as_entry();
                *by.entry((r.dir.name(), e.resource(), e.msg_id())).or_default() += 1;
                if listed < LISTED {
                    record_line(out, r);
                    listed += 1;
                }
                match (r.dir, e.resource(), e.msg_id()) {
                    (Dir::M2d, res::PN_ALIVE, _) => a.alive_m2d += 1,
                    (Dir::D2m, res::PN_ALIVE, _) => a.alive_d2m += 1,
                    // the audio server's: the five records found untaken (`F3/00`, `F3/13`, `F3/01`, ...)
                    (Dir::M2d, res::DSP_AUDIO, _) => a.audio_taken += 1,
                    // layer 1's answers, on the MCU's resource as the HLE posts them (the scan in its `on_scan` layout)
                    (Dir::D2m, res::GSM_DSP_CS, l1::NO_PSW_FOUND) => {
                        a.no_psw += 1;
                        a.first_no_psw.get_or_insert(r.at);
                    }
                    (Dir::D2m, res::GSM_DSP_CS, l1::ALL_RSSI_RESULTS) => {
                        a.scans += 1;
                        a.first_scan.get_or_insert(r.at);
                        // four bytes a carrier after the id and two bytes; the level last; a record with no carrier
                        // reads 0x80 there (the HLE's layout)
                        let mut k = 12;
                        while k + 3 < r.bytes.len() {
                            let lev = r.bytes[k + 3] as i8;
                            if r.bytes[k + 3] != 0x80 {
                                a.levels += 1;
                                if lev < SCAN_BOUND_DBM {
                                    a.below += 1;
                                }
                                a.lo = Some(a.lo.map_or(lev, |x| x.min(lev)));
                                a.hi = Some(a.hi.map_or(lev, |x| x.max(lev)));
                            }
                            k += 4;
                        }
                    }
                    _ => {}
                }
            }
            Item::Wipe { dir, at } => {
                let _ = write!(out, "\n    @{at} wipe of {}", dir.name());
            }
            Item::Desync { dir, at, from, to } => {
                let _ = write!(out, "\n    @{at} desync of {} ({from} -> {to})", dir.name());
            }
            Item::RegWrite { .. } | Item::Irq { .. } => {}
        }
    }
    let total: u64 = by.values().sum();
    if total as usize > listed {
        let _ = write!(out, "\n    ... {} record(s) more", total as usize - listed);
    }
    let _ = write!(out, "\n  records by direction, resource/message:");
    for ((d, res, msg), n) in &by {
        let _ = write!(out, " {d} {res:02X}/{msg:02X} x{n};");
    }
    a
}

/// A latch block's registers the DSP reached: `NAME rR wW` for each (counts, never a value).
fn reached(l: &Latches) -> String {
    let mut s = String::new();
    for r in l.block.regs {
        if let Some(c) = l.counts(r.name)
            && c[1] + c[3] != 0
        {
            let _ = write!(s, " {} r{} w{};", r.name, c[1], c[3]);
        }
    }
    if s.is_empty() { " none".to_owned() } else { s }
}

// --- the look past the soft-dual ------------------------------------------------------------------------------------

/// v2's discard path as the die's own code lays it out (read at run time, private: never kept) — what the look past its
/// soft-dual instruction needs to perform the discard call in the core's place:
///
/// - the handler: `MOV *abs16(#K), AR2` (the discard count), `BCC L, *AR2- != #0` (the test, `site`), `MOV
///   *abs16(#M), AR3` (the mode); at `L` the count stored back and `CALL D`, the handler's common exit after it;
/// - the discard function `D`: the FIR's two eight-word circular buffers (`BSA01`, `BSA23`), 16 passes of two
///   `MFIRXSR` reads and a soft-dual packet (`MOV T0, *AR0+ || MOV T1, *AR3+`, the delta register's `L3-SD-MEM`,
///   found by its decode), then its tail, four bytes on \[D: the tail decodes from there on every build\] — when the
///   count is spent, the window's interrupt count set: 1 for an AGC pre-measure (mode bit 3), the burst's length word
///   for a burst (mode 2), the measurement's length word otherwise.
#[derive(Copy, Clone, Debug)]
struct Discard {
    /// The test (`BCC L, *AR2- != #0`): the look stops here.
    site: u32,
    /// The discard count's word (`K`).
    count: u32,
    /// The mode's word (`M`).
    mode: u32,
    /// The handler's common exit (after `CALL D`).
    exit: u32,
    /// The FIR's first circular buffer (`BSA01`).
    buf_i: u32,
    /// The FIR's second circular buffer (`BSA23`).
    buf_q: u32,
    /// The burst's length word.
    burst_len: u32,
    /// The measurement's length word.
    meas_len: u32,
    /// The window's interrupt count's word.
    ints: u32,
    /// The soft-dual packet's address.
    soft_dual: u32,
}

impl Discard {
    /// The discard path as `image`'s DSP code lays it out.
    fn from_die(image: &[u8]) -> Result<Discard, Failed> {
        let d = dsp_image(image).map_err(|e| fail(format!("{e}")))?;
        let program = Program::new(Flash::of(image).map_err(fail)?, &d.boot.sections);
        let modes = Modes {
            c54cm: false,
            arms: true,
            cpl: true,
        };
        let walk = |from: u32, n: usize| -> Result<Vec<(u32, String, u32)>, Failed> {
            let mut out = Vec::new();
            let mut at = from;
            for _ in 0..n {
                let code = program.code(at).ok_or_else(|| fail("the code is not mapped"))?;
                let insn = ngfxe_isa_c55x::decode(code);
                let len = u32::from(insn.len.max(1));
                out.push((at, format!("{}", Disasm::new(&insn, at, modes)), len));
                if insn.row().is_none() {
                    break;
                }
                at += len;
            }
            Ok(out)
        };
        let entry = d.vectors.get(2).ok_or_else(|| fail("no vector 2"))?.target;
        let h = walk(entry, 40)?;
        let find = |v: &[(u32, String, u32)], p: &dyn Fn(&str) -> bool| v.iter().find(|x| p(&x.1)).cloned();
        let count = find(&h, &|t| t.starts_with("MOV *abs16(#") && t.ends_with("), AR2"))
            .and_then(|x| between(&x.1, "#", ")"))
            .ok_or_else(|| fail("v2: no discard count"))?;
        let test = find(&h, &|t| t.starts_with("BCC ") && t.ends_with("*AR2- != #0"))
            .ok_or_else(|| fail("v2: no discard test"))?;
        let target = between(&test.1, "BCC ", ",").ok_or_else(|| fail("v2: the test's target"))?;
        let mode = find(&h, &|t| t.starts_with("MOV *abs16(#") && t.ends_with("), AR3"))
            .and_then(|x| between(&x.1, "#", ")"))
            .ok_or_else(|| fail("v2: no mode word"))?;
        let l = walk(target, 2)?;
        let call = l
            .get(1)
            .filter(|x| x.1.starts_with("CALL "))
            .ok_or_else(|| fail("v2: no discard call"))?;
        let dfn = ti_num(call.1.trim_start_matches("CALL ")).ok_or_else(|| fail("v2: the discard function"))?;
        let exit = call.0 + call.2;
        let body = walk(dfn, 16)?;
        let buf_i = find(&body, &|t| t.ends_with(", BSA01"))
            .and_then(|x| between(&x.1, "#", ","))
            .ok_or_else(|| fail("discard: no BSA01"))?;
        let buf_q = find(&body, &|t| t.ends_with(", BSA23"))
            .and_then(|x| between(&x.1, "#", ","))
            .ok_or_else(|| fail("discard: no BSA23"))?;
        let sd = body
            .iter()
            .find(|x| {
                program
                    .code(x.0)
                    .is_some_and(|c| ngfxe_isa_c55x::decode(c).soft_dual().is_some())
            })
            .ok_or_else(|| fail("discard: no soft-dual"))?;
        let tail = walk(sd.0 + 4, 12)?;
        let loads: Vec<u32> = tail
            .iter()
            .filter(|x| x.1.starts_with("MOV *abs16(#") && x.1.ends_with("), AC1"))
            .filter_map(|x| between(&x.1, "#", ")"))
            .collect();
        let ints = find(&tail, &|t| t.starts_with("MOV AC1, *abs16(#"))
            .and_then(|x| between(&x.1, "#", ")"))
            .ok_or_else(|| fail("discard: no interrupt count"))?;
        let (&burst_len, &meas_len) = (
            loads.first().ok_or_else(|| fail("discard: no burst length"))?,
            loads.get(1).ok_or_else(|| fail("discard: no measurement length"))?,
        );
        Ok(Discard {
            site: test.0,
            count,
            mode,
            exit,
            buf_i,
            buf_q,
            burst_len,
            meas_len,
            ints,
            soft_dual: sd.0,
        })
    }

    /// At the test, with the count's register at `c` (not 0): the discard call as the core would run it with the
    /// soft-dual decoded — the count spent by one and stored, the block's 32 words taken from the MFI's FIFO, the
    /// FIR's buffers left holding the block's last eight samples \[S: the soft-dual stores T0 through AR0 and T1
    /// through AR3, both circular over eight words from their start\], the tail's interrupt count when the count is
    /// spent — then the handler's exit (register `pc` the core's program counter on its debug port).
    fn run(&self, n: &mut UppNode, c: u16, pc: usize) {
        use ngfxe_cpu_c55x::C55xBus;
        let at = ngfxe_emu_core::Origin::default();
        let left = c.wrapping_sub(1);
        let mut w = [0u16; 32];
        if let Some(l) = n.fab_mut().devs_mut().lle_mut() {
            for x in &mut w {
                *x = l.mfi.rx.read();
            }
        }
        let f = n.fab_mut();
        let _ = C55xBus::write(f, self.count, left, at);
        for k in 0..8 {
            let _ = C55xBus::write(f, self.buf_i + k as u32, w[2 * (8 + k)], at);
            let _ = C55xBus::write(f, self.buf_q + k as u32, w[2 * (8 + k) + 1], at);
        }
        if left == 0 {
            let mode = C55xBus::read(f, self.mode, at).unwrap_or(0);
            let ints = if mode & 8 != 0 {
                1
            } else if mode == 2 {
                C55xBus::read(f, self.burst_len, at).unwrap_or(0)
            } else {
                C55xBus::read(f, self.meas_len, at).unwrap_or(0)
            };
            let _ = C55xBus::write(f, self.ints, ints, at);
        }
        let d = n.lle_mut().unwrap().agent.core_mut().debug();
        d.set_reg(pc, u64::from(self.exit));
    }
}

/// The DSP's RSSI result, as its receive code stores it (read at run time, private: never kept): the measurement's end
/// — reached from v2's power kernel (the handler's third dispatch) — stores the level in 1/64 dB (`MOV AC2,
/// *abs16(#R)`) and then marks it ready (`OR #1, *abs16(#…)`); `site` is that mark, `word` is `R` \[D: the log routine
/// the path calls counts 0x605/8 = 192.6 a binary exponent, 64 a decibel\].
#[derive(Copy, Clone, Debug)]
struct Rssi {
    /// The ready mark's store (`OR #1, *abs16(#…)`).
    site: u32,
    /// The result's word (`R`, 1/64 dB).
    word: u32,
}

impl Rssi {
    /// The RSSI's store as `image`'s DSP code lays it out.
    fn from_die(image: &[u8]) -> Result<Rssi, Failed> {
        use ngfxe_fw_analyze::c55x::{Options, descend_calls};
        let d = dsp_image(image).map_err(|e| fail(format!("{e}")))?;
        let program = Program::new(Flash::of(image).map_err(fail)?, &d.boot.sections);
        let modes = Modes {
            c54cm: false,
            arms: true,
            cpl: true,
        };
        let entry = d.vectors.get(2).ok_or_else(|| fail("no vector 2"))?.target;
        // v2's handler and every function it reaches, by the descent (a linear walk would stop at a soft-dual)
        let reach = descend_calls(&program, &[entry], &Options::LEAD3, usize::MAX);
        let text = |a: u32, i: &ngfxe_isa_c55x::Insn| format!("{}", Disasm::new(i, a, modes));
        for (&a, s) in &reach.sites {
            let t = text(a, &s.insn);
            if !t.starts_with("MOV AC2, *abs16(#") {
                continue;
            }
            let next = a + u32::from(s.insn.len);
            if let Some(n) = reach.sites.get(&next)
                && text(next, &n.insn).starts_with("OR #1, *abs16(#")
                && let Some(word) = between(&t, "#", ")")
            {
                return Ok(Rssi { site: next, word });
            }
        }
        Err(fail("no RSSI result's store"))
    }
}

/// The look past the soft-dual, armed on a machine: the discard path's layout, the count's register and the pc's;
/// with [`Rssi`], the DSP's RSSI results recorded as it marks each one ready.
#[derive(Clone, Debug)]
struct Skip {
    /// The discard path.
    dis: Discard,
    /// The count's register (`AR2`), by index.
    reg: usize,
    /// The pc's register, by index.
    pc: usize,
    /// Stops at the test.
    hits: u64,
    /// Discard calls the look ran.
    calls: u64,
    /// The RSSI result's place, when recorded.
    rssi: Option<Rssi>,
    /// The results, in 1/64 dB, in order.
    levels: Vec<i16>,
}

impl Skip {
    /// Arms it on `a` (a breakpoint at the test; breakpoints are not state, so a restored machine is armed again).
    fn arm(a: &mut Assembled, dis: Discard) -> Result<Skip, Failed> {
        let n = upp(a);
        let reg = reg_index(n, "AR2").ok_or_else(|| fail("no AR2"))?;
        let pc = reg_index(n, "PC").ok_or_else(|| fail("no PC"))?;
        let ok = n
            .lle_mut()
            .unwrap()
            .agent
            .core_mut()
            .debug()
            .add_breakpoint(u64::from(dis.site), false);
        if !ok {
            return Err(fail("the discard test's breakpoint"));
        }
        Ok(Skip {
            dis,
            reg,
            pc,
            hits: 0,
            calls: 0,
            rssi: None,
            levels: Vec::new(),
        })
    }

    /// Records the DSP's RSSI results too (a second breakpoint, at the result's ready mark).
    fn record_rssi(&mut self, a: &mut Assembled, rssi: Rssi) -> Result<(), Failed> {
        let ok = upp(a)
            .lle_mut()
            .unwrap()
            .agent
            .core_mut()
            .debug()
            .add_breakpoint(u64::from(rssi.site), false);
        if !ok {
            return Err(fail("the RSSI mark's breakpoint"));
        }
        self.rssi = Some(rssi);
        Ok(())
    }

    /// A breakpoint's halt at `pc`: the discard call when the count is not spent; the RSSI result at its mark.
    fn take(&mut self, n: &mut UppNode, pc: u64) {
        if let Some(r) = self.rssi
            && pc == u64::from(r.site)
        {
            let at = ngfxe_emu_core::Origin::default();
            if let Ok(v) = ngfxe_cpu_c55x::C55xBus::read(n.fab_mut(), r.word, at) {
                self.levels.push(v as i16);
            }
            return;
        }
        self.hits += 1;
        let c = n.lle_mut().unwrap().agent.core_mut().debug().reg(self.reg).unwrap_or(0) as u16;
        if c != 0 {
            self.dis.run(n, c, self.pc);
            self.calls += 1;
        }
    }
}

/// Runs `a` to step `to`, taking the look's halts on the way when `skip` is armed. The stop that ended the run.
fn run_to(a: &mut Assembled, r: &mut Keeping, to: u64, mut skip: Option<&mut Skip>) -> RunStop {
    loop {
        let s = a.machine.run(r, to);
        if let RunStop::AgentHalted {
            exit: RunExit::Breakpoint { pc },
            ..
        } = s
            && let Some(k) = skip.as_deref_mut()
        {
            k.take(upp(a), pc);
            continue;
        }
        return s;
    }
}

fn one_run(build: &str, v: Variant, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let mut out = format!("{build} {}:", v.name());
    let mut a = Rig {
        transcript: true,
        ..Rig::lle()
    }
    .machine(&image)?;
    // the look past the soft-dual: a breakpoint on v2's test of its discard count, the trial running the discard call
    let mut skip = if v == Variant::Skip {
        let dis = Discard::from_die(&image)?;
        let _ = write!(
            out,
            "\n  the discard test at 0x{:06X}, its soft-dual at 0x{:06X}, the handler's exit at 0x{:06X}",
            dis.site, dis.soft_dual, dis.exit
        );
        let mut k = Skip::arm(&mut a, dis)?;
        k.record_rssi(&mut a, Rssi::from_die(&image)?)?;
        Some(k)
    } else {
        None
    };
    let mut r = Keeping::default();
    let budget = knob::budget("NGFXE_RX_BUDGET", BUDGET);
    let mut bytes = Vec::new();
    let mut samples: Vec<(u64, u32, bool, u64)> = Vec::new();
    let stop = loop {
        let at = upp(&mut a).fab().ctx().steps;
        let target = ((at / CHUNK + 1) * CHUNK).min(budget);
        let s = run_to(&mut a, &mut r, target, skip.as_mut());
        let n = upp(&mut a);
        let _ = n.drain_mdi_transcript(|b| bytes.extend_from_slice(b));
        let l = n.lle().unwrap();
        samples.push((
            n.fab().ctx().steps,
            l.agent.core().regs().pc,
            l.agent.gate().is_open(),
            l.agent.core().instret(),
        ));
        if !matches!(s, RunStop::Reached) || n.fab().ctx().steps >= budget {
            break s;
        }
    };
    let n = upp(&mut a);
    let l = n.lle().unwrap();
    let st = *l.agent.stats();
    let (first_idle, instret, last_stop) = (l.first_idle, l.agent.core().instret(), l.last_stop.clone());
    let (released, ready) = (l.released_at, l.rings_ready_at);
    let steps = n.fab().ctx().steps;
    let starved = n.fab().devs().uem().n_wd_starvations;
    let pulses = n.fab().devs().ctsi().tdma_outputs().map_or([0; 2], |(_, p)| p);
    let rxs = {
        let d = n.fab().devs().lle().unwrap();
        let mut s = String::new();
        let _ = d.mfi.rx.report(&mut s);
        let _ = d.air.report(&mut s);
        let _ = write!(
            s,
            "  the DSP's accesses by register:\n    MFI:{}\n    SCU:{}\n    RxM:{}\n    CODER:{}\n    0x06011000:{}",
            reached(&d.mfi.latches),
            reached(&d.scu.latches),
            reached(&d.rxm.latches),
            reached(&d.coder.latches),
            reached(&d.cdma.latches)
        );
        // the CTSI sources the DSP leaves unmasked, per group (1-based): the RX modem's word flags are IIDR5 bits 6-7
        let c = n.fab().devs().ctsi();
        if let Some(h) = c.dsp_half() {
            let _ = write!(s, "\n  the CTSI's DSP-side sources unmasked at the end:");
            for (g, m) in h.mask.iter().enumerate() {
                if !m != 0 {
                    let _ = write!(s, " group {}: 0x{:04X};", g + 1, !m);
                }
            }
        }
        s
    };
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let cur = cursors(&mut a);
    let left = untaken(&mut a);
    let _ = write!(
        out,
        "\n  the timing engine's RX strobes {}, TAS {}\n  {}",
        pulses[0],
        pulses[1],
        rxs.trim_end()
    );
    if let Some(k) = &skip {
        let _ = write!(
            out,
            "\n  the look past the soft-dual: {} stop(s) at the discard test, {} discard call(s) run by the trial",
            k.hits, k.calls
        );
        if !k.levels.is_empty() {
            // the DSP's own levels, 1/64 dB (the log routine's scale): their count and range in dBm
            let dbm = |v: i16| f64::from(v) / 64.0;
            let (lo, hi) = (
                k.levels.iter().copied().min().unwrap_or(0),
                k.levels.iter().copied().max().unwrap_or(0),
            );
            let mean = k.levels.iter().map(|&v| f64::from(v)).sum::<f64>() / k.levels.len() as f64 / 64.0;
            let _ = write!(
                out,
                "\n  the DSP's RSSI results: {} measurement(s), {:.2} to {:.2} dBm, mean {mean:.2} dBm",
                k.levels.len(),
                dbm(lo),
                dbm(hi)
            );
        }
    }
    let _ = write!(
        out,
        "\n  the m2d records the MCU posted and the DSP has not taken: {}",
        if left.is_empty() {
            "none".to_owned()
        } else {
            left.join(" ")
        }
    );
    let _ = write!(
        out,
        "\n  the DSP: released {} time(s), at step {}; the rings ready at step {}; first IDLE at step {}, {} run(s), {} \
         IDLE(s), {} wake(s), {} instruction(s), stop: {}",
        st.releases,
        released.map_or_else(|| "-".to_owned(), |s| s.to_string()),
        ready.map_or_else(|| "-".to_owned(), |s| s.to_string()),
        first_idle.map_or_else(|| "-".to_owned(), |s| s.to_string()),
        st.runs,
        st.idles,
        st.wakes,
        instret,
        last_stop.as_deref().unwrap_or("none")
    );
    let _ = write!(
        out,
        "\n  the DSP at the checkpoints (step: pc, running or not, instructions since the last one):"
    );
    let mut last = 0;
    for (s, pc, open, i) in &samples {
        let _ = write!(
            out,
            " {}M: 0x{pc:06X} {} +{};",
            s / 1_000_000,
            if *open { "run" } else { "gated" },
            i - last
        );
        last = *i;
    }
    let ans = describe(&t, &mut out);
    let _ = write!(
        out,
        "\n  the L1's answers: NO_PSW_FOUND x{} (first @{}); ALL_RSSI_RESULTS x{} (first @{}), {} level(s), {} below {} \
         dBm, from {} to {} dBm; audio records taken {}; PN_ALIVE m2d {}, d2m {}",
        ans.no_psw,
        ans.first_no_psw.map_or_else(|| "-".to_owned(), |x| x.to_string()),
        ans.scans,
        ans.first_scan.map_or_else(|| "-".to_owned(), |x| x.to_string()),
        ans.levels,
        ans.below,
        SCAN_BOUND_DBM,
        ans.lo.map_or_else(|| "-".to_owned(), |x| x.to_string()),
        ans.hi.map_or_else(|| "-".to_owned(), |x| x.to_string()),
        ans.audio_taken,
        ans.alive_m2d,
        ans.alive_d2m
    );
    for k in r.kept.iter().filter(|k| {
        k.text.starts_with("RESET")
            || k.text.starts_with("ASSERT")
            || k.text.starts_with("lead3")
            || k.text.starts_with("LATCH")
    }) {
        let _ = write!(out, "\n  @{} {}", k.step, k.text);
    }
    for (step, why) in &r.resets {
        let _ = write!(out, "\n  reset at step {step}: {why}");
    }
    let _ = write!(
        out,
        "\n  the watchdog's starvations {starved}; the MCU's cursors at the end m2d {}/{}, d2m {}/{}; {} line(s) \
         dropped; the run ended at step {steps} ({stop:?})",
        cur[0], cur[1], cur[2], cur[3], r.dropped
    );
    say(&out);
    c.eq("the DSP is released once", st.releases, 1)?;
    c.ok("the DSP reaches main's first IDLE", first_idle.is_some())?;
    c.ok(
        "released after the rings are ready",
        released.zip(ready).is_some_and(|(r, y)| r >= y),
    )?;
    Ok(())
}

pub(crate) fn trials() -> Vec<Trial> {
    let mut trials = Vec::new();
    for build in crate::builds(rig::builds()) {
        for v in [Variant::Model, Variant::Skip] {
            let name = format!("receive {build} {}: the DSP's receive path (an experiment)", v.name());
            let b = build.clone();
            trials.push(trial::on_die(&name, &build, false, move |c| one_run(&b, v, c)));
        }
    }
    trials
}
