// SPDX-License-Identifier: MPL-2.0

//! The MCU's and the DSP's translators, checked against the interpreted node.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// BRAIN's base (`ngfxe_ip_upp::brain`), the LCD's command and data registers (`UIFLCDCR`, `UIFLCDTDR`).
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
const BRAIN: u32 = 0x0610_0000;

#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
const LCDCR: u32 = 0x0601_041A;

#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
const LCDTDR: u32 = 0x0601_041C;

/// A node whose MCU runs `prog` (at PDRAM + 0x1000) while BRAIN's channel 0 sends `units` bytes of a frame at PDRAM +
/// 0x2000 (another page) to the LCD, paced by the transmitter; the MCU translated (blocks made at the second meeting,
/// on the machine's thread) or interpreted.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn refreshing(prog: &[u32], units: u16, xlat: bool) -> UppNode {
    refreshing_beside(None, prog, units, xlat)
}

/// [`refreshing`] with the DSP running `code` (as for [`running_mcu`]).
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn refreshing_beside(code: Option<&[u8]>, prog: &[u32], units: u16, xlat: bool) -> UppNode {
    use ngfxe_node_upp::mcu_xlat::{McuXlatMode, McuXlatSetup};
    let bf = facts(BOARD);
    let mut n = running_mcu(&bf, code);
    let base = n.fab().pdram_base() + 0x1000;
    let frame = base + 0x1000;
    let mut p = prog.to_vec();
    // the program's literal: the frame's address
    p.push(frame);
    lay(&mut n, base, &words(&p));
    let pixels: Vec<u8> = (0..2048u32).map(|i| (i * 7 + 3) as u8).collect();
    lay(&mut n, frame, &pixels);
    assert!(n.fab().devs().lcd().is_some(), "a panel fitted");
    let f = n.fab_mut();
    f.write(By::Cpu(MCU_PC), 2, LCDCR, 0x2C);
    for (off, v) in [
        (0x018, LCDTDR >> 16),
        (0x01A, LCDTDR & 0xFFFF),
        (0x01C, frame >> 16),
        (0x01E, frame & 0xFFFF),
        (0x014, u32::from(units)),
        // start, memory to the I/O port, a byte a unit
        (0x010, 0x0009),
    ] {
        f.write(By::Cpu(MCU_PC), 2, BRAIN + off, v);
    }
    f.write(By::Cpu(MCU_PC), 2, LCDTDR, 0x5A);
    let t = now(&n);
    n.device_phase(t);
    reset_cpu(&mut n, base);
    if xlat {
        n.set_mcu_xlat_with(
            McuXlatMode::On,
            McuXlatSetup {
                hot: 2,
                here: true,
                ..McuXlatSetup::default()
            },
        )
        .unwrap();
    } else {
        // the interpreter alone (a native build's translator switched off)
        n.set_mcu_xlat(McuXlatMode::Off).unwrap();
    }
    n
}

/// Runs `refreshing`'s two nodes `k` steps in batches of 997 to 1,003, every section the same after each; returns the
/// translated one.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn refreshed_alike(prog: &[u32], units: u16, k: u64) -> Box<UppNode> {
    let (mut a, mut b) = (
        Box::new(refreshing(prog, units, true)),
        Box::new(refreshing(prog, units, false)),
    );
    let mut left = k;
    let mut j = 997;
    while left != 0 {
        let s = left.min(j);
        interleaved_steps(&mut a, s);
        interleaved_steps(&mut b, s);
        assert_eq!(a.clock(), b.clock());
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "{} steps left: every section the interpreted refresh's",
            left - s
        );
        left -= s;
        j = if j == 1_003 { 997 } else { j + 1 };
    }
    a
}

