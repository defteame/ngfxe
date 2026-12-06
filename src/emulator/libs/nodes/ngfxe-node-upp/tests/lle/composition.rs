// SPDX-License-Identifier: MPL-2.0

//! LLE mode's blocks and sections, agent 1's start and posts, `--dsp shadow`, the stub mode and a step observer.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// The later DSP generation's d2m head, its ring of 500 before it.
const LATER_D2M_HEAD: u32 = 0x62F0;

/// LLE mode composes its blocks (in the MCU's map and on the RHEA bus), agent 1 held, and its sections, keeping every
/// HLE-mode section but the HLE's `dsp`.
#[test]
fn lle_mode_composes_its_blocks_and_its_sections() {
    let bf = facts(BOARD);
    let n = node(&bf, &lle_options(), false);
    let f = n.fab();
    for (name, base, dev) in [
        ("RHEA", 0x0600_0000, id::LLE_RHEA),
        ("CODER", 0x0601_0300, id::LLE_CODER),
        ("RxM", 0x0601_0600, id::LLE_RXM),
        ("SCU", 0x0601_0700, id::LLE_SCU),
        ("MFI", 0x0601_0900, id::LLE_MFI),
        ("CDMA", 0x0601_1000, id::LLE_CDMA),
    ] {
        let r = f.view().region(f.view().region_named(name).unwrap()).unwrap();
        assert_eq!((r.base, r.dev), (base, Some(dev)), "{name}");
    }
    assert_eq!(f.devs().scratch().len(), 2, "BIF and GPRSCIP stay scratch");
    let bus = n.rhea().unwrap();
    for (k, p) in [0x0800u16, 0x2800, 0x3800].iter().enumerate() {
        let b = bus.blocks.iter().find(|b| b.name == lle::PAGE_NAMES[k]).unwrap();
        assert_eq!((b.port, b.mcu), (*p, false));
    }
    // the megacell's DMA in the page 0x1800's place
    let b = bus.blocks.iter().find(|b| b.name == lle::DMA_NAME).unwrap();
    assert_eq!((b.port, b.mcu), (0x1800, false));
    // TESTIF's DSP side (this board wires TESTIF)
    assert!(f.devs().stwire().unwrap().testif.lle.is_some());
    assert_eq!(n.agents().len(), 2);
    assert!(n.agents()[1].gate().holds(GateReasons::HOLD), "held from power-on");
    let hle = names(&support::node(BOARD, MCU_PC));
    let lle = names(&n);
    for s in &hle {
        assert!(*s == "dsp" || lle.contains(s), "{s} kept");
    }
    assert!(!lle.iter().any(|s| s == "dsp"));
    let added: Vec<&str> = lle.iter().filter(|s| !hle.contains(s)).map(String::as_str).collect();
    assert_eq!(
        added,
        [
            "upp.ctsi.dsp",
            "upp.pll.DSPPLL.lle",
            "upp.pll.MCUPLL.lle",
            "upp.pll.ACCPLL.lle",
            "upp.testif.lle",
            "upp.sti.lle",
            "upp.accif.lle",
            "upp.lead3mmi.lle",
            "upp.dspmif.lle",
            "upp.rhea",
            "upp.coder.lle",
            "upp.rxm.lle",
            "upp.scu.lle",
            "upp.mfi.lle",
            "upp.cdma.lle",
            "lead3.rhea",
            "lead3.page.0800",
            "lead3.dma",
            "lead3.page.2800",
            "lead3.page.3800",
            // the coder's fire-code unit
            "upp.coder.unit",
            "upp.mfi.rx",
            "mfi.air",
            // the MFI's FSMs and transmit side; with the network on, the cell's air on the receive path
            "upp.mfi.fsm",
            "upp.mfi.tx",
            "mfi.cell",
            // the RF front end: the board's RF die, the UEM's DBUS target, the wires
            "rf.helgo",
            "upp.uem.dbus",
            "upp.rf.net",
            // the UIF's codec interface
            "upp.uif.codec",
            "mdi.sm",
            "mdi.irq",
            "lead3.space",
            "lead3.io",
            "lead3",
            "lead3.agent",
            // the burst front end beside `net`
            "net.air",
        ],
        "LLE mode's own sections, in their places"
    );
    // with the network off, no cell's air
    let off = node_off(&bf, &lle_options(), false);
    let off_names = names(&off);
    assert!(off.fab().devs().lle().unwrap().cell.is_none());
    let has = |s: &str| off_names.iter().any(|n| n == s);
    assert!(!has("mfi.cell") && !has("net.air"));
    assert!(has("upp.mfi.fsm"));
    // HLE mode builds none of it
    let h = support::node(BOARD, MCU_PC);
    assert!(h.lle().is_none() && h.fab().devs().lle().is_none() && h.agents().len() == 1);
}

