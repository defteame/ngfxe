// SPDX-License-Identifier: MPL-2.0

//! The bare boot, the ISR runs and the kernel harness on the tested builds' dies: the Lead3 core (`ngfxe-cpu-c55x`) on
//! the bare harness with its peripherals (`ngfxe_c55x_kit::dct4::BARE_PERIPHERALS`) and log-and-latch I/O.
//!
//! - The boot, from the first fetch (the reset vector through the boot window: IVPD = `0xFFFF`, program byte
//!   `0xFFFF00`, where the frame maps the vector table the MCU copies) to `main`'s first idle, the `IDLE` with ICR's
//!   CPU domain written, which stops the core; no stop on the way. When the reset handler calls `init`, its tables (as
//!   `ngfxe-fw-mcu::dsp` walks them) hold in memory: each copy-table section's destination equals its source over `len`
//!   bytes (an odd section's pad byte recorded), the zero-fill and paint ranges their values, the C runtime's records
//!   their initial values (each word by its last writer in the handler's order: fills, records, copies; the handler's
//!   own stack excepted). At `main`, `IVPD` = `IVPH` as the image's census recorded, IER0/IER1 clear and INTM set.
//!   Each `IDLE` on the way, and INTM and IER at the first idle, are recorded.
//! - The ISRs, from that idle: each live maskable vector raised in turn (its IER bit set by the trial where the idle
//!   has it clear, and reported) and its handler run to the `RETI` that returns to the interrupted context, or to its
//!   stop, recording what it read and wrote (the ports, the API RAM). v27, the software-only one, is entered with
//!   `INTR #27` from a trampoline and runs to its `B $`.
//! - The kernel harness: the codec and equaliser entry points (on the builds whose row names them: A 04.08 and family
//!   B) called from the idle state with synthetic inputs and run to their return, or their stop.
//!
//! Each run is traced in LSD1 (`docs/formats/lsd1.md`; in memory, hashed). The golden
//! (`tests/golden/lle/bare-boot.tsv`) is hash-only: counts, addresses, bit positions and SHA-256 prefixes, never a
//! firmware byte or a constant the code loads. `NGFXE_TRIAL_RECORD` re-records it. An absent die is a loud skip.

#![allow(clippy::print_stderr)]

use ngfxe_tests::lead3;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use lead3::{End, LIVE, SOFTWARE, enabled, touched};
use ngfxe_c55x_kit::dct4::call::{Ended, call};
use ngfxe_c55x_kit::dct4::{BARE_PERIPHERALS, mcu_address};
use ngfxe_cpu_c55x::{Stop, StopReport};
use ngfxe_fw_analyze::c55x::census::{block_of, mcu_of_port};
use ngfxe_fw_mcu::dsp::dsp_image;
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::builds;
use ngfxe_tests::sha16;

const GOLDEN: &str = include_str!("../golden/lle/bare-boot.tsv");
const RECORD: &str = "bare-boot.tsv";

/// A stop as public text: its kind and its facts, never the instruction's text (which prints the constants it loads).
fn stop_text(r: &StopReport) -> String {
    let what = match r.stop {
        Stop::Unknown(u) => format!("unknown-head-{:02X}", u.head()),
        Stop::Unimplemented(row) => format!("unimplemented-row-{row}"),
        Stop::Later(row) => format!("later-row-{row}"),
        Stop::Operand(w) => format!("operand({w})"),
        Stop::NotInModel(row) => format!("not-in-model-row-{row}"),
        Stop::UnknownMmr { addr, write } => {
            format!("mmr-{addr:02X}h-{}", if write { "write" } else { "read" })
        }
        Stop::Unmapped { space, addr, write, .. } => {
            format!("unmapped-{space:?}-{addr:06X}-{}", if write { "write" } else { "read" })
        }
        Stop::StackConfig => "stack-config".to_owned(),
        Stop::Condition(c) => format!("condition-{c:02X}"),
        Stop::Pair(w) => format!("pair({w})"),
        Stop::Invalid(w) => format!("invalid({w})"),
        Stop::Copr(w) => format!("copr({w})"),
    };
    format!("{what} at {:06X}", r.pc)
}

