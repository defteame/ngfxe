// SPDX-License-Identifier: MPL-2.0

//! The one fabric on the tested builds' dies (default-tier firmware trials; a loud skip without the dies):
//!
//! - The MCU sees no difference: two machines on the die, the HLE's map (`MemoryMap::Hle`) and the one fabric, both
//!   with nothing behind the mailbox, step side by side through the MCU's boot to the DSP's start
//!   (`DSP_DMIfCtrlR1 ← 0x0AA9`) and on. At every checkpoint the MCU's registers, its step count, its PDRAM and the
//!   lines the runs printed are the same, though the one fabric splits the MCU's PDRAM and serves its windows onto the
//!   banks through a device. A build whose MCU lays the DSP's program into the banks itself (the later form of the DSP
//!   region, `ngfxe_fw_mcu::dsp::late`: the Series 30's) has no HLE map to be compared with: that map holds no banks,
//!   and the MCU's first write to them is a data abort \[C:run: 8.11 at step 134,206, `--dsp null`\]. Its one fabric
//!   runs alone to the DSP's start and on.
//! - The boot window: the vector table the MCU copied through its window onto the small banks (from its place in the
//!   region, `Region::vectors_at`, as many bytes as the region says) is what the DSP fetches at its boot window's
//!   program address and at the reset page's alias. In the later form, the sections the MCU unpacked are at their DSP
//!   addresses through the program view too.
//! - The copy table through the views: with the DSP's I/O attached (the RHEA dual view, `UppNode::attach_dsp_io`), a
//!   Lead3 started from its hardware reset on the node's fabric runs the reset handler to `init` (the vector through
//!   the alias, the handler in flash, its copies, fills and records through the DSP's data view). Every section of the
//!   build's copy table (`ngfxe-fw-mcu::dsp`, walked from the die) then holds its source's bytes at its destination
//!   through the program view, and a bank destination at its MCU window too. The core then runs on for a budget; where
//!   it ends is reported, not enforced (the ports the RHEA latch answered, the banks it reached that the MCU held).
//!
//! It prints and checks addresses, counts and ports; the die's bytes are compared at run time, never kept.

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_cpu_c55x::{C55xBus, Config, Lead3, Step};
use ngfxe_fw_mcu::dsp::dsp_image;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::{DspSetup, MemoryMap};
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::Role;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, builds, runner, upp};

/// Steps between the checkpoints of the two machines.
const CHUNK: u64 = 1_000_000;
/// The DSP's start must come within this many steps.
const START_BY: u64 = 200_000_000;
/// Steps the two machines run on past the DSP's start, side by side.
const AFTER: u64 = 20_000_000;
/// Bundles the Lead3 may take to reach `init`.
const TO_INIT: u64 = 20_000_000;
/// Bundles it runs on after `init`.
const ON: u64 = 2_000_000;
/// The flash's MCU base: the die's first byte.
const FLASH: u32 = 0x0100_0000;
/// The reset vector's page, the program bytes the boot alias shows the boot window at.
const RESET_PAGE: u32 = 0x00FF_FF00;

/// A machine on the die with `memory` and nothing behind the mailbox (as `ngfxe run --dsp null --no-landmarks`; no
/// command line builds it on the one fabric).
fn machine(image: &[u8], memory: MemoryMap) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        dsp: DspSetup::Null,
        memory: Some(memory),
        ..Rig::plain()
    }
    .machine(image)?)
}

/// The MCU as a checkpoint sees it: its step, its registers, and a hash of its PDRAM and of the boot window as its
/// view shows them (in the one fabric the boot window is the small banks' store's top, read through its window).
fn mcu(n: &UppNode) -> (u64, [u32; 16], u32, u64) {
    let f = n.fab();
    let mut boot = [0u8; 0x100];
    let _ = f.peek(0x007F_FF00, &mut boot);
    let h = ngfxe_digest::fnv::fnv1a64(ngfxe_digest::fnv::fnv1a64_of(f.stores().bytes(f.ids().pdram)), &boot);
    (f.ctx().steps, n.cpu().core().gprs, n.cpu().cpsr(), h)
}

/// A run's printed lines, with the ownership monitor's `BANK` lines apart (the one fabric's report, not the MCU's).
fn lines(r: &BasicRunner) -> (Vec<String>, Vec<String>) {
    let (bank, rest): (Vec<_>, Vec<_>) = r
        .lines
        .iter()
        .map(|l| l.text.clone())
        .partition(|t| t.starts_with("BANK "));
    (rest, bank)
}

fn fetch(f: &mut Fab, addr: u32, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    let k = C55xBus::fetch(f, addr, &mut b);
    b.truncate(k);
    b
}