/// LLE mode on the default map (`MemoryMap::Hle`), which has no DSP views, is refused.
#[test]
fn lle_mode_needs_the_one_fabric() {
    let bf = facts(BOARD);
    let o = UppOptions {
        dsp: DspSetup::Lle,
        ..UppOptions::default()
    };
    let die = vec![0xFFu8; bf.flash_bytes as usize].into_boxed_slice();
    let e = UppNode::build(
        &bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &o,
        Quiet::on(),
        LaidMedia::one(NOR, die),
        BootState::at(MCU_PC),
        &Accel::default(),
    )
    .err()
    .unwrap();
    assert!(e.0.contains("one fabric"), "{}", e.0);
}

/// Agent 1 is held until the MCU's start, then fetches its reset vector through the boot window's alias and runs the
/// flash handler to the `IDLE` that gates it. A UPP reset holds it and pulses its reset.
#[test]
fn the_start_releases_agent_1_to_its_idle() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    assert_eq!(steps(&mut n, 10), RunExit::Gated);
    assert_eq!(n.lle().unwrap().agent.core().instret(), 0, "held: nothing ran");
    start(&mut n);
    assert!(n.agents()[1].gate().is_open(), "released by R1 <- 0x0AA9");
    assert_eq!(n.agents()[1].local, now(&n), "from the node's time");
    let exit = steps(&mut n, 200);
    let a = &n.lle().unwrap().agent;
    assert_eq!(exit, RunExit::Gated);
    assert!(a.gate().holds(GateReasons::IDLE), "{:?}", a.gate());
    assert_eq!(a.core().regs().pc, program(false).1, "past the IDLE");
    let rhea = &n.fab().devs().lle().unwrap().rhea;
    assert_eq!(
        (rhea.icr(), rhea.n_wr[1]),
        (1, [0, 1]),
        "RHEA_ICR written once, by the DSP"
    );
    assert!(!n.agents()[1].gate().is_open());
    assert!(n.lle().unwrap().first_idle.is_some());
    // a UPP reset: DSPMIF's hold and reset pulse, sampled at the next device phase
    {
        let f = n.fab_mut();
        let mut cx = core::mem::replace(f.ctx_mut(), ngfxe_emu_core::Ctx::new("reset"));
        ngfxe_emu_bus::Device::reset(f.devs_mut().dspmif_mut(), ngfxe_emu_core::ResetKind::PowerOn, &mut cx);
        *f.ctx_mut() = cx;
    }
    let t = now(&n);
    n.device_phase(t);
    let a = &n.lle().unwrap().agent;
    assert!(a.gate().holds(GateReasons::HOLD));
    assert!(!a.gate().holds(GateReasons::IDLE), "the reset ended the IDLE");
    assert_eq!(a.stats().resets, 1);
    // started again: back to the IDLE
    start(&mut n);
    assert_eq!(steps(&mut n, 200), RunExit::Gated);
    assert_eq!(n.lle().unwrap().agent.stats().idles, 2);
}