fn vectors(v: &[u8]) -> String {
    let parts: Vec<String> = v.iter().map(|n| format!("v{n}")).collect();
    format!("[{}]", parts.join(" "))
}

// ---------------------------------------------------------------------------------------------------------------
// the bare boot

fn bare_boot(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let bt = &img.boot;
    let (init, main) = (
        bt.init.ok_or_else(|| fail("the image's walk found no init"))?,
        bt.main.ok_or_else(|| fail("the image's walk found no main"))?,
    );
    let b = lead3::boot(build, &nor, init, main);
    if let Some(s) = &b.stop {
        return Err(fail(format!("{build}: the boot stopped: {}", stop_text(s))));
    }
    c.ok("init called", b.init.is_some())?;
    c.ok("main entered", b.main.is_some())?;
    let gate = b
        .gate
        .ok_or_else(|| fail(format!("{build}: no idle in {} instructions", lead3::BOOT_BUDGET)))?;

    let t = tables(c, bt, &b)?;
    let (copied, pads, cinit_words, checked, excepted) = (t.copied, t.pads, t.cinit_words, t.checked, t.excepted);

    // main's entry: the vector pointers as the image's census recorded, no interrupt enabled, INTM set
    let r = b.at_main.ok_or_else(|| fail("no registers at main"))?;
    c.eq("IVPD at main", Some(r.ivpd), bt.ivpd)?;
    c.eq("IVPH at main", Some(r.ivph), bt.ivph)?;
    c.eq("IER0/IER1 at main", r.ier, [0, 0])?;
    c.ok("INTM at main", r.st[1] & 1 << 10 != 0)?;

    // the idles: every IDLE before the gate has ICR's CPU domain clear (it idles nothing: L3-IDLE-ICR0), the gate's
    // has it set
    c.ok("the gate idles the CPU domain", gate.icr_cpu)?;
    c.ok(
        "every IDLE before the gate leaves the CPU domain running",
        b.idles[..b.idles.len() - 1].iter().all(|i| !i.icr_cpu),
    )?;
    c.ok("the gate's IER enables some interrupt", gate.ier != [0, 0])?;

    // the ports the boot touched; the peripherals' answered reads
    let ports = b.bus.inner.ports();
    let census: String = ports.iter().fold(String::new(), |mut s, (p, v)| {
        let _ = writeln!(s, "{p:04X} {} {}", v.reads, v.writes);
        s
    });
    let answered: Vec<String> = BARE_PERIPHERALS
        .iter()
        .map(|r| format!("{:04X}:{}", r.port, b.bus.inner.answered(r.port)))
        .collect();
    // the ports the boot reads before writing them: device values the bare harness answers with a rule or a latch of
    // 0, which the device models must supply
    let read_first: Vec<String> = ports
        .iter()
        .filter(|(_, p)| p.reads > 0 && !p.first_write)
        .map(|(p, v)| format!("{p:04X}:r{}", v.reads))
        .collect();
    lead3_say(&format!(
        "{build}: the ports the boot reads before writing them: {}",
        read_first.join(" ")
    ));
    let first = b.idles.first().copied().unwrap_or(gate);
    lead3_say(&format!(
        "{build}: init at {}, main at {}, {} IDLEs, the first at {} (ICR CPU {}), main's first idle at {} ({:06X}, \
         INTM {}, IER {}); the tables: {copied} bytes copied, {} odd sections, {cinit_words} record words, {checked} \
         bytes checked, {excepted} stack bytes excepted; {} ports, answered {}; the trace {} bytes",
        b.init.unwrap(),
        b.main.unwrap(),
        b.idles.len(),
        first.instret,
        u8::from(first.icr_cpu),
        gate.instret,
        gate.pc,
        u8::from(gate.intm),
        vectors(&enabled(gate.ier)),
        pads.len(),
        ports.len(),
        answered.join(" "),
        b.trace.len()
    ));
    let records = records_of(&b.trace)?;
    let rows = [
        (
            "bare boot".to_owned(),
            format!(
                "init {} main {} idles {} first {} icr-cpu {} intm {} ier {} gate {} at {:06X} intm {} ier {} icr-cpu {}",
                b.init.unwrap(),
                b.main.unwrap(),
                b.idles.len(),
                first.instret,
                u8::from(first.icr_cpu),
                u8::from(first.intm),
                vectors(&enabled(first.ier)),
                gate.instret,
                gate.pc,
                u8::from(gate.intm),
                vectors(&enabled(gate.ier)),
                u8::from(gate.icr_cpu)
            ),
        ),
        (
            "bare tables".to_owned(),
            format!(
                "sections {} copied {copied} odd {} pads {} records {cinit_words} checked {checked} stack {excepted}",
                bt.sections.len(),
                pads.len(),
                sha16(&pads)
            ),
        ),
        (
            "bare ports".to_owned(),
            format!(
                "n {} answered {} sha {}",
                ports.len(),
                answered.join(" "),
                sha16(census.as_bytes())
            ),
        ),
        (
            "bare trace".to_owned(),
            format!("records {records} bytes {} sha {}", b.trace.len(), sha16(&b.trace)),
        ),
    ];
    golden::pin(c, GOLDEN, RECORD, build, &rows, Some("bare "))
}