/// The MCU, side by side: to the DSP's start, and on, nothing running behind the mailbox. The steps the machines ran, and
/// the step the DSP's start was seen at.
fn side_by_side(
    build: &str,
    one: &mut Assembled,
    mut stage: Option<&mut Assembled>,
    c: &mut Checks,
) -> Result<(u64, u64), Failed> {
    let (mut r1, mut r0) = (runner(), runner());
    let mut at = 0;
    let mut started: Option<u64> = None;
    loop {
        at += CHUNK;
        let s1 = one.machine.run(&mut r1, at);
        if let Some(stage) = &mut stage {
            let s0 = stage.machine.run(&mut r0, at);
            c.eq(
                &format!("the runs stop alike at {at}"),
                format!("{s1:?}"),
                format!("{s0:?}"),
            )?;
            c.eq(&format!("the MCU at {at}"), mcu(upp(one)), mcu(upp(stage)))?;
        } else {
            c.eq(
                &format!("the run reaches {at}"),
                format!("{s1:?}"),
                "Reached".to_owned(),
            )?;
        }
        if started.is_none() && upp(one).fab().devs().dspmif().started() {
            if let Some(stage) = &mut stage {
                c.ok(
                    "both machines start the DSP",
                    upp(stage).fab().devs().dspmif().started(),
                )?;
            }
            started = Some(at);
        }
        match started {
            Some(s) if at >= s + AFTER => break,
            None if at >= START_BY => {
                return Err(fail(format!("{build}: no DSP start within {START_BY} steps")));
            }
            _ => {}
        }
    }
    let started = started.unwrap_or(0);
    let ((l1, bank), (l0, _)) = (lines(&r1), lines(&r0));
    if stage.is_some() {
        c.eq("the lines the runs printed", l1, l0)?;
    }
    if !bank.is_empty() {
        say(&format!("{build}: the MCU in banks the DSP held: {}", bank.join(" | ")));
    }
    Ok((at, started))
}