/// In DR4T version 2 the DSP's accesses carry the DSP's master and the MCU's addresses (a port at the MCU's byte
/// offset, `o = 2p`). The tap decodes its post (the `--dsp-log` line) and raises `0x405` for the MCU; the transcript
/// holds the record and the raise.
#[test]
fn the_dsp_s_post_reaches_the_trace_the_log_the_mcu_and_the_transcript() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), true);
    n.open_trace(&Header::v2(1, 2));
    n.record_mdi_transcript(&mdit::Header {
        mode: mdit::Mode::Lle,
        firmware: 7,
    });
    start(&mut n);
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    // the trace
    let mut bytes = Vec::new();
    n.drain_trace(|b| bytes.extend_from_slice(b));
    let recs: Vec<trace::TraceRec> = bytes[trace::RECORD_BYTES..]
        .chunks(trace::RECORD_BYTES_V2)
        .map(|c| trace::decode_v2(c).unwrap())
        .filter(|r| r.master == MasterId(2))
        .collect();
    assert!(
        recs.iter()
            .any(|r| r.is_write && r.addr == 0x0600_0002 && r.value == 1 && r.tag == trace::tag::MMIO),
        "RHEA_ICR at the MCU's 0x06000002"
    );
    let api: Vec<(u32, u32)> = recs
        .iter()
        .filter(|r| r.tag == trace::tag::MEM)
        .map(|r| (r.addr, r.value))
        .collect();
    assert_eq!(api.len(), RECORD.len() + 1);
    assert_eq!(
        api[0],
        (0x0500_01F4, u32::from(RECORD[0])),
        "the d2m ring's first element"
    );
    assert_eq!(*api.last().unwrap(), (0x0500_03EC, 5), "the d2m head");
    // the tap's line and the MCU's interrupt
    let mut lines = Vec::new();
    n.take_diags(&mut lines);
    let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
    assert!(
        text.iter()
            .any(|l| l.contains("DSP d2m @") && l.contains("DA/01 len=4 obj=00<-00:")),
        "{text:?}"
    );
    let l = n.fab().devs().lle().unwrap();
    assert_eq!((l.irq.n_runs > 0, l.irq.n_d2m, l.irq.n_m2d), (true, 1, 0));
    assert_eq!(n.mdi_tap_counts().unwrap().0, [0, 1]);
    // the transcript
    let mut file = Vec::new();
    let items = n.drain_mdi_transcript(|b| file.extend_from_slice(b));
    let (h, t) = mdit::decode(&file).unwrap();
    assert_eq!((h.mode, h.firmware, items), (mdit::Mode::Lle, 7, 2));
    match (&t.items[0], &t.items[1]) {
        (Item::Record(r), Item::Irq { net, .. }) => {
            assert_eq!((r.dir, r.bytes.len(), *net), (Dir::D2m, 10, 0x405));
        }
        other => panic!("{other:?}"),
    }
}

/// A d2m head after a ring of 500 (data word `0x62F0`, MCU `+0x5E0`) is heard (the tap's line, `0x405`) when the
/// build's mailbox layout says so, and not in the first layout.
#[test]
fn the_later_layout_s_post_is_heard_at_its_own_cursors() {
    let bf = facts(BOARD);
    let later = UppOptions {
        mailbox: Some(ngfxe_desc::MailboxLayout {
            m2d_slots: 250,
            d2m_slots: 500,
            cursors: 0x5DC,
            frame_counter: 0x844,
            window: 0x9E4,
        }),
        ..lle_options()
    };
    let (p, _) = program_heading(true, LATER_D2M_HEAD);
    let mut n = node_laid(&bf, &later, &p);
    n.open_trace(&Header::v2(1, 2));
    start(&mut n);
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    let mut bytes = Vec::new();
    n.drain_trace(|b| bytes.extend_from_slice(b));
    let head: Vec<(u32, u32)> = bytes[trace::RECORD_BYTES..]
        .chunks(trace::RECORD_BYTES_V2)
        .map(|c| trace::decode_v2(c).unwrap())
        .filter(|r| r.master == MasterId(2) && r.tag == trace::tag::MEM)
        .map(|r| (r.addr, r.value))
        .collect();
    assert_eq!(head.last(), Some(&(0x0500_05E0, 5)), "the later d2m head");
    let mut lines = Vec::new();
    n.take_diags(&mut lines);
    assert!(
        lines
            .iter()
            .map(ToString::to_string)
            .any(|l| l.contains("DSP d2m @") && l.contains("DA/01 len=4")),
        "the tap's line"
    );
    let l = n.fab().devs().lle().unwrap();
    assert_eq!((l.irq.n_d2m, l.irq.n_m2d), (1, 0), "0x405 at the later cursors");
    assert_eq!(n.mdi_tap_counts().unwrap().0, [0, 1]);
    // the first layout: there the head is a ring element, and nothing is heard
    let mut n = node_laid(&bf, &lle_options(), &p);
    start(&mut n);
    assert_eq!(steps(&mut n, 400), RunExit::Gated);
    let l = n.fab().devs().lle().unwrap();
    assert_eq!((l.irq.n_d2m, l.irq.n_m2d), (0, 0), "the silence");
    assert_eq!(n.mdi_tap_counts().unwrap().0, [0, 0]);
}