/// The MCU waiting in a loop while the panel's frame goes out: each unit is a device phase of BRAIN's alone, and with
/// the quiet phases off a whole one. Every section is the same at every cut and after the transfer's end, with the
/// loop passed over and interpreted.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_screen_refresh_s_unit_is_brain_s_alone() {
    // b .; and 1: ldr r1, [r2]; b 1b (r2 is 0 after the reset: the boot ROM)
    for (prog, wait) in [
        (vec![0xEAFF_FFFEu32], true),
        (vec![0xEAFF_FFFE], false),
        (vec![0xE592_1000, 0xEAFF_FFFD], true),
    ] {
        let (mut a, mut b) = (refreshing(&prog, 600, false), refreshing(&prog, 600, false));
        b.set_quiet_phases(false);
        a.set_mcu_wait(wait);
        b.set_mcu_wait(wait);
        let (mut left, mut j) = (30_000u64, 997);
        while left != 0 {
            let s = left.min(j);
            interleaved_steps(&mut a, s);
            interleaved_steps(&mut b, s);
            assert!(
                sections_of(&mut a) == sections_of(&mut b),
                "{prog:08X?}, {} steps left: every section the whole phases'",
                left - s
            );
            left -= s;
            j = if j == 1_003 { 997 } else { j + 1 };
        }
        let d = &a.fab().brain().dma[0];
        assert!(!d.active && d.n_completed == 1, "the transfer completed ({d:?})");
        assert!(a.quiet_phases().lcd_alone > 500, "{:?}", a.quiet_phases());
        assert_eq!(b.quiet_phases().lcd_alone, 0);
        assert_eq!(a.device_phases(), b.device_phases());
    }
}

/// The MCU's translated runs write a bank it holds, as at a first start, when it loads the DSP's program there, while
/// the DSP stands in a repeated `NOP` and a frame goes to the panel. Each run leaves the DSP owed the page's code
/// without touching a step, so the DSP's wait ends after a phase of the sleep clock's edge or of a unit as after a
/// whole one. Every section is the interpreted MCU's. Fails if the look after a short phase asks for the wait's end
/// alone.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn code_written_for_a_waiting_dsp_ends_its_wait_after_a_short_phase() {
    use super::held_banks::{KEEPS_7, bank7, over_and_over, owners};
    let mut body = Vec::new();
    ins(&mut body, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', 6_000)], None);
    ins(&mut body, "0010000E", &[], None);
    let dsp = over_and_over(&body);
    let prog = [
        0xE59F_200C, // ldr r2, =at
        0xE592_1000, // loop: ldr r1, [r2]
        0xE281_1001, // add r1, r1, #1
        0xE582_1000, // str r1, [r2]
        0xEAFF_FFFB, // b loop
        bank7(&facts(BOARD)).0 + 0x4100,
    ];
    let make = |xlat| {
        let mut n = refreshing_beside(Some(&dsp), &prog, 600, xlat);
        owners(&mut n, KEEPS_7);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    for _ in 0..20 {
        alike(&mut a, &mut b, 1_009);
    }
    assert!(a.quiet_phases().lcd_alone > 100, "{:?}", a.quiet_phases());
    let (idled, ended, _) = a.lle().unwrap().parks;
    assert!(
        idled > 10 && ended > 10,
        "the DSP idled {idled} times, {ended} of them ended by the code it was owed"
    );
}

/// Translated runs go past the screen refresh's units (one every 36 steps), each taken in its place when the run lands;
/// every section matches the interpreted MCU's.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_translated_run_goes_past_the_screen_refresh_s_units() {
    // add r0, r0, #1; b .-4
    let a = refreshed_alike(&[0xE280_0001, 0xEAFF_FFFD], 2_000, 30_000);
    let q = a.quiet_phases();
    assert!(
        q.lcd_armed > 30 && q.lcd_units > 500,
        "the runs went past the units ({q:?})"
    );
    let r = a.mcu_xlat_report().unwrap_or_default();
    assert!(r.contains("the screen refresh's units"), "{r}");
}

/// A run that writes the frame while BRAIN sends it leaves each byte to its unit's due: while a run goes past units,
/// its TLB write entry for the page is refused, so a store there leaves by the side exit first. Every section matches
/// the interpreted MCU's. Fails without the refusal: the units send the counter as the run's end left it.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_run_that_writes_the_frame_being_sent_leaves_its_bytes_to_their_dues() {
    // ldr r1, =frame; mov r2, #0; mov r3, #0
    // 1: add r2, r2, #1; strb r2, [r1, r3]; add r3, r3, #1; and r3, r3, #0x7F; b 1b
    let prog = [
        0xE59F_1018,
        0xE3A0_2000,
        0xE3A0_3000,
        0xE282_2001,
        0xE7C1_2003,
        0xE283_3001,
        0xE203_307F,
        0xEAFF_FFFA,
    ];
    let a = refreshed_alike(&prog, 2_000, 12_000);
    let q = a.quiet_phases();
    assert!(q.lcd_units > 50, "the runs went past units ({q:?})");
}

