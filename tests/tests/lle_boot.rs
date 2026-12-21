// SPDX-License-Identifier: MPL-2.0

//! The DSP's boot through LLE mode's device models, on the tested builds' dies. The MCU's `hw_conf_start_dsp`, through
//! the MCU's view, releases a bare Lead3 core (`ngfxe-cpu-c55x`) whose I/O goes through the DSP's view of the same
//! blocks (the RHEA dual view, `o = 2p`; the rig is `lle/mod.rs`). It runs its reset handler, `init` and `main`'s
//! initialisation to `main`'s first idle, past the DSPPLL lock the boot polls at port `4000h` on RH-20 (the lock back
//! after the programmed interval) and past the SIO-A and SCU idle flags every build polls (`8490h`, `8381h`), answered
//! by the devices, not the bare harness's rules. The CTSI is built as LLE mode builds it (its DSP half attached); the
//! ports no block declares log and latch. Then the first m2d record's interrupt (`first_m2d`).
//!
//! The trials hold counts, ports, addresses and the formula's agreement, never a value the firmware writes. An absent
//! die is a loud skip (`NGFXE_CACHE/dies`, default `%LOCALAPPDATA%\ngfxe\dies`).

#![allow(clippy::print_stderr)]

use ngfxe_tests::lle;

use lle::DspBus;
use ngfxe_cpu_c55x::{Config, Lead3, Step, int_line};
use ngfxe_device_bench::Recorder;
use ngfxe_emu_core::{ClockDomain, Ctx, Processor, ResetKind};
use ngfxe_ip_upp::clock::MASTER_HZ;
use ngfxe_ip_upp::mdi::sm::MdiSm;
use ngfxe_ip_upp::{dspmif, lead3mmi, mfi, pll, scu};
use ngfxe_node_upp::wiring;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;

/// The tested LLE builds, each with the die id `DSP_UPPIdR` answers and its UPP generation's `DSP_DMIfCtrlR2` start
/// value (`ngfxe_tests::builds::upp`).
fn builds() -> Vec<(&'static str, u16, u16)> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp()
        .into_iter()
        .map(|b| (b.name, b.upp_id, b.dmif_ctrl_r2))
        .collect()
}

/// The private pages' ports the first DSP generation's boot touches, each once: (page, port, reads, writes).
const CENSUS: [(usize, u16, u64, u64); 8] = [
    (0, 0x0801, 0, 1),
    (1, 0x1801, 0, 1),
    (1, 0x1802, 1, 0),
    (1, 0x1803, 0, 1),
    (1, 0x1804, 1, 0),
    (1, 0x1805, 0, 1),
    (2, 0x2802, 0, 1),
    (3, 0x3802, 0, 1),
];

/// Instructions a boot may run before it must reach its first idle (the bare harness's, `lead3::BOOT_BUDGET`).
const BUDGET: u64 = ngfxe_tests::lead3::BOOT_BUDGET;

/// What a build's boot and its v14 handler touch where its program differs from the families' (the checks hold every
/// other build to these: the DSP's id read once, SCUAR polled before `main`'s first idle, `TIFPFMSR1/2` read and
/// written once each on family B's code, the m2d ring's head compared with its tail in v14).
struct OwnBoot {
    /// Reads of the DSP's id (`DSP_UPPIdR`, port 5800h) before the first idle.
    id_reads: u64,
    /// Whether the boot reads SCUAR (port 8381h) before the first idle.
    scuar: bool,
    /// `TIFPFMSR1`'s reads and writes, then `TIFPFMSR2`'s, before the first idle.
    tif: (u64, u64, u64, u64),
    /// Whether v14's handler compares the m2d ring's head with its tail.
    m2d_compare: bool,
}