/// What the table check counted.
struct Tables {
    copied: u64,
    pads: Vec<u8>,
    cinit_words: u64,
    checked: u64,
    excepted: u64,
}

/// Checks the reset handler's tables in memory when it calls `init`.
fn tables(c: &mut Checks, bt: &ngfxe_fw_mcu::dsp::boot::Boot, b: &lead3::Boot) -> Result<Tables, Failed> {
    // each byte by its last writer in the handler's order (fills, records, copies), its calls' stack excepted
    let at = b.at_init.as_ref().ok_or_else(|| fail("no memory at init"))?;
    let mut expect: BTreeMap<u32, (u8, &str)> = BTreeMap::new();
    let put_word = |m: &mut BTreeMap<u32, (u8, &str)>, w: u32, v: u16, what: &'static str| {
        m.insert(w << 1, ((v >> 8) as u8, what));
        m.insert((w << 1) | 1, (v as u8, what));
    };
    for f in &bt.fills {
        let what = if f.value == 0 { "zero" } else { "paint" };
        for r in &f.ranges {
            for w in r.start..=r.end {
                put_word(&mut expect, w, f.value, what);
            }
        }
    }
    let mut cinit_words = 0u64;
    if let Some(ci) = &bt.cinit {
        for r in ci.records.iter().filter(|r| !r.io) {
            for k in 0..r.words {
                let v = at
                    .word(r.src + k)
                    .ok_or_else(|| fail("a record's source is unmapped"))?;
                put_word(&mut expect, r.dst + k, v, "cinit");
                cinit_words += 1;
            }
        }
    }
    let mut pads = Vec::new();
    let mut copied = 0u64;
    for s in &bt.sections {
        for k in 0..s.len {
            let v = at
                .byte(s.src + k)
                .ok_or_else(|| fail("a section's source is unmapped"))?;
            expect.insert(s.dst + k, (v, "copy"));
            copied += 1;
        }
        if s.len % 2 == 1 {
            // the copy routine moves words: an odd section's last word holds its last byte and a pad
            let pad = at.byte(s.dst + s.len);
            c.eq(&format!("the pad after the odd section at {:06X}", s.dst), pad, s.pad)?;
            if let Some(p) = s.pad {
                expect.insert(s.dst + s.len, (p, "pad"));
            }
            pads.push(pad.unwrap_or(0));
        }
    }
    // the sections the handler's DSP unpacks itself, last (07.02: after the copies, before `init`)
    for u in &bt.unpacked {
        for (k, &v) in u.bytes.iter().enumerate() {
            expect.insert(u.dst.wrapping_add(k as u32), (v, "unpack"));
        }
    }
    let stack = |byte: u32| {
        let w = byte >> 1;
        b.stack_words
            .iter()
            .any(|&(lo, hi)| w >= u32::from(lo) && w < u32::from(hi))
    };
    // the copy loop's overrun, where the list lacks its zero: a block from internal RAM over what the fills wrote, so no
    // table's bytes (`Boot::overrun`)
    let overrun = |byte: u32| bt.overrun.iter().any(|s| byte >= s.dst && byte - s.dst < s.len);
    let (mut checked, mut excepted, mut overran) = (0u64, 0u64, 0u64);
    let mut wrong: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for (&byte, &(v, what)) in &expect {
        if stack(byte) {
            excepted += 1;
            continue;
        }
        if overrun(byte) {
            overran += 1;
            continue;
        }
        checked += 1;
        if at.byte(byte) != Some(v) {
            wrong.entry(what).or_default().push(byte);
        }
    }
    c.eq(
        "program bytes not as the handler's tables say (by the table that wrote them last)",
        wrong,
        BTreeMap::new(),
    )?;
    c.ok("the handler's stack is small", excepted < 256)?;
    c.eq(
        "bytes left to the copy loop's overrun, there only",
        overran > 0,
        !bt.overrun.is_empty(),
    )?;

    Ok(Tables {
        copied,
        pads,
        cinit_words,
        checked,
        excepted,
    })
}