/// A run never goes past the transfer's last unit, whose completion moves the CTSI's pending source: the last unit ends
/// a run, the transfer completes in its place, every section matches the interpreted MCU's and no invariant fails.
/// Fails without the rule: the landing finds the CTSI moved.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_run_never_goes_past_the_transfer_s_last_unit() {
    let a = refreshed_alike(&[0xE280_0001, 0xEAFF_FFFD], 300, 15_000);
    let d = &a.fab().brain().dma[0];
    assert!(!d.active && d.n_completed == 1, "the transfer completed ({d:?})");
    assert_eq!(a.fab().ctx().fx.counters().n_invariant_fail, 0);
    assert!(a.quiet_phases().lcd_units > 100, "{:?}", a.quiet_phases());
}

/// The DSP of a modem beside an application engine has a block made after 128 meetings of its address; that of a phone
/// of one node after the executor's own count.
#[cfg(feature = "xlat-native")]
#[test]
fn a_modem_beside_an_engine_has_its_blocks_made_sooner() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let hot = |sole_node: bool| {
        let bf = BoardFacts {
            sole_node,
            ..facts(BOARD)
        };
        let n = gated_mcu_running_dsp(&bf, None);
        let e = Native::new(NativeOptions::default()).unwrap();
        n.dsp_translator(e).expect("a translator in LLE mode").opts.hot
    };
    assert_eq!((hot(true), hot(false)), (ngfxe_xlat_native::HOT, 128));
}

/// The DSP translator leaves the frame-sync poll to the core once the machine reads its port (`Blocks::poll_port`): it
/// translates the wait like any loop until the first read of `UIFCSTR`, then drops those blocks, and the core passes
/// the poll. Every section matches the interpreter's, and so does a twin restored after the first read (its switch off
/// until it reads the port). Fails without the hand-off: the wait stays translated and no read is passed.
#[cfg(feature = "xlat-native")]
#[test]
fn the_translator_leaves_the_poll_to_the_core_once_the_machine_reads_its_port() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let bf = facts(BOARD);
    let boot = poll_boot();
    let make = |xlat: bool| {
        let mut n = gated_mcu_running_dsp(&bf, Some(&boot));
        lay_poll(&mut n);
        if xlat {
            let e = Native::new(NativeOptions::default()).unwrap();
            let mut x = n.dsp_translator(e).expect("a translator in LLE mode");
            x.opts.hot = 1;
            let _ = n.set_dsp_xlat(Some(Box::new(x)));
        }
        n
    };
    // the DSP-only batch while agent 1 runs, else a step (the machine's sleeping loop)
    let drive = |n: &mut UppNode, k: u64| {
        let until = n.clock().steps + k;
        while n.clock().steps < until {
            if n.agents()[1].gate().is_open() {
                let s = n.clock().steps;
                let p = n.run_plain(AgentId(1), until, &[]);
                let mut lines = Vec::new();
                n.take_diags(&mut lines);
                if p.steps != 0 || n.clock().steps != s {
                    continue;
                }
            }
            gated_steps(n, 1);
            let mut lines = Vec::new();
            n.take_diags(&mut lines);
        }
    };
    let (mut a, mut c) = (make(true), make(false));
    let mut twin: Option<UppNode> = None;
    for round in 0..12u64 {
        let mut nodes: Vec<&mut UppNode> = vec![&mut a, &mut c];
        if let Some(t) = twin.as_mut() {
            nodes.push(t);
        }
        for n in nodes {
            if round == 3 {
                n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
                n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
            }
            drive(n, 7_000 + 1_337 * (round % 5));
        }
        let sc = sections_of(&mut c);
        assert!(
            sections_of(&mut a) == sc,
            "round {round}: the translated machine's sections the interpreter's"
        );
        if let Some(t) = twin.as_mut() {
            assert!(
                sections_of(t) == sc,
                "round {round}: the restored twin's sections the interpreter's"
            );
        }
        // a twin restored after the first read, its translator's switch off until it reads the port again
        if round == 1 {
            let mut t = make(true);
            carry(&mut a, &mut t);
            twin = Some(t);
        }
    }
    let p = a.lle().unwrap().agent.core().poll_waits();
    assert!(
        p.confirmed > 0 && p.reads > 1_000,
        "the core passed the poll with the translator on: {p:?}"
    );
    let t = twin.as_ref().unwrap().lle().unwrap().agent.core().poll_waits();
    assert!(t.reads > 1_000, "the twin passed it too: {t:?}");
    let report = a.dsp_xlat_report().unwrap_or_default();
    assert!(
        report.contains("block entries") && !report.starts_with("xlat      0 block entries"),
        "{report}"
    );
}

