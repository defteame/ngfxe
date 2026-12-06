// SPDX-License-Identifier: MPL-2.0

//! The GPRS experiment (`ngfxe-lab gprs [BUILD]`, the GPRS rig's builds): on the GPRS rig's machine
//! (`ngfxe_tests::gprs`, the die set to attach at power-on), the machine to `NGFXE_GPRS_FROM` (a snapshot kept in
//! `NGFXE_GPRS_SCRATCH`), then observed to `NGFXE_GPRS_TO` — the MDI dialogue on GPRS's and layer 1's resources from
//! `NGFXE_GPRS_PRINT`, the DSP's hot pcs and ports, the pcs of `NGFXE_GPRS_LOGPC` and the ports of `NGFXE_GPRS_LOGPORT`
//! in time order with the FSMs' changes, the ring of pcs before `NGFXE_GPRS_WATCH`, the uplink bursts one at a time
//! (`NGFXE_GPRS_CHUNK`), the MFI's FSM program, and a static search of the image's code (`NGFXE_GPRS_GREP`,
//! `NGFXE_GPRS_RANGE`, `NGFXE_GPRS_DIS`); the PDCH's coding scheme (`NGFXE_GPRS_CS`) and every record into a file
//! (`NGFXE_GPRS_DUMP`). What it prints holds firmware-derived values: a scratch instrument, never output kept in the
//! tree.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ngfxe_bts::AirConfig;
use ngfxe_bytes::hex::HexSpacedUpper;
use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_mdi::mdit;
use ngfxe_mdi::transcript::Record;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::{DspAccess, DspAccessKind, DspTiming};
use ngfxe_node_upp::lle::{DspObserver, DspStep};
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::trial::{self, Failed, Trial};

use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::rig::{Keeping, upp};

/// What the experiment's observer gathered: the pcs by count, the last pcs, the I/O ports by (kind, port).
#[derive(Default)]
struct Seen {
    pcs: BTreeMap<u32, u64>,
    last: std::collections::VecDeque<(u32, String)>,
    io: BTreeMap<(u8, u32), (u64, u16)>,
    steps: u64,
    idle: u64,
    /// The pc to freeze the ring at, and whether it was hit.
    watch: Option<u32>,
    frozen: bool,
    /// MFI and CTSI port accesses (tick, kind, port, value), the last 4,096.
    ports: std::collections::VecDeque<(u64, u8, u32, u16)>,
    /// Pcs whose hits are logged with their tick (`NGFXE_GPRS_LOGPC`), and the hits.
    logpc: Vec<u32>,
    hits: Vec<(u64, u32, String)>,
    /// The ports whose accesses are logged in time order (`NGFXE_GPRS_LOGPORT`), with the FSM's changes.
    logport: Vec<u32>,
    events: Vec<(u64, String)>,
    fsm_was: (u8, u16, u32, u8, u16),
}

struct Obs(Arc<Mutex<Seen>>);

impl DspObserver<Fab> for Obs {
    fn step(&mut self, core: &ngfxe_cpu_c55x::Lead3<Fab>, fab: &Fab, accesses: &[DspAccess], how: DspStep) {
        let mut s = self.0.lock().unwrap();
        s.steps += 1;
        if how != DspStep::Ran {
            s.idle += 1;
            return;
        }
        let pc = core.regs().pc;
        *s.pcs.entry(pc).or_default() += 1;
        if s.logpc.contains(&pc) && s.hits.len() < 20_000 {
            let r = core.regs();
            let fsm = fab.devs().lle().map(|l| (l.mfi.fsm.rx, l.mfi.fsm.pc));
            s.hits.push((
                fab.ctx().now,
                pc,
                format!("fsm {fsm:?} ac0 {:X} ar1 {:X} t0 {:X}", r.ac[0], r.ar[1], r.t[0]),
            ));
        }
        if s.watch == Some(pc) {
            s.frozen = true;
        }
        if !s.logport.is_empty()
            && s.events.len() < 40_000
            && let Some(l) = fab.devs().lle()
        {
            let f = &l.mfi.fsm;
            let now = (f.rx, f.pc, f.strobes, f.tx, f.tx_pc);
            if now != s.fsm_was {
                s.fsm_was = now;
                s.events.push((
                    fab.ctx().now,
                    format!(
                        "fsm rx {} pc {:02X} strobes {} tx {} pc {:02X}",
                        now.0, now.1, now.2, now.3, now.4
                    ),
                ));
            }
            for a in accesses {
                if matches!(a.kind, DspAccessKind::IoRead | DspAccessKind::IoWrite) && s.logport.contains(&a.addr) {
                    let k = if a.kind == DspAccessKind::IoRead { "r" } else { "w" };
                    s.events
                        .push((fab.ctx().now, format!("{k} {:04X} {:04X} pc {pc:06X}", a.addr, a.value)));
                }
            }
        }
        let mut acc = String::new();
        for a in accesses {
            let k = match a.kind {
                DspAccessKind::IoRead => 0,
                DspAccessKind::IoWrite => 1,
                DspAccessKind::DataRead => 2,
                DspAccessKind::DataWrite => 3,
            };
            if !s.frozen {
                acc.push_str(&format!(
                    " {}{:X}={:04X}",
                    ["ir", "iw", "r", "w"][k as usize],
                    a.addr,
                    a.value
                ));
            }
            if k < 2 {
                let e = s.io.entry((k, a.addr)).or_default();
                e.0 += 1;
                e.1 = a.value;
                if (0x8000..0x8500).contains(&a.addr) && !s.frozen {
                    if s.ports.len() == 4096 {
                        s.ports.pop_front();
                    }
                    s.ports.push_back((fab.ctx().now, k, a.addr, a.value));
                }
            }
        }
        if !s.frozen {
            if s.last.len() == 3000 {
                s.last.pop_front();
            }
            s.last.push_back((pc, acc));
        }
    }
}