/// The 3100's two builds, each fact read from the build's own DSP code \[C:static: the descent over its die's DSP
/// image, its port census and its call graph\], and the 8310's, the 2300's, the 1100's and the 1600's, counted in this
/// trial \[C:run\].
const OWN_BOOTS: &[(&str, OwnBoot)] = &[
    // the 8310's 06.20: up to main's first idle no read of the id port, none of SCUAR and no access of TIFPFMSR1/2, and
    // v14 reads no m2d cursor, as on the 3100's 03.10
    (
        "nhm7-v0620",
        OwnBoot {
            id_reads: 0,
            scuar: false,
            tif: (0, 0, 0, 0),
            m2d_compare: false,
        },
    ),
    // the 2300's 8.11: as the 8310's, up to main's first idle no read of the id port, none of SCUAR and no access of
    // TIFPFMSR1/2, the first DSP generation's page ports each as the census says; v14 compares the m2d ring's head
    // with its tail, as 06.31's does
    (
        "rm4-v0811",
        OwnBoot {
            id_reads: 0,
            scuar: false,
            tif: (0, 0, 0, 0),
            m2d_compare: true,
        },
    ),
    // the 1100's 8.11: as the 2300's 8.11
    (
        "rh18-v0811",
        OwnBoot {
            id_reads: 0,
            scuar: false,
            tif: (0, 0, 0, 0),
            m2d_compare: true,
        },
    ),
    // the 1600's 07.02: its init reads the id port once and the boot polls SCUAR, as family B's do, but up to main's
    // first idle it touches neither TIFPFMSR1 nor TIFPFMSR2; v14 compares the m2d ring's head with its tail. (It also
    // writes PLLCR once and polls it, and the DSP's rate stays the same.)
    (
        "rh64-v0702",
        OwnBoot {
            id_reads: 1,
            scuar: true,
            tif: (0, 0, 0, 0),
            m2d_compare: true,
        },
    ),
    // 06.31: its init reads the id port once (0x831CAA, after the port 1 write and two NOPs). Its code names
    // TIFPFMSR1/2 (7800h, 7801h) as no port (7800h only as a bit-field mask, 0x436F44). Main's six calls before its
    // loop (0x831ABA to 0x831B12) reach none of its 31 SCUAR reads and no indirect call, where the fourth of RM-37
    // 03.10's (0x83DA7F) and of RH-20 04.08's (0x84B815) holds the boot's two SCUAR polls. v14 (0x019EB8) compares
    // *(#61F4h) with *(#61F5h) at 0x019EE4.
    (
        "rh19-v0631",
        OwnBoot {
            id_reads: 1,
            scuar: false,
            tif: (0, 0, 0, 0),
            m2d_compare: true,
        },
    ),
    // 03.10: no instruction of its code names 5800h; its init (0x831A81) goes from the port 1 write straight to port
    // 8024's, where 06.31's reads the id port. TIFPFMSR1/2 as 06.31's (7800h only as the mask at 0x436D7B). Main's six
    // calls before its loop (0x8318A9 to 0x831901) reach none of its 31 SCUAR reads and no indirect call. v14
    // (0x019E32) reads no m2d cursor.
    (
        "rh19-v0310",
        OwnBoot {
            id_reads: 0,
            scuar: false,
            tif: (0, 0, 0, 0),
            m2d_compare: false,
        },
    ),
];

/// `build`'s own boot, where its program differs from the families'.
fn own_boot(build: &str) -> Option<&'static OwnBoot> {
    OWN_BOOTS.iter().find(|(b, _)| *b == build).map(|(_, o)| o)
}

/// How the boot ended.
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// The core idled (ICR's CPU domain set).
    Idle,
    /// A stop of the unknown-access policy.
    Stopped(String),
    /// The budget ran out.
    Budget,
    /// DSPMIF held the DSP.
    Held,
}