fn one_build(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let facts = dsp_image(&image).map_err(|e| fail(format!("{e:?}")))?;
    // the one fabric as the die's DSP program asks it (the session's rule: its top bank whole where its reset handler
    // copies into it)
    let mut one = machine(
        &image,
        ngfxe_tests::rig::one_fabric(ngfxe_tests::rig::asks(&image, true)?),
    )?;
    // the HLE map beside it, where it can run the MCU's boot
    let laid = facts.region.late_list.is_some();
    let mut stage = if laid {
        None
    } else {
        Some(machine(&image, MemoryMap::Hle)?)
    };
    let (at, started) = side_by_side(build, &mut one, stage.as_deref_mut(), c)?;
    // --- the boot window, as the MCU left it ---------------------------------------------------------------------
    let (vt, n) = (facts.region.vectors_at, usize::from(facts.region.table_bytes));
    let want: Vec<u8> = image[(vt - FLASH) as usize..(vt - FLASH) as usize + n].to_vec();
    {
        let n1 = upp(&mut one);
        let f = n1.fab_mut();
        let d = f.dsp_fabric().unwrap();
        let (alias, back) = d
            .regions()
            .find(|(r, _)| r.name == "boot-alias")
            .map(|(r, _)| (r.base, r.backing.unwrap()))
            .unwrap();
        // the reset page in the alias: its base, or the boot window's place in the top bank where the alias is that
        // whole bank (a program that copies into it)
        let in_alias = RESET_PAGE - alias;
        let back_offset = back.offset + in_alias;
        // the same bytes at their home in the small banks: the region of the same store that holds the reset page's
        // offset
        let boot_dsp = d
            .regions()
            .filter(|(r, _)| r.name != "boot-alias")
            .find_map(|(r, _)| {
                let k = r.backing?;
                (k.store == back.store && back_offset >= k.offset && back_offset - k.offset < r.size)
                    .then(|| r.base + (back_offset - k.offset))
            })
            .unwrap();
        c.eq(
            "the vector table at the reset page's alias",
            fetch(f, RESET_PAGE, n),
            want.clone(),
        )?;
        c.eq(
            "the vector table at the boot window's DSP address",
            fetch(f, boot_dsp, n),
            want,
        )?;
    }
    // --- in the later form, the sections the MCU unpacked, through the program view ----------------------------------
    if let Some(list) = ngfxe_fw_mcu::dsp::late::list_of(&image) {
        let laid = ngfxe_fw_mcu::dsp::late::sections(&image, list)
            .ok_or_else(|| fail(format!("{build}: the later form's list does not read")))?;
        for s in &laid {
            c.eq(
                &format!(
                    "the unpacked section 0x{:06X} + {} through the program view",
                    s.dst,
                    s.bytes.len()
                ),
                fetch(upp(&mut one).fab_mut(), s.dst, s.bytes.len()),
                s.bytes.clone(),
            )?;
        }
        c.ok("the MCU unpacked its sections", !laid.is_empty())?;
    }
    // --- the Lead3 from its reset, on the node's fabric, to `init` -----------------------------------------------
    let init = facts
        .boot
        .init
        .ok_or_else(|| fail("the handler's walk found no init"))?;
    let n1 = upp(&mut one);
    // the RHEA dual view, attached after the side-by-side run (the CTSI's DSP half is LLE mode's, not the map's)
    n1.attach_dsp_io(&[]).map_err(fail)?;
    let mut core: Lead3<Fab> = Lead3::new(Config::lead3());
    let mut steps = 0u64;
    let mut end = None;
    while steps < TO_INIT {
        if core.instret() > 0 && core.regs().pc == init {
            break;
        }
        match core.step(n1.fab_mut()) {
            Step::Ran => steps += 1,
            s => {
                end = Some(s);
                break;
            }
        }
    }
    let why = core.stopped().map_or_else(|| format!("{end:?}"), ToString::to_string);
    c.ok(
        &format!("the reset handler reaches init 0x{init:06X} ({why})"),
        core.regs().pc == init,
    )?;
    let to_init = core.instret();
    let flash_dsp = n1.fab().dsp_fabric().unwrap().flash.0;
    for s in &facts.boot.sections {
        let src = (s.src - flash_dsp) as usize;
        let want = &image[src..src + s.len as usize];
        c.eq(
            &format!(
                "the section 0x{:06X} > 0x{:06X} + {} through the program view",
                s.src, s.dst, s.len
            ),
            fetch(n1.fab_mut(), s.dst, s.len as usize),
            want.to_vec(),
        )?;
    }
    // a bank destination is the MCU's too, at the MCU address its view backs with the same bytes (the peek reads the
    // bank's own bytes, whatever window the moving bank shows)
    let mut in_banks = 0;
    for s in &facts.boot.sections {
        let f = n1.fab();
        let d = f.dsp_fabric().unwrap();
        let Some((r, Role::Bank(b))) = d.regions().find(|(r, _)| s.dst >= r.base && s.dst - r.base < r.size) else {
            continue;
        };
        let back = r.backing.unwrap();
        let off = back.offset + (s.dst - r.base);
        let mcu = f
            .view()
            .regions()
            .iter()
            .find_map(|m| {
                let k = m.backing?;
                (k.store == back.store && off >= k.offset && off - k.offset < m.size).then(|| m.base + (off - k.offset))
            })
            .ok_or_else(|| fail(format!("bank {b}'s bytes at no MCU address")))?;
        let mut got = vec![0u8; s.len as usize];
        c.ok("the MCU's view reads them", f.peek(mcu, &mut got))?;
        let src = (s.src - flash_dsp) as usize;
        c.eq(
            &format!("bank {b}'s section 0x{:06X} + {} at MCU 0x{mcu:08X}", s.dst, s.len),
            got,
            image[src..src + s.len as usize].to_vec(),
        )?;
        in_banks += 1;
    }
    c.ok("the copy reaches the shared banks", in_banks > 0)?;
    // --- on, for a budget: where it ends, what it met ---------------------------------------------------------------
    let mut on = 0u64;
    let mut last = Step::Ran;
    while on < ON {
        last = core.step(n1.fab_mut());
        if last != Step::Ran {
            break;
        }
        on += 1;
    }
    let ports: Vec<String> = n1
        .rhea()
        .map(|r| r.latch.cells.keys().map(|p| format!("{p:04X}")).collect())
        .unwrap_or_default();
    let f = n1.fab();
    let d = f.dsp_fabric().unwrap();
    let io = d.io_view().counters();
    let foreign: Vec<String> = d
        .foreign
        .iter()
        .enumerate()
        .filter(|(_, x)| x.reads + x.writes != 0)
        .map(|(b, x)| format!("bank {b} r={} w={}", x.reads, x.writes))
        .collect();
    let maps = if stage.is_some() {
        "the MCU alike on both maps"
    } else {
        "the MCU on the one fabric alone (it lays the DSP's program)"
    };
    say(&format!(
        "{build}: {maps} to step {at}, the DSP started by step {started}; the handler to init 0x{init:06X} in {to_init} instructions, then \
         {on} more to pc 0x{:06X} ({}); data view {} reads {} writes {} unmapped; I/O view {} reads {} writes {} \
         unmapped, {} port(s) no model declares [{}]; banks the MCU held: [{}]",
        core.regs().pc,
        match last {
            Step::Ran => "the budget".to_owned(),
            Step::Idle => "idle".to_owned(),
            Step::Stopped => core.stopped().map_or_else(String::new, ToString::to_string),
        },
        d.mem().counters().n_reads,
        d.mem().counters().n_writes,
        d.mem().counters().n_unmapped,
        io.n_reads,
        io.n_writes,
        io.n_unmapped,
        ports.len(),
        ports.join(" "),
        foreign.join(", ")
    ));
    c.eq(
        "no access the DSP's views do not decode",
        (d.mem().counters().n_unmapped, io.n_unmapped),
        (0, 0),
    )?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for build in builds() {
        let name =
            format!("dsp_fabric {build}: the MCU none the wiser, the boot window, the copy table through the views");
        trials.push(trial::on_die(&name, build, false, move |c| one_build(build, c)));
    }
    trial::run_within_jobs(trials);
}