/// The MCU slot lists `names::MCU_XLAT_REPORT` only while a translator is set, and reads it as the translator's lines;
/// the DSP slot's names are unchanged.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn the_mcu_s_translator_report_is_listed_while_one_is_set() {
    use ngfxe_emu_core::inspect::names;
    use ngfxe_emu_core::{Inspect, Inspection, InspectorInfo};
    use ngfxe_node_upp::mcu_xlat::McuXlatMode;
    use ngfxe_node_upp::surface::MCU_AT;
    let listed = |n: &UppNode| {
        let mut v: Vec<InspectorInfo> = Vec::new();
        n.inspectors(&mut v);
        assert!(v.iter().all(|i| i.name != names::MCU_XLAT_REPORT || i.at == MCU_AT));
        v.iter().any(|i| i.at == MCU_AT && i.name == names::MCU_XLAT_REPORT)
    };
    let bf = facts(BOARD);
    let mut n = running_mcu(&bf, None);
    // on in a native build: switched off first
    n.set_mcu_xlat(McuXlatMode::Off).expect("off");
    assert!(!listed(&n), "no translator: not listed");
    assert!(n.inspect(MCU_AT, names::MCU_XLAT_REPORT).is_none());
    n.set_mcu_xlat(McuXlatMode::On).expect("a translator in LLE mode");
    assert!(listed(&n), "listed while one is set");
    match n.inspect(MCU_AT, names::MCU_XLAT_REPORT) {
        Some(Inspection::Text(t)) => assert!(t.starts_with("mcuxlat"), "{t}"),
        other => panic!("{other:?}"),
    }
    assert!(
        n.inspect(MCU_AT, names::XLAT_REPORT).is_none(),
        "the DSP's name is the DSP slot's"
    );
    n.set_mcu_xlat(McuXlatMode::Off).expect("off");
    assert!(!listed(&n), "switched off: not listed");
}

/// The switch `xlat-makings` reaches both translators: the DSP's is told, and the MCU's keeps the count as built or
/// none.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn both_translators_have_a_few_blocks_made_at_a_time_or_all() {
    use ngfxe_cpu_c55x::xlat::Blocks;
    use ngfxe_cpu_c55x::{C55xBus, Lead3};
    use ngfxe_emu_core::surface::PhoneIo as _;
    use ngfxe_node_upp::mcu_xlat::McuXlatMode;
    use ngfxe_node_upp::surface::speed;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Keeps what it was told last: 1 all at once, 2 a few.
    struct Told(Arc<AtomicU32>);
    impl<B: C55xBus> Blocks<B> for Told {
        fn run_blocks(&mut self, _: &mut Lead3<B>, _: &mut B, _: u64, _: u64) -> u64 {
            0
        }
        fn few_makings(&mut self, on: bool) {
            self.0.store(1 + u32::from(on), Ordering::Relaxed);
        }
    }
    let mut n = running_mcu(&facts(BOARD), None);
    n.set_mcu_xlat(McuXlatMode::On).expect("a translator in LLE mode");
    let told = Arc::new(AtomicU32::new(0));
    let _ = n.set_dsp_xlat(Some(Box::new(Told(told.clone()))));
    let most = ngfxe_xlat::exec::MAKINGS;
    let has = |n: &UppNode, count: u32| {
        let r = n.mcu_xlat_report().expect("a report");
        assert!(r.contains(&format!(" more with {count} away at most")), "{r}");
    };
    has(&n, most);
    for (on, count) in [(false, 0), (true, most)] {
        assert!(n.set_speed(speed::XLAT_MAKINGS, on));
        has(&n, count);
        assert_eq!(told.load(Ordering::Relaxed), 1 + u32::from(on));
    }
}