/// The image's code, statically (`NGFXE_GPRS_GREP=TEXT[,TEXT]`): every site the descent from the vectors reaches whose
/// text holds one of the needles, with its neighbours.
fn grep(die: &[u8]) -> Result<(), Failed> {
    use ngfxe_fw_analyze::c55x::{Options, descend_calls};
    let Ok(spec) = std::env::var("NGFXE_GPRS_GREP") else {
        return Ok(());
    };
    let d = dsp_image(die).map_err(|e| fail(format!("{e}")))?;
    let program = Program::new(Flash::of(die).map_err(fail)?, &d.boot.sections);
    let modes = Modes {
        c54cm: false,
        arms: true,
        cpl: true,
    };
    let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
    let reach = descend_calls(&program, &seeds, &Options::LEAD3, usize::MAX);
    let sites: Vec<(u32, String)> = reach
        .sites
        .iter()
        .map(|(&a, s)| (a, format!("{}", Disasm::new(&s.insn, a, modes))))
        .collect();
    println!("grep: {} sites reached", sites.len());
    for v in &d.vectors {
        println!("vector {} -> {:06X}", v.index, v.target);
    }
    if let Ok(r) = std::env::var("NGFXE_GPRS_RANGE") {
        for part in r.split(',') {
            let (a, b) = part.split_once('-').unwrap_or((part, part));
            let a = u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap_or(0);
            let b = u32::from_str_radix(b.trim_start_matches("0x"), 16).unwrap_or(0);
            println!("-- range {a:06X}-{b:06X}");
            for (x, t) in sites.iter().filter(|(x, _)| (a..b).contains(x)) {
                println!("  {x:06X}: {t}");
            }
        }
    }
    for needle in spec.split(',') {
        for (i, (a, t)) in sites.iter().enumerate() {
            if t.contains(needle) {
                println!("-- {needle} at {a:06X}");
                for (b, u) in &sites[i.saturating_sub(12)..(i + 6).min(sites.len())] {
                    println!("  {b:06X}: {u}{}", if b == a { "   <==" } else { "" });
                }
            }
        }
    }
    Ok(())
}