/// The records of an LSD1 trace.
fn records_of(trace: &[u8]) -> Result<usize, Failed> {
    let (_, reader) = ngfxe_cpu_c55x::trace::Reader::open(trace).map_err(|e| fail(format!("{e:?}")))?;
    Ok(reader.count())
}

fn lead3_say(line: &str) {
    eprintln!("{line}");
}

// ---------------------------------------------------------------------------------------------------------------
// The ISRs

fn isrs(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let (init, main) = (img.boot.init.unwrap(), img.boot.main.unwrap());
    let mut b = lead3::boot(build, &nor, init, main);
    c.ok("the boot reached its first idle", b.gate.is_some())?;
    let snap = lead3::snapshot(&mut b.core);
    let mut rows = Vec::new();
    let mut returned = 0;
    for v in LIVE.iter().copied().chain([SOFTWARE]) {
        let r = if v == SOFTWARE {
            lead3::soft(build, &snap, &b.bus, v)
        } else {
            lead3::isr(build, &snap, &b.bus, v)
        };
        let t = touched(&r.trace, r.entry_record.unwrap_or(u64::MAX));
        let ports: Vec<String> = t
            .ports
            .iter()
            .map(|(p, (rd, wr))| format!("{p:04X}:r{rd}w{wr}"))
            .collect();
        let api: Vec<String> = t
            .api
            .iter()
            .map(|(w, (rd, wr))| format!("{w:04X}:r{rd}w{wr}"))
            .collect();
        let end = match r.end {
            End::Reti(at) => {
                returned += 1;
                format!("reti at {at:06X}")
            }
            End::SelfLoop(at) => format!("loop at {at:06X}"),
            End::Stop(s) => format!("stop {}", stop_text(&s)),
            End::Idle(at) => format!("idle at {at:06X}"),
            End::Budget(at) => format!("budget at {at:06X}"),
        };
        lead3_say(&format!(
            "{build} v{v}{}: entered after {:?}, {} instructions, {end}; ports {}; API RAM {}; {} other data writes",
            if r.forced { " (IER set by the trial)" } else { "" },
            r.to_entry,
            r.instructions,
            ports.join(" "),
            if api.is_empty() { "-".to_owned() } else { api.join(" ") },
            t.data_writes
        ));
        c.ok(&format!("v{v} entered"), r.from.is_some())?;
        rows.push((
            format!("isr v{v:02}"),
            format!(
                "forced {} entry {} insns {} end {end} ports {} api {} writes {} sha {}",
                u8::from(r.forced),
                r.to_entry.unwrap_or(0),
                r.instructions,
                if ports.is_empty() {
                    "-".to_owned()
                } else {
                    ports.join(",")
                },
                if api.is_empty() { "-".to_owned() } else { api.join(",") },
                t.data_writes,
                sha16(&r.trace)
            ),
        ));
    }
    c.ok("some handler returned", returned > 0)?;
    golden::pin(c, GOLDEN, RECORD, build, &rows, Some("isr "))
}