fn boot(build: &str, asic: u16, r2: u16, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    // the boot window holds the die's vector table as the MCU's start copies it
    let mut bus = DspBus::die(build, &nor, asic);
    let mut core: Lead3<DspBus> = Lead3::new(Config::lead3());
    c.ok("held from power-on", bus.rig.d.dspmif.dsp_nets().unwrap().hold)?;
    for (off, v) in [
        (lead3mmi::CR, 0),
        (lead3mmi::ACR0, 2),
        (lead3mmi::ACR1, 2),
        (lead3mmi::ACR2, 0),
        (lead3mmi::ACR3, 0),
    ] {
        bus.rig.mcu_write(lead3mmi::BASE + off, v);
    }
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL2, 0);
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL2, r2);
    c.ok("still held before R1", bus.rig.d.dspmif.dsp_nets().unwrap().hold)?;
    bus.rig.mcu_write(dspmif::BASE + dspmif::CTRL1, dspmif::START);
    c.ok(
        "released by the 0x0AA9 start",
        !bus.rig.d.dspmif.dsp_nets().unwrap().hold,
    )?;
    // agent 1 in miniature: the nets, the step, the device phase
    let (mut seen, mut rates) = (0u64, 0u32);
    let end = loop {
        let nets = bus.rig.d.dspmif.dsp_nets().unwrap();
        if nets.resets != seen {
            core.reset(ResetKind::PowerOn);
            seen = nets.resets;
        }
        if nets.hold {
            break End::Held;
        }
        if core.instret() >= BUDGET {
            break End::Budget;
        }
        match core.step(&mut bus) {
            Step::Ran => {}
            Step::Idle => break End::Idle,
            Step::Stopped => break End::Stopped(core.stopped().map(ToString::to_string).unwrap_or_default()),
        }
        let now = core.local();
        rates += u32::from(bus.rig.settle(now, &mut core));
    };
    let r = &mut bus.rig;
    // the ports no block in the rig declares, for the report
    let loose: Vec<String> = r.loose.keys().map(|p| format!("{p:04X}")).collect();
    eprintln!(
        "{build}: {:?} at {} instructions, {} cycles; {} rate change(s); ports no block declares ({}): {}",
        end,
        core.instret(),
        core.cycles(),
        rates,
        loose.len(),
        loose.join(" ")
    );
    c.eq("the boot ends at main's first idle", end, End::Idle)?;
    c.ok(
        "the first I/O access writes RHEA_CMR",
        r.io.first() == Some(&(0x0000, true, r.io[0].2)),
    )?;
    c.eq("RHEA_CMR written once, by the DSP", r.d.rhea.n_wr[0], [0, 1])?;
    c.ok("ICR written (the idle routine)", r.d.rhea.n_wr[1][1] >= 1)?;
    let mif = r.d.dspmif.lle.as_deref().unwrap();
    c.eq("the reset handler's four R3 writes", mif.n_wr[3], 4)?;
    let own = own_boot(build);
    c.eq("the DSP's id read", mif.n_rd[0], own.map_or(1, |o| o.id_reads))?;
    c.eq("no reset pulse, one release", (mif.resets, mif.releases), (0, 1))?;
    // the idle flags the boot polls: answered by the devices
    c.eq(
        "SCUAR read by the DSP (port 8381h)",
        r.d.scu.latches.counts("SCUAR").unwrap()[1] >= 1,
        own.is_none_or(|o| o.scuar),
    )?;
    c.ok(
        "MFISIOAAR read by the DSP (port 8490h)",
        r.d.mfi.latches.counts("MFISIOAAR").unwrap()[1] >= 1,
    )?;
    c.eq(
        "the idle flag's value",
        r.d.mfi.latches.value(mfi::SIOAAR).unwrap() & mfi::SIOA_IDLE,
        mfi::SIOA_IDLE,
    )?;
    c.eq(
        "SCU's idle flag",
        r.d.scu.latches.value(2).unwrap() & scu::AR_IDLE,
        scu::AR_IDLE,
    )?;
    // every register of the named-latch blocks the boot reaches is named
    for (name, u) in [
        ("CODER", r.d.coder.latches.unnamed),
        ("SCU", r.d.scu.latches.unnamed),
        ("RxM", r.d.rxm.latches.unnamed),
        ("MFI", r.d.mfi.latches.unnamed),
        ("CDMA", r.d.cdma.latches.unnamed),
    ] {
        c.eq(&format!("{name}: no unnamed access"), u, [0; 4])?;
    }
    // the first DSP generation's census (the later generation writes page 3's port twice)
    let first_generation = ngfxe_tests::builds()
        .get(build)
        .is_some_and(|b| b.first_dsp_generation());
    let census: &[(usize, u16, u64, u64)] = if first_generation { &CENSUS } else { &[] };
    for &(k, port, reads, writes) in census {
        let n = r.d.pages[k].counts(port).unwrap();
        c.eq(&format!("port {port:04X}"), (n[1], n[3]), (reads, writes))?;
    }
    let dsppll = r.d.pll[0].lle.as_deref().unwrap();
    if ngfxe_tests::builds::upp::family_of(build) == Some(ngfxe_tests::builds::upp::ProgramFamily::A) {
        // init's PLL write and its two polls, answered by the model: LOCK down after the write, back after the settle
        c.eq("the DSP's PLLCR write", dsppll.n_dsp_writes, 1)?;
        c.ok("a read saw LOCK clear", dsppll.n_dsp_unlocked_reads >= 1)?;
        c.ok(
            "a later read saw it set",
            dsppll.n_dsp_reads > dsppll.n_dsp_unlocked_reads,
        )?;
        c.ok("a rated lock", dsppll.locks_rated >= 1)?;
        let v = r.d.pll[0].pllcr;
        let formula = ClockDomain::new(
            MASTER_HZ * (u64::from(pll::pllcr_div(v)) + 1),
            u64::from(lle::REF_HZ) * u64::from(pll::pllcr_mult(v)),
        );
        c.eq(
            "the domain is the formula's over the latched fields",
            r.d.pll[0].dsp_domain(MASTER_HZ),
            formula,
        )?;
        let clk = core.clock();
        c.eq(
            "the core runs at it",
            ClockDomain::new(clk.num, clk.den).map(|d| d.ratio()),
            formula.map(|d| d.ratio()),
        )?;
        c.eq("rate changes", rates, 1)?;
        eprintln!(
            "{build}: the DSP domain from the formula: {:?} Hz; PLLCR read {} times by the DSP, {} with LOCK clear",
            dsppll.rate_hz(),
            dsppll.n_dsp_reads,
            dsppll.n_dsp_unlocked_reads
        );
        c.eq("init's MMI_ACR1 write", r.d.mmi.lle.as_deref().unwrap().n_wr[4], 1)?;
        c.eq("init's R2 read-modify-write", (mif.n_rd[2], mif.n_wr[2]), (1, 1))?;
        c.ok(
            "MCUPLL +0x026 reached (port 4813h)",
            r.d.pll[1].lle.as_deref().unwrap().n_dsp_other >= 1,
        )?;
    } else if first_generation {
        // family B's boot and the 7250i's (the first DSP generation's code); the later generation's touches DSPPLL and
        // the test interface on its own terms, not read. What holds on every one of them is the clock: the DSP's rate
        // never changes (RM-37's code leaves DSPPLL alone; the 1600's 07.02 writes PLLCR once and polls it, and the
        // rate stays the same)
        eprintln!(
            "{build}: PLLCR written {} time(s) and read {} time(s) by the DSP",
            dsppll.n_dsp_writes, dsppll.n_dsp_reads
        );
        let t = r.d.testif.lle.as_deref().unwrap();
        c.eq(
            "TIFPFMSR1/2 read and written (family B's: once each)",
            (t.n_rd[0], t.n_wr[0], t.n_rd[1], t.n_wr[1]),
            own.map_or((1, 1, 1, 1), |o| o.tif),
        )?;
        c.eq("no rate change: the DSP's clock stays as the MCU set it", rates, 0)?;
    }
    let sti = r.d.sti.decoder().unwrap();
    eprintln!(
        "{build}: STI trace on the boot: {} well-formed message(s), {} malformed",
        sti.well_formed,
        sti.empty + sti.orphans
    );
    c.ok(
        "no LATCH announcement",
        r.lines().iter().all(|l| !l.starts_with("LATCH")),
    )?;
    // The first d2m post and the first RET write need no interrupt, and both come before the first idle
    let (d2m_head, d2m_tail) = (bus.word(bus.mdi.cursors + 2), bus.word(bus.mdi.cursors + 3));
    eprintln!("{build}: at the first idle the d2m head is {d2m_head}, its tail {d2m_tail}");
    c.ok("the first d2m post: the d2m head moved", d2m_head != d2m_tail)?;
    // its ISI header's words, for the report
    let hdr: Vec<String> = (0..5)
        .map(|k| format!("{:04X}", bus.word(bus.mdi.d2m + u32::from(d2m_tail) + k)))
        .collect();
    eprintln!("{build}: the first d2m record's header words: {}", hdr.join(" "));
    // RETHR and RETLR (ports 0x8020, 0x8021), the CTSI's: its DSP half counts the DSP's writes of RET
    c.ok(
        "the first RET write: RETHR and RETLR written",
        bus.rig.d.ctsi.n_ret_dsp_writes >= 2,
    )?;
    first_m2d(build, &mut core, &mut bus, c)
}