/// The experiment on `build`: the machine to `NGFXE_GPRS_FROM` (a snapshot kept in the scratch directory), then observed
/// to `NGFXE_GPRS_TO`; the MDI dialogue on GPRS's and layer 1's resources printed from `NGFXE_GPRS_PRINT`, the DSP's
/// hot pcs and ports.
#[allow(
    clippy::large_stack_frames,
    reason = "an experiment: the machine and its settings on one frame"
)]
fn experiment(build: &str) -> Result<(), Failed> {
    let from = knob::budget("NGFXE_GPRS_FROM", 266_300_000);
    let to = knob::budget("NGFXE_GPRS_TO", 268_000_000);
    let print = knob::budget("NGFXE_GPRS_PRINT", 250_000_000);
    let die = ngfxe_tests::gprs::aon_cached(build)?;
    grep(&die)?;
    if ngfxe_host::roots::flag("NGFXE_GPRS_GREP_ONLY") {
        return Ok(());
    }
    let hle = std::env::var("NGFXE_GPRS_DSP").is_ok_and(|v| v == "hle");
    let dsp = if hle { DspSetup::Hle } else { DspSetup::Lle };
    // the PDCH's coding scheme (`NGFXE_GPRS_CS`, 1..=4)
    let cs = knob::budget("NGFXE_GPRS_CS", 1).clamp(1, 4);
    let air = AirConfig {
        cs: ngfxe_um::Cs::ALL[cs as usize - 1],
        ..AirConfig::default()
    };
    let mut a = ngfxe_tests::gprs::machine(&die, dsp, DspTiming::UPP8M, air)?;
    let mut r = Keeping::default();
    let cs_tag = if cs == 1 { String::new() } else { format!("-cs{cs}") };
    let snap = ngfxe_tests::gprs::scratch().map(|d| {
        d.join(format!(
            "snap-{build}-{from}{}{cs_tag}.d4sn",
            if hle { "-hle" } else { "" }
        ))
    });
    match snap.as_ref().and_then(|p| std::fs::read(p).ok()) {
        Some(b) => a.machine.load(&b).map_err(|e| fail(format!("{e:?}")))?,
        None => {
            let s = a.machine.run(&mut r, from);
            println!("to {from}: {s:?}");
            if let Some(p) = &snap {
                std::fs::write(p, a.machine.save().map_err(fail)?).map_err(fail)?;
            }
        }
    }
    let seen = Arc::new(Mutex::new(Seen {
        watch: std::env::var("NGFXE_GPRS_WATCH")
            .ok()
            .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()),
        logpc: std::env::var("NGFXE_GPRS_LOGPC")
            .unwrap_or_default()
            .split(',')
            .filter_map(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            .collect(),
        logport: std::env::var("NGFXE_GPRS_LOGPORT")
            .unwrap_or_default()
            .split(',')
            .filter_map(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            .collect(),
        ..Seen::default()
    }));
    upp(&mut a).observe_dsp(Some(Box::new(Obs(Arc::clone(&seen)))));
    let chunk = knob::budget("NGFXE_GPRS_CHUNK", 0);
    if chunk == 0 {
        let s = a.machine.run(&mut r, to);
        println!("to {to}: {s:?}");
    } else {
        // the uplink bursts one at a time: the network's receiver's verdict on each
        let mut seen_ul = 0;
        let mut at = a.machine.steps();
        while at < to {
            at = (at + chunk).min(to);
            let s = a.machine.run(&mut r, at);
            if !matches!(s, ngfxe_emu_machine::RunStop::Reached) {
                println!("to {at}: {s:?}");
                break;
            }
            if let Some(l) = upp(&mut a).fab().devs().lle()
                && let Some(c) = l.cell.as_deref()
            {
                let n = c.bts.stats().ul_bursts;
                if n != seen_ul {
                    seen_ul = n;
                    let t0 = l.mfi.tx.sample_at(0);
                    println!(
                        "{at}: uplink burst {n} (lost {}): t0 {t0} (frame {} + {} ticks, slot {:.3}), {} samples, tx written {} sent {} underrun {} overflow {} flushes {}: {:?}",
                        c.bts.stats().ul_lost,
                        t0 / 120_000,
                        t0 % 120_000,
                        (t0 % 120_000) as f64 / 15_000.0,
                        l.mfi.tx.taken,
                        l.mfi.tx.n_written,
                        l.mfi.tx.n_sent,
                        l.mfi.tx.n_underrun,
                        l.mfi.tx.n_overflow,
                        l.mfi.tx.n_flushes,
                        c.bts.last_uplink()
                    );
                }
            }
        }
    }
    let _ = upp(&mut a).observe_dsp(None);
    let n = upp(&mut a);
    let mut bytes = Vec::new();
    let _ = n.drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let records: Vec<Record> = t.records().cloned().collect();
    // every record whole, header and all, into `NGFXE_GPRS_DUMP` (two runs' dialogues compared)
    if let Ok(path) = std::env::var("NGFXE_GPRS_DUMP") {
        use std::fmt::Write as _;
        let mut out = String::new();
        for rec in &records {
            let e = rec.as_entry();
            let _ = writeln!(
                out,
                "{} {:?} {:02X}/{:02X}:{}",
                rec.at,
                rec.dir,
                e.resource(),
                e.msg_id(),
                HexSpacedUpper(&rec.bytes)
            );
        }
        std::fs::write(path, out).map_err(fail)?;
    }
    for rec in &records {
        if rec.at < print {
            continue;
        }
        let e = rec.as_entry();
        let p = rec.bytes.get(10..).unwrap_or(&[]);
        println!(
            "{} {:?} {:02X}/{:02X}:{}",
            rec.at,
            rec.dir,
            e.resource(),
            e.msg_id(),
            HexSpacedUpper(p)
        );
    }
    let mut rep = String::new();
    let _ = upp(&mut a).network().report(&mut rep);
    println!("{rep}");
    if let Some(c) = upp(&mut a).fab().devs().lle().and_then(|l| l.cell.as_deref()) {
        println!("air: {:?}", c.bts.stats());
        for (b, l2) in c.bts.uplink_log() {
            println!("  up {:?} TN{} FN{}:{}", b.chan, b.tn, b.frame, HexSpacedUpper(l2));
        }
        for (b, blk) in c.bts.uplink_pdch_log() {
            println!(
                "  up {:?} {:?} TN{} FN{}:{}",
                blk.cs,
                b.chan,
                b.tn,
                b.frame,
                HexSpacedUpper(blk.as_slice())
            );
        }
    }
    if let Some(l) = upp(&mut a).fab().devs().lle() {
        let f = &l.mfi.fsm;
        println!(
            "fsm: rx {} pc {:02X} at {} strobes {} starts {} events {} resumed {} off-end {}; tx {} pc {:02X}",
            f.rx, f.pc, f.at, f.strobes, f.n_starts, f.n_events, f.n_resumed, f.n_off_end, f.tx, f.tx_pc
        );
        for (i, w) in f.program.iter().enumerate() {
            let op = ngfxe_ip_upp::mfi::fsm::Op::of(*w);
            if *w != 0 {
                println!("  entry {i:02X}: {w:08X} {op:?}");
            }
        }
    }
    let s = seen.lock().unwrap();
    for k in &r.kept {
        println!("kept {} {}", k.step, k.text);
    }
    println!("observed {} steps, {} not run", s.steps, s.idle);
    for (t, pc, what) in &s.hits {
        println!("hit {t} {pc:06X} {what}");
    }
    for (t, what) in &s.events {
        println!("ev {t} (frame {} + {}) {what}", t / 120_000, t % 120_000);
    }
    let d = dsp_image(&die).map_err(|e| fail(format!("{e}")))?;
    let program = Program::new(Flash::of(&die).map_err(fail)?, &d.boot.sections);
    let modes = Modes {
        c54cm: false,
        arms: true,
        cpl: true,
    };
    let dis = |at: u32| -> String {
        program.code(at).map_or_else(
            || "?".to_owned(),
            |c| format!("{}", Disasm::new(&ngfxe_isa_c55x::decode(c), at, modes)),
        )
    };
    let mut hot: Vec<(u32, u64)> = s.pcs.iter().map(|(&k, &v)| (k, v)).collect();
    hot.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (pc, n) in hot.iter().take(60) {
        println!("pc {pc:06X} x{n}: {}", dis(*pc));
    }
    println!("last pcs (frozen {}):", s.frozen);
    for (pc, acc) in &s.last {
        println!("  {pc:06X}: {:40}{acc}", dis(*pc));
    }
    println!("ports:");
    for (t, k, port, v) in &s.ports {
        println!("  {t} {} {port:04X} {v:04X}", if *k == 0 { "r" } else { "w" });
    }
    if let Ok(spec) = std::env::var("NGFXE_GPRS_DIS") {
        for part in spec.split(',') {
            let (a, n) = part.split_once(':').unwrap_or((part, "40"));
            let mut at = u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap_or(0);
            let n: usize = n.parse().unwrap_or(40);
            println!("dis {at:06X}:");
            for _ in 0..n {
                let Some(c) = program.code(at) else { break };
                let insn = ngfxe_isa_c55x::decode(c);
                println!("  {at:06X}: {}", Disasm::new(&insn, at, modes));
                at += u32::from(insn.len.max(1));
            }
        }
    }
    for ((k, port), (n, v)) in &s.io {
        println!("io {} {port:04X} x{n} last {v:04X}", if *k == 0 { "r" } else { "w" });
    }
    Ok(())
}

/// The instrument's runs: the experiment on each of the GPRS rig's builds (a filter picks one).
pub(crate) fn trials() -> Vec<Trial> {
    ngfxe_tests::gprs::builds()
        .into_iter()
        .map(|build| {
            let name = format!("gprs {build}: the experiment, the GPRS dialogue through the DSP's code");
            match ngfxe_testkit::corpus::die_or_why(build) {
                Err(e) => trial::no_die(&name, &e),
                Ok(_) => Trial::test(name, move || experiment(build)),
            }
            .with_kind(Root::Cache.canonical())
        })
        .collect()
}