// ---------------------------------------------------------------------------------------------------------------
// The kernel harness

fn kernels(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let Some(list) = lead3::kernels_of(build) else {
        return c.ok(
            "no entry points named for this build (they are named for A 04.08 and family B)",
            true,
        );
    };
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let mut b = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
    c.ok("the boot reached its first idle", b.gate.is_some())?;
    let snap = lead3::snapshot(&mut b.core);
    let mut rows = Vec::new();
    let mut returned = 0;
    for &(entry, role) in list {
        let (mut core, mut bus) = lead3::plain(&snap, &b.bus);
        lead3::inputs(&mut core, &mut bus);
        let rep = call(&mut core, &mut bus, entry, 2_000_000);
        let end = match rep.ended {
            Ended::Returned => {
                returned += 1;
                "returned".to_owned()
            }
            Ended::Stopped(s) => format!("stop {}", stop_text(&s)),
            Ended::Idle => "idle".to_owned(),
            Ended::Budget => format!("budget at {:06X}", rep.pc),
        };
        lead3_say(&format!(
            "{build} kernel {entry:06X} ({role}): {end} after {} instructions, {} cycles",
            rep.instructions, rep.cycles
        ));
        rows.push((
            format!("kernel {entry:06X}"),
            format!("end {end} insns {}", rep.instructions),
        ));
    }
    c.ok("a kernel returned", returned > 0)?;
    golden::pin(c, GOLDEN, RECORD, build, &rows, Some("kernel "))
}

// ---------------------------------------------------------------------------------------------------------------
// The table, against the join

fn table(c: &mut Checks) -> Result<(), Failed> {
    let mut seen = BTreeSet::new();
    for r in &BARE_PERIPHERALS {
        c.ok(&format!("{:04X} once", r.port), seen.insert(r.port))?;
        c.eq(
            &format!("{:04X}'s block and offset by o = 2p", r.port),
            block_of(mcu_of_port(r.port)),
            Some((r.block, r.offset)),
        )?;
        c.eq(
            &format!("{:04X}'s MCU address", r.port),
            mcu_address(r),
            mcu_of_port(r.port),
        )?;
        c.ok(
            &format!("{:04X}: evidence and the machine's part stated", r.port),
            r.evidence.contains("[C]") && !r.machine.is_empty(),
        )?;
    }
    // a rule only for a port the boot's census polls
    c.eq(
        "the ports the table answers",
        BARE_PERIPHERALS.iter().map(|r| r.port).collect::<Vec<_>>(),
        vec![0x4000, 0x8490, 0x8381],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------

type Body = fn(&'static str, &mut Checks) -> Result<(), Failed>;

fn per_build(what: &str, f: Body) -> Vec<Trial> {
    builds()
        .into_iter()
        .map(|build| trial::on_die(&format!("{what} {build}"), build, false, move |c| f(build, c)))
        .collect()
}

fn main() {
    let mut trials = Vec::new();
    trials.extend(per_build("bare boot: the first fetch to main's first idle", bare_boot));
    trials.extend(per_build("isr: each live vector from the first idle to its RETI", isrs));
    trials.extend(per_build("kernel harness: the entry points to their return", kernels));
    let n = "the bare peripherals' table against the o = 2p join".to_owned();
    let nn = n.clone();
    trials.push(Trial::test(n, move || {
        let mut c = Checks::new(&nn);
        table(&mut c)?;
        c.finish()
    }));
    trial::run_within_jobs(trials);
}