/// The first m2d record's interrupt (v14 gates it): the harness posts a record into the m2d ring as the MCU does (its
/// head cursor moved, no register written), and the m2d state machine (`ngfxe_ip_upp::mdi::sm`) raises `0x428` once.
/// Delivered to the CTSI, the source pends in `IIDR5` bit 0, the boot's group-5 masks leave it unmasked, and the
/// routes (`ngfxe_node_upp::lle::rhea::DSP_ROUTES`) drive v14's line. The idle DSP takes v14, whose handler reads
/// `CTSIIIDR5`, masks the source in its group-5 mask (which drops the line; the source stays pending, not
/// acknowledged) and compares the ring's two cursors: the chain read statically from the code, run through both
/// blocks' models. The record itself is the main loop's m2d reader's.
fn first_m2d(build: &str, core: &mut Lead3<DspBus>, bus: &mut DspBus, c: &mut Checks) -> Result<(), Failed> {
    // the MDI where the die's program lays it out (the first layout)
    let w = bus.mdi;
    let (head, tail) = (bus.word(w.cursors), bus.word(w.cursors + 1));
    c.eq("the m2d ring empty at the first idle", head, tail)?;
    c.ok("v14 enabled in IER0", core.regs().ier[0] & (1 << 14) != 0)?;
    c.eq("no line asserted at the first idle", bus.rig.dsp_lines().0, 0)?;
    let mut sm = MdiSm::new(wiring::mdi_sm().with_layout(w.layout), &bus.api_ram());
    // a 5-element record (its content is not the handler's business), then the head moved: the MCU's whole post
    for k in 0..5u16 {
        bus.put(w.m2d + u32::from((head + k) % w.layout.m2d_slots), 0x5A00 | k);
    }
    bus.put(w.cursors, (head + 5) % w.layout.m2d_slots);
    let (mut cx, mut fab) = (Ctx::new("m2d"), Recorder::default());
    sm.look(&bus.api_ram(), &mut cx.fx);
    sm.look(&bus.api_ram(), &mut cx.fx);
    cx.drain(&mut fab);
    c.eq(
        "one raise of 0x428 for the post",
        &fab.raised(),
        &vec![wiring::MDI_SM.m2d.0],
    )?;
    // the fabric's delivery to the CTSI's DSP half
    for n in fab.raised() {
        bus.rig.d.ctsi.raise_source(u32::from(n)).map_err(fail)?;
    }
    c.eq("pending in IIDR5 bit 0", bus.rig.d.ctsi.pending_of(4) & 1, 1)?;
    let v14 = int_line(14).unwrap().0;
    c.eq("routed to v14's line alone", bus.rig.dsp_lines().0, v14)?;
    let (reads0, cur0) = (bus.rig.d.ctsi.dsp_half().unwrap().n_dsp_reads, bus.cursor_reads);
    core.set_irq_inputs(bus.rig.dsp_lines());
    let (mut dropped, mut steps) = (false, 0u64);
    let end = loop {
        if steps > 200_000 {
            break End::Budget;
        }
        match core.step(bus) {
            Step::Ran => {}
            Step::Idle if dropped => break End::Idle,
            Step::Idle => {}
            Step::Stopped => break End::Stopped(core.stopped().map(ToString::to_string).unwrap_or_default()),
        }
        steps += 1;
        let now = core.local();
        bus.rig.settle(now, core);
        // the lines follow the CTSI's requests: the handler's mask drops v14's
        let lines = bus.rig.dsp_lines();
        dropped |= lines.0 & v14 == 0;
        core.set_irq_inputs(lines);
    };
    eprintln!("{build}: v14 taken and its line dropped within {steps} steps, then {end:?}");
    c.ok("v14's line dropped", dropped)?;
    // the handler's mask, the source left pending
    let pending = bus.rig.d.ctsi.pending_of(4) & 1;
    let masked = bus.rig.d.ctsi.dsp_half().unwrap().mask[4] & 1;
    eprintln!("{build}: after v14, IIDR5 bit 0 is {pending}, the DSP's mask of it {masked}");
    c.eq(
        "the source masked by the handler, still pending",
        (pending, masked),
        (1, 1),
    )?;
    c.ok(
        "its handler read the CTSI",
        bus.rig.d.ctsi.dsp_half().unwrap().n_dsp_reads > reads0,
    )?;
    c.eq("back to its idle", end, End::Idle)?;
    c.eq(
        "and compared the m2d head with the tail",
        bus.cursor_reads[0] > cur0[0] && bus.cursor_reads[1] > cur0[1],
        own_boot(build).is_none_or(|o| o.m2d_compare),
    )?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for (build, asic, r2) in builds() {
        let name = format!(
            "lle_boot {build}: the MCU's start, the DSP's boot through the devices to main's idle, v14 on an m2d post"
        );
        trials.push(trial::on_die(&name, build, false, move |c| boot(build, asic, r2, c)));
    }
    trial::run(trials);
}