/// A translator its executor cannot be made for: the node interprets, says why at the MCU's slot, and says it no more
/// once one is set.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_refused_translator_is_said_until_one_is_set() {
    use ngfxe_emu_core::inspect::names;
    use ngfxe_emu_core::{Inspect, Inspection};
    use ngfxe_node_upp::mcu_xlat::{McuXlatMode, McuXlatSetup};
    use ngfxe_node_upp::surface::MCU_AT;
    let mut n = running_mcu(&facts(BOARD), None);
    let said = |n: &UppNode| match n.inspect(MCU_AT, names::XLAT_REFUSED) {
        Some(Inspection::Text(t)) => Some(t),
        _ => None,
    };
    assert_eq!(said(&n), None, "the translator runs here");
    let none_such = McuXlatSetup {
        cranelift: (Some("none such"), None),
        ..McuXlatSetup::default()
    };
    let why = n.set_mcu_xlat_with(McuXlatMode::On, none_such).unwrap_err();
    assert_eq!(n.mcu_xlat_mode(), McuXlatMode::Off);
    assert_eq!(said(&n), Some(why));
    let mut listed = Vec::new();
    n.inspectors(&mut listed);
    assert!(listed.iter().any(|i| i.at == MCU_AT && i.name == names::XLAT_REFUSED));
    n.set_mcu_xlat(McuXlatMode::On).unwrap();
    assert_eq!(said(&n), None);
}

/// The MCU's translator takes a board with a small NOR as it takes the others: the 3100's 8 MiB NOR with the RAMs made an
/// arena of 16 MiB, which the translator, whose span is 32 MiB, refused; its arena spans the translator's span now.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn the_mcu_translator_takes_a_board_with_a_small_nor() {
    use ngfxe_node_upp::mcu_xlat::McuXlatMode;
    let bf = facts("rh19-2701");
    assert_eq!(bf.flash_bytes, 8 << 20, "the 3100's NOR: 64 Mbit");
    let mut n = node(&bf, &lle_options(), false);
    n.set_mcu_xlat(McuXlatMode::On)
        .expect("the MCU's translator over the 3100's arena");
    assert_eq!(n.mcu_xlat_mode(), McuXlatMode::On);
}

/// A node whose MCU runs `prog` from PDRAM + 0x1000 (its literals after it): translated with `setup` (`hot` and `here`
/// set: made at the second meeting, on the machine's thread), or interpreted (`None`).
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn running_prog(prog: &[u32], setup: Option<ngfxe_node_upp::mcu_xlat::McuXlatSetup>) -> UppNode {
    use ngfxe_node_upp::mcu_xlat::McuXlatMode;
    let bf = facts(BOARD);
    let mut n = running_mcu(&bf, None);
    let base = n.fab().pdram_base() + 0x1000;
    lay(&mut n, base, &words(prog));
    reset_cpu(&mut n, base);
    match setup {
        Some(s) => n
            .set_mcu_xlat_with(
                McuXlatMode::On,
                ngfxe_node_upp::mcu_xlat::McuXlatSetup {
                    hot: 2,
                    here: true,
                    ..s
                },
            )
            .unwrap(),
        None => n.set_mcu_xlat(McuXlatMode::Off).unwrap(),
    }
    n
}