/// `--dsp shadow` runs LLE mode's machine, section for section. Its slot hears the start and the DSP's first record;
/// once the predictor has booted (100 ms after the start \[S\]) the comparator pairs the two first records in the
/// DevSync window, no field differing.
#[test]
fn shadow_is_lle_modes_machine_and_its_slot_pairs_the_first_record() {
    let bf = facts(BOARD);
    let so = UppOptions {
        dsp: DspSetup::Shadow,
        ..lle_options()
    };
    let (mut l, mut s) = (node(&bf, &lle_options(), true), node(&bf, &so, true));
    for n in [&mut l, &mut s] {
        start(n);
        assert_eq!(steps(n, 400), RunExit::Gated);
    }
    assert_eq!(names(&l), names(&s), "LLE mode's registry");
    assert!(
        sections_of(&mut l) == sections_of(&mut s),
        "the machine is LLE mode's, byte for byte"
    );
    let slot = s.fab().devs().dsp().shadow().unwrap();
    assert_eq!(slot.predictor.hle().arms, 1, "the start heard");
    let first = slot.cmp.counts(0);
    assert_eq!(
        (first.actual, first.predicted),
        (1, 0),
        "the DSP's record, the predictor still booting"
    );
    let t = Time(now(&s).0 + 200 * 26_000 * TPS);
    s.device_phase_forced(t);
    let slot = s.fab().devs().dsp().shadow().unwrap();
    let c = slot.cmp.counts(0);
    assert_eq!((c.predicted, c.paired, c.mismatched, c.out_of_window), (1, 1, 0, 0));
    assert!(c.skew.is_some_and(|(lo, _)| lo < 0), "the DSP first: {:?}", c.skew);
    let mut r = String::new();
    s.write_dsp_report(&mut r).unwrap();
    assert!(r.contains("dsp-shadow  predicted 1, posted 1; paired 1"), "{r}");
    assert!(r.contains("1 release(s), 1 announcement(s)"), "{r}");
}

/// `hw_conf_start_dsp`'s second mode: the same start runs a stub the MCU copies into the boot window in place of the
/// vector table. Power off gates the DSP (`POWER`); power back without a UPP reset lets it run on.
#[test]
fn the_stub_mode_runs_the_stub_and_the_power_gates_it() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    // untimed: DSPPLL unprogrammed, so the count below is at the core's default 130 MHz
    n.set_dsp_timing(DspTiming::NONE);
    // rings ready, so the start releases it (LLE mode's reading (a))
    rings_ready(&mut n);
    let mut stub = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut stub, "0100101E 0LLLLLLL", &[(b'L', 0x7E)], None);
    for (k, b) in stub.iter().enumerate() {
        n.fab_mut().write(By::Cpu(MCU_PC), 1, BOOT + k as u32, u32::from(*b));
    }
    n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 2, 0x0AA9);
    let t = now(&n);
    n.device_phase(t);
    assert_eq!(steps(&mut n, 50), RunExit::Limit);
    let a = &n.lle().unwrap().agent;
    assert_eq!(a.core().regs().pc, 0x00FF_FF04, "in the stub, in the window");
    let ran = a.core().instret();
    assert!(ran > 20, "{ran}: a branch a few cycles, 250 cycles in 50 steps");
    assert_eq!(n.lle().unwrap().first_idle, None);
    // power off: gated, nothing runs
    n.fab_mut().power_mut().on = false;
    let t = now(&n);
    n.device_phase(t);
    assert!(n.agents()[1].gate().holds(GateReasons::POWER));
    assert_eq!(steps(&mut n, 20), RunExit::Gated);
    assert_eq!(n.lle().unwrap().agent.core().instret(), ran);
    // power back: it runs on, with no reset pulse without a UPP reset
    n.fab_mut().power_mut().on = true;
    let t = now(&n);
    n.device_phase(t);
    assert_eq!(steps(&mut n, 20), RunExit::Limit);
    assert!(n.lle().unwrap().agent.core().instret() > ran);
    assert_eq!(n.lle().unwrap().agent.stats().resets, 0);
}

/// The sections carry agent 1 mid-boot: a twin loaded from them ends in the same sections.
#[test]
fn the_sections_carry_agent_1_mid_run() {
    let bf = facts(BOARD);
    let mut a = node(&bf, &lle_options(), true);
    start(&mut a);
    let _ = steps(&mut a, 1);
    assert!(a.agents()[1].gate().is_open(), "mid-run");
    let mut b = node(&bf, &lle_options(), true);
    carry(&mut a, &mut b);
    assert_eq!(b.agents()[1].gate(), a.agents()[1].gate());
    let (ra, rb) = (steps(&mut a, 400), steps(&mut b, 400));
    assert_eq!((ra, rb), (RunExit::Gated, RunExit::Gated));
    assert_eq!(sections_of(&mut a), sections_of(&mut b));
}