/// The runs the MCU's translator's report counts, the steps they ran, and its meetings declined.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn runs_of(n: &UppNode) -> (u64, u64, u64) {
    let r = n.mcu_xlat_report().expect("a translator");
    let before = |what: &str| {
        let i = r.find(what).unwrap_or_else(|| panic!("{what}: {r}"));
        r[..i]
            .rsplit(' ')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("{what}: {r}"))
    };
    (before(" run(s) over"), before(" step(s), "), before(" declined ("))
}

/// `a` and `b` run `k` steps more in turn as the machine interleaves them: every section the same.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
fn alike(a: &mut UppNode, b: &mut UppNode, k: u64) {
    interleaved_steps(a, k);
    interleaved_steps(b, k);
    assert_eq!(a.clock(), b.clock());
    assert!(sections_of(a) == sections_of(b), "every section the interpreted MCU's");
}

/// The MCU translator starts at its step (`McuXlatSetup::start`): a counting loop translated from step 20,000 makes no
/// block and no run before it and runs after; every section matches the interpreted node's throughout.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn the_mcu_s_translator_starts_at_its_step() {
    use ngfxe_node_upp::mcu_xlat::McuXlatSetup;
    // add r0, r0, #1; b .-4
    let prog = [0xE280_0001, 0xEAFF_FFFD];
    let mut b = running_prog(&prog, None);
    let start = b.clock().steps + 20_000;
    let mut a = running_prog(
        &prog,
        Some(McuXlatSetup {
            start,
            ..McuXlatSetup::default()
        }),
    );
    alike(&mut a, &mut b, 19_000);
    assert_eq!(runs_of(&a).0, 0, "no run before its start");
    alike(&mut a, &mut b, 6_000);
    let (runs, steps, _) = runs_of(&a);
    assert!(
        runs > 0 && steps > 4_000,
        "runs after it, most of its steps: {runs} over {steps}"
    );
}

/// The MCU translator's blocks carried to a node alike (`PhoneIo::take_xlat_caches`, `PhoneIo::put_xlat_caches`) run
/// there before its start, once the interpreter has executed their instructions (the poll detector's seen addresses are
/// state), though it makes none of its own (its start never comes); a load midway keeps them, checked again by content.
/// Every section the interpreted node's throughout.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn carried_blocks_run_before_the_start_and_across_a_load() {
    use ngfxe_emu_core::surface::PhoneIo;
    use ngfxe_node_upp::mcu_xlat::McuXlatSetup;
    // add r0, r0, #1; b .-4
    let prog = [0xE280_0001, 0xEAFF_FFFD];
    let mut teach = running_prog(&prog, Some(McuXlatSetup::default()));
    interleaved_steps(&mut teach, 20_000);
    assert!(runs_of(&teach).0 > 0, "the teacher ran its blocks");
    let caches = PhoneIo::take_xlat_caches(&mut teach).expect("its translators");
    let mut b = running_prog(&prog, None);
    let mut a = running_prog(
        &prog,
        Some(McuXlatSetup {
            start: u64::MAX,
            ..McuXlatSetup::default()
        }),
    );
    assert!(PhoneIo::put_xlat_caches(&mut a, caches).is_ok(), "taken");
    alike(&mut a, &mut b, 20_000);
    let (runs, steps, _) = runs_of(&a);
    assert!(runs > 0 && steps > 10_000, "the carried block ran: {runs} over {steps}");
    a.loaded();
    b.loaded();
    alike(&mut a, &mut b, 20_000);
    assert!(runs_of(&a).1 > steps + 10_000, "and after the load");
    let r = a.mcu_xlat_report().unwrap();
    assert!(
        !r.contains(" 0 carried in") && !r.contains("(0 block(s) checked"),
        "{r}"
    );
}