/// One step as a step observer saw it: how it ended, the entry, the bundle's address, the accesses.
type SeenStep = (lle::DspStep, Option<(u8, u32)>, Option<u32>, Vec<DspAccess>);

/// What the step observer saw.
#[derive(Default)]
struct Seen {
    /// Per step.
    steps: Vec<SeenStep>,
    /// The program bytes at the first bundle, read through the fabric with nothing counted.
    first_window: Vec<u8>,
}

struct Watch(std::sync::Arc<std::sync::Mutex<Seen>>);

impl lle::DspObserver<ngfxe_node_upp::fabric::Fab> for Watch {
    fn step(
        &mut self,
        core: &ngfxe_cpu_c55x::Lead3<ngfxe_node_upp::fabric::Fab>,
        fab: &ngfxe_node_upp::fabric::Fab,
        accesses: &[DspAccess],
        how: lle::DspStep,
    ) {
        let mut s = self.0.lock().unwrap();
        let last = core.last();
        if s.first_window.is_empty()
            && let Some(pc) = last.bundle
        {
            let mut w = [0u8; 8];
            let n = fab.dsp_peek_program(pc, &mut w);
            s.first_window = w[..n].to_vec();
        }
        s.steps.push((how, last.entry, last.bundle, accesses.to_vec()));
    }
}

/// A step observer (`lle::DspObserver`) sees each step of agent 1 (the vector fetch, every bundle to the `IDLE`, the
/// accesses in bus order), reads the program bytes with nothing counted, and changes nothing.
#[test]
fn a_step_observer_sees_each_step_and_changes_nothing() {
    let bf = facts(BOARD);
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Seen::default()));
    let (mut a, mut b) = (node(&bf, &lle_options(), true), node(&bf, &lle_options(), true));
    assert!(
        a.observe_dsp(Some(Box::new(Watch(std::sync::Arc::clone(&seen)))))
            .is_none()
    );
    let fetched_before = a.fab().dsp_fabric().unwrap().mem().counters().n_reads;
    for x in [&mut a, &mut b] {
        start(x);
        assert_eq!(steps(x, 400), RunExit::Gated);
    }
    assert!(a.observe_dsp(None).is_some(), "the observer handed back");
    assert_eq!(
        sections_of(&mut a),
        sections_of(&mut b),
        "the observed run is the unobserved one"
    );
    let s = seen.lock().unwrap();
    let instret = a.lle().unwrap().agent.core().instret();
    let ran = s.steps.iter().filter(|x| x.0 == lle::DspStep::Ran).count() as u64;
    assert_eq!(
        (ran, s.steps.last().map(|x| x.0)),
        (instret, Some(lle::DspStep::Idle)),
        "every bundle (no pair in the program), then the IDLE that gates the core"
    );
    assert_eq!(s.steps[0].1.map(|e| e.0), Some(0), "the reset vector's fetch");
    assert_eq!(s.steps[0].2, Some(CODE), "with the handler's first bundle");
    assert_eq!(
        s.first_window,
        program(true).0[..8],
        "the program bytes, through the fabric"
    );
    let acc: Vec<DspAccess> = s.steps.iter().flat_map(|x| x.3.iter().copied()).collect();
    assert_eq!(
        acc.first(),
        Some(&DspAccess {
            kind: DspAccessKind::IoWrite,
            addr: 1,
            value: 1
        }),
        "RHEA_ICR, the port"
    );
    let posted: Vec<(u32, u16)> = acc
        .iter()
        .filter(|x| x.kind == DspAccessKind::DataWrite)
        .map(|x| (x.addr, x.value))
        .collect();
    let mut want: Vec<(u32, u16)> = RECORD
        .iter()
        .enumerate()
        .map(|(k, w)| (D2M_RING + k as u32, *w))
        .collect();
    want.push((D2M_HEAD, RECORD.len() as u16));
    assert_eq!(posted, want, "the post's API RAM writes, in order");
    // the program read counted nothing: only the data reads count
    let reads = acc.iter().filter(|x| x.kind == DspAccessKind::DataRead).count() as u64;
    assert_eq!(
        a.fab().dsp_fabric().unwrap().mem().counters().n_reads - fetched_before,
        reads
    );
}