/// A key whose runs leave at their first instruction is declined (`McuXlatSetup::decline`): a loop reading a device
/// register at its head (a page the TLB refuses) runs under a tenth as often with the bar; every section matches the
/// interpreted node's either way.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn a_key_whose_runs_leave_at_their_first_instruction_is_declined() {
    use ngfxe_node_upp::mcu_xlat::McuXlatSetup;
    // ldr r2, [pc, #4]; loop: ldr r1, [r2]; b loop; BRAIN's first register
    let prog = [0xE59F_2004, 0xE592_1000, 0xEAFF_FFFD, BRAIN];
    let mut runs = Vec::new();
    for bar in [0u16, 4] {
        let mut b = running_prog(&prog, None);
        let mut a = running_prog(
            &prog,
            Some(McuXlatSetup {
                decline: bar,
                start: 0,
                ..McuXlatSetup::default()
            }),
        );
        for _ in 0..6 {
            alike(&mut a, &mut b, 5_000);
        }
        runs.push(runs_of(&a));
    }
    let [(r0, _, d0), (r4, _, d4)] = runs[..] else {
        unreachable!()
    };
    assert_eq!(d0, 0, "no bar: no decline");
    assert!(r0 > 1_000 && d4 > 1_000 && r4 * 10 < r0, "{runs:?}");
}

/// The MCU translator is not asked while the die is out of its array (the batch's read of the die gates it): no block,
/// no run, no refusal, and every section matches the interpreted node's.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn the_mcu_s_translator_waits_while_the_die_is_out_of_its_array() {
    use ngfxe_node_upp::mcu_xlat::McuXlatSetup;
    // add r0, r0, #1; b .-4
    let prog = [0xE280_0001, 0xEAFF_FFFD];
    let mut b = running_prog(&prog, None);
    let mut a = running_prog(
        &prog,
        Some(McuXlatSetup {
            start: 0,
            ..McuXlatSetup::default()
        }),
    );
    die_out_of_array(&mut a);
    die_out_of_array(&mut b);
    alike(&mut a, &mut b, 20_000);
    assert!(a.fab().nor_busy(), "the die still answers its identifier");
    let r = a.mcu_xlat_report().unwrap_or_default();
    assert!(r.starts_with("mcuxlat   0 block(s) made") && runs_of(&a).0 == 0, "{r}");
    assert!(!r.contains("the die not answering its array"), "never asked: {r}");
}

/// The MCU translator is offered a run only at a head: an eight-instruction loop whose block never gets hot meets the
/// translator once an iteration (at the branch's target), not at each step; every section matches the interpreted
/// node's.
#[cfg(all(feature = "xlat-native", not(target_arch = "wasm32")))]
#[test]
fn the_mcu_s_translator_is_offered_a_run_only_at_a_head() {
    use ngfxe_node_upp::mcu_xlat::McuXlatSetup;
    // add r0, r0, #1 (seven times); b .-28 (to the first add)
    let prog = [
        0xE280_0001,
        0xE280_0001,
        0xE280_0001,
        0xE280_0001,
        0xE280_0001,
        0xE280_0001,
        0xE280_0001,
        0xEAFF_FFF7,
    ];
    let mut b = running_prog(&prog, None);
    let mut a = running_prog(
        &prog,
        Some(McuXlatSetup {
            start: 0,
            ..McuXlatSetup::default()
        }),
    );
    // its block never made: the hot count out of reach
    a.set_mcu_xlat_with(
        ngfxe_node_upp::mcu_xlat::McuXlatMode::On,
        McuXlatSetup {
            hot: u32::MAX,
            here: true,
            start: 0,
            ..McuXlatSetup::default()
        },
    )
    .unwrap();
    alike(&mut a, &mut b, 8_000);
    let r = a.mcu_xlat_report().unwrap_or_default();
    let cold: u64 = r
        .split(" cold,")
        .next()
        .and_then(|h| h.rsplit(' ').next())
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("{r}"));
    assert_eq!(runs_of(&a).0, 0, "no block, no run");
    assert!(
        cold > 500 && cold * 4 < 8_000,
        "a meeting an iteration, not a step: {cold} of 8000 steps"
    );
    // the heads' switch off (`heads:0`): a meeting at every plain step's top, the machine still the interpreter's
    a.set_mcu_xlat_heads(false);
    alike(&mut a, &mut b, 8_000);
    let r = a.mcu_xlat_report().unwrap_or_default();
    let all: u64 = r
        .split(" cold,")
        .next()
        .and_then(|h| h.rsplit(' ').next())
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("{r}"));
    assert!(
        all - cold > 6_000,
        "a meeting a step with the heads off: {} of 8000 steps",
        all - cold
    );
}
