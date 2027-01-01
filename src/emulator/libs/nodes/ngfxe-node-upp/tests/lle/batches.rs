// SPDX-License-Identifier: MPL-2.0

//! Batches with agent 1 running: each must leave every section where as many general steps leave it.

use ngfxe_emu_core::surface::{PhoneIo as _, Switch};
use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// With the interleaved batch off, a plain batch ends at the step where the MCU releases the DSP, with item 16b run for
/// that step before its device phase, and no halt.
#[test]
fn a_plain_batch_ends_at_the_release_with_item_16b_run() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    n.set_interleave(false);
    // the rings ready first, so the release opens the gate (LLE mode's reading (a))
    rings_ready(&mut n);
    let base = n.fab().pdram_base() + 0x1000;
    // LDR r0/r1/r2 from the literals; STRH r2, [r0, #4] (R2); STRH r1, [r0, #2] (R1: the start); B .
    let prog = words(&[
        0xE59F_0010,
        0xE59F_1010,
        0xE59F_2010,
        0xE1C0_20B4,
        0xE1C0_10B2,
        0xEAFF_FFFE,
        DSPMIF,
        0x0000_0AA9,
        0x0000_50FC,
    ]);
    lay(&mut n, base, &prog);
    reset_cpu(&mut n, base);
    // the reset vector in the boot window, as the start path's copy leaves it
    let vector = [0x6A, (CODE >> 16) as u8, (CODE >> 8) as u8, CODE as u8];
    for (k, b) in vector.iter().enumerate() {
        n.fab_mut().write(By::Runner(0), 1, BOOT + k as u32, u32::from(*b));
    }
    let s0 = n.clock().steps;
    let p = n.run_plain(AgentId(0), s0 + 100, &[]);
    assert_eq!(
        (p.steps, p.tail, p.halt),
        (5, false, None),
        "the batch ends at the start"
    );
    let a = &n.lle().unwrap().agent;
    assert!(a.core().instret() > 0, "item 16b ran for the releasing step");
    assert!(n.agents()[1].gate().is_open() || a.gate().holds(GateReasons::IDLE));
}

/// The interleaved batch runs agent 1's item 16b in each step and leaves every section as the general steps do, whether
/// agent 1 is released inside the batch or spins in the boot window (with or without a port write). With the switch off
/// the node does not interleave.
#[test]
fn the_interleaved_batch_leaves_the_general_steps_state() {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    let spin = |touch: bool| {
        let mut code = vec![0x6A, 0xFF, 0xFF, 0x04];
        let from = code.len();
        if touch {
            ins(
                &mut code,
                "11100110 MMMMMMMM KKKKKKKK",
                &[(b'M', PORT16), (b'K', 1)],
                Some(1),
            );
        }
        let back = (code.len() - from + 2) as u32;
        ins(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
        code
    };
    for code in [None, Some(spin(false)), Some(spin(true))] {
        let (mut a, mut b) = (running_mcu(&bf, code.as_deref()), running_mcu(&bf, code.as_deref()));
        assert!(a.plain_interleaves());
        let batched = interleaved_steps(&mut a, K);
        gated_steps(&mut b, K);
        assert_eq!(a.clock(), b.clock());
        assert!(batched > K / 2, "{batched} of {K} steps batched");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "every section the general steps' ({})",
            code.as_ref().map_or("the release", |c| if c.len() > 6 {
                "a port at every pass"
            } else {
                "a spin"
            })
        );
        let ran = a.lle().unwrap().agent.core().instret();
        assert!(ran > 0, "the DSP ran");
    }
    let mut c = running_mcu(&bf, Some(&spin(false)));
    c.set_interleave(false);
    assert!(!c.plain_interleaves(), "the switch off");
}

/// The DSP meeting bus errors its core goes on from (`ngfxe_cpu_c55x::BusError`) at two places: the first eight at each
/// a line, in the batch as in the general steps, all counted for the report, and every section the same.
#[test]
fn the_interleaved_batch_says_the_dsps_bus_errors() {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    let mut code = vec![0x6A, 0xFF, 0xFF, 0x04];
    let from = code.len();
    // BRC0 = 1; RPTB over 16 NOPs; MOV #3, AR2; twice MOV *AR2, T0 || MOV *AR2, T1, the second member's Ymem at an
    // MMR
    ins(&mut code, "0001011E kkkkkkkk kkkk1001", &[(b'k', 1)], None);
    ins(&mut code, "0000111E llllllll llllllll", &[(b'l', 15)], None);
    code.extend_from_slice(&[0x20; 16]);
    ins(&mut code, "0011110E kkkkDDDD", &[(b'k', 3), (b'D', 10)], None);
    let load = |t| encode_bits("1010DDDD MMMMMMMM", &[(b'D', t)], false, None, &[]).unwrap();
    let packet = ngfxe_isa_c55x::soft_dual::encode_memory(&load(4), &load(5), 2 << 3, 2 << 3).unwrap();
    let at = [(); 2].map(|()| {
        // its place in the window as the DSP sees it
        let at = 0x00FF_FF00 + code.len() as u32;
        code.extend_from_slice(packet.bytes());
        at
    });
    let back = (code.len() - from + 2) as u32;
    ins(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
    let (mut a, mut b) = (running_mcu(&bf, Some(&code)), running_mcu(&bf, Some(&code)));
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    let events = a.fab().dsp_fabric().expect("the one fabric").events;
    let batched = interleaved_said(&mut a, K, &mut la);
    gated_steps(&mut b, K);
    b.take_diags(&mut lb);
    assert!(batched > K / 2, "{batched} of {K} steps batched");
    let [la, lb] = [la, lb].map(|lines| -> Vec<String> {
        let lines = lines.iter().map(ToString::to_string);
        lines.filter(|l| l.contains("bus error")).collect()
    });
    assert_eq!(la, lb);
    let dsp = a.fab().dsp_fabric().expect("the one fabric");
    assert_eq!(dsp.bus_errors, b.fab().dsp_fabric().expect("the one fabric").bus_errors);
    let met: Vec<u64> = at
        .iter()
        .map(|at| {
            let of: Vec<_> = la
                .iter()
                .filter(|l| l.starts_with(&format!("lead3     dsp bus error at {at:06X}h after ")))
                .collect();
            let told: Vec<_> = of.iter().map(|l| l.ends_with("; more here are only counted")).collect();
            assert_eq!(told, [false, false, false, false, false, false, false, true], "{la:?}");
            dsp.bus_errors.iter().find(|(pc, _)| pc == at).expect("counted").1
        })
        .collect();
    assert!(
        la.len() == 16 && dsp.bus_errors.len() == 2 && met.iter().all(|n| *n > 10),
        "{met:?}: {la:?}"
    );
    // its other accesses are plain reads
    assert_eq!(
        dsp.events - events,
        met.iter().sum::<u64>(),
        "each ends a run-ahead run in its step"
    );
    assert!(sections_of(&mut a) == sections_of(&mut b));
}

/// The DSP meeting instructions a later core's manual has others for, in the reserved bits
/// (`ngfxe_cpu_c55x::LaterForm`), at two places over and over: told to go on (`Switch::DspReadsOn`), a line and an event
/// for each place, in the batch as in the general steps, and every section the same. Told nothing, it stops at the
/// first, and the phone with it.
#[test]
fn the_dsp_goes_on_at_a_later_core_s_forms_where_it_is_told_to() {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    let mut code = vec![0x6A, 0xFF, 0xFF, 0x04];
    let from = code.len();
    code.extend_from_slice(&[0x20; 16]);
    // AMOV AR1, AR3, then AADD AR1, AR4, a reserved bit set in each
    let at = [[0x14, 0x91, 0xB1], [0x14, 0x98, 0xC0]].map(|form| {
        let at = 0x00FF_FF00 + code.len() as u32;
        code.extend_from_slice(&form);
        at
    });
    let back = (code.len() - from + 2) as u32;
    ins(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
    let told = || {
        let mut n = running_mcu(&bf, Some(&code));
        assert!(n.set_switch(Switch::DspReadsOn(true)));
        n
    };
    let (mut a, mut b) = (told(), told());
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    let events = a.fab().dsp_fabric().expect("the one fabric").events;
    let batched = interleaved_said(&mut a, K, &mut la);
    gated_steps(&mut b, K);
    b.take_diags(&mut lb);
    assert!(batched > K / 2, "{batched} of {K} steps batched");
    let [la, lb] = [la, lb].map(|lines| -> Vec<String> {
        let lines = lines.iter().map(ToString::to_string);
        lines.filter(|l| l.contains("R2-LATER-FORMS")).collect()
    });
    assert_eq!(la, lb);
    let place = |at: u32| format!("lead3     dsp goes on at {at:06X}h after ");
    assert!(
        la.len() == 2 && la.iter().zip(at).all(|(l, at)| l.starts_with(&place(at))),
        "{la:?}"
    );
    let dsp = a.fab().dsp_fabric().expect("the one fabric");
    assert_eq!((&dsp.read_on[..], dsp.events - events), (&at[..], 2));
    assert!(sections_of(&mut a) == sections_of(&mut b));
    // told nothing
    let mut c = running_mcu(&bf, Some(&code));
    let to = c.clock().steps + K;
    let halt = loop {
        let p = c.run_plain(AgentId(0), to, &[]);
        assert!(c.clock().steps < to, "{p:?}");
        match p.halt {
            Some(h) => break h,
            None if p.steps == 0 => gated_steps(&mut c, 1),
            None => {}
        }
    };
    assert_eq!(halt, (AgentId(1), RunExit::Stop));
    let stop = c.lle().unwrap().last_stop.clone().expect("what stopped it");
    assert!(
        stop.contains(&format!("stop at {:06X}h", at[0])) && stop.contains("R2-LATER-FORMS"),
        "{stop}"
    );
}

/// An MCU address in bank 7 (shared with the DSP, executed by the MCU in the PDRAM; bank 8's move never shows another
/// bank there), past its first 256 bytes, and the DSP data word that writes the same byte.
fn shared_code(n: &UppNode) -> (u32, u32) {
    let f = n.fab();
    let d = f.dsp_fabric().expect("the one fabric");
    for (r, role) in d.regions() {
        let (Role::Bank(k), Some(b)) = (role, r.backing) else {
            continue;
        };
        if k & 15 != 7 || r.size < 0x400 {
            continue;
        }
        for m in f.view().regions() {
            let Some(mb) = m.backing.filter(|mb| m.exec_ok && mb.store == b.store) else {
                continue;
            };
            let (lo, hi) = (u64::from(mb.offset), u64::from(mb.offset) + u64::from(m.size));
            let at = u64::from(b.offset) + 0x100;
            if (lo..hi).contains(&at) && at + 0x100 <= hi {
                return (m.base + (at - lo) as u32, (r.base + 0x100) / 2);
            }
        }
    }
    panic!("no bank 7 the DSP shares that the MCU executes");
}

/// The DSP's writes into the MCU's code reach its code pages: the DSP rewrites an instruction of the MCU's cached loop
/// in bank 7 between batches, agent 1 at its `IDLE`, and every section matches the cache-off node's. Fails without
/// `Fab::hand_code_writes`: the cached block's old word runs.
#[test]
fn the_dsps_writes_into_the_mcus_code_reach_its_code_pages() {
    let bf = facts(BOARD);
    let make = |blocks: bool| {
        let mut n = running_mcu(&bf, None);
        gated_steps(&mut n, 3_000);
        assert!(!n.agents()[1].gate().is_open(), "agent 1 at its IDLE");
        let (x, _) = shared_code(&n);
        // x: ADD r0, r0, #1; ADD r1, r1, #1; ADD r2, r2, #1; B x
        for (i, w) in [0xE280_0001u32, 0xE281_1001, 0xE282_2001, 0xEAFF_FFFB]
            .iter()
            .enumerate()
        {
            n.fab_mut().write(By::Runner(0), 4, x + 4 * i as u32, *w);
        }
        reset_cpu(&mut n, x);
        n.set_mcu_blocks(blocks);
        interleaved_steps(&mut n, 500);
        n
    };
    let (mut a, mut b) = (make(true), make(false));
    let (_, w) = shared_code(&a);
    for round in 0..6u32 {
        // the third instruction, as the DSP writes it: ADD r2, r2, #(1 or 0x40), its two halves
        let insn = if round % 2 == 0 { 0xE282_2040u32 } else { 0xE282_2001 };
        for n in [&mut a, &mut b] {
            let f = n.fab_mut();
            ngfxe_cpu_c55x::C55xBus::write(f, w + 4, (insn >> 16) as u16, ngfxe_emu_core::Origin::default()).unwrap();
            ngfxe_cpu_c55x::C55xBus::write(f, w + 5, insn as u16, ngfxe_emu_core::Origin::default()).unwrap();
            let mut lines = Vec::new();
            n.take_diags(&mut lines);
            interleaved_steps(n, 401 + u64::from(round));
        }
        assert_eq!(a.clock(), b.clock());
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "round {round}: every section the cache-off node's"
        );
    }
    assert!(a.mcu_block_stats().steps > 1_000, "{:?}", a.mcu_block_stats());
    assert_eq!(b.mcu_block_stats().steps, 0);
}

/// The interleaved batch runs while the die is out of its array (the 3220's boot erases and programs its flash for
/// seconds): the plain step runs the NOR tripwire itself (each fetch counted, the first eight reported, each report
/// ending its batch), and every section matches the general steps', the MCU spinning in PDRAM or in the flash window.
#[test]
fn the_interleaved_batch_runs_while_the_die_is_out_of_its_array() {
    const K: u64 = 3_000;
    const AT: usize = 0x8000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    for in_flash in [false, true] {
        let make = || {
            let mut n = running_mcu(&bf, Some(&spin));
            if in_flash {
                // `b .` laid in the die, the MCU reset at it
                let f = n.fab_mut();
                let nor = f.ids().nor;
                f.stores_mut().bytes_mut(nor)[AT..AT + 4].copy_from_slice(&words(&[0xEAFF_FFFE]));
                let base = n.fab().devs().nor().cfg.base;
                reset_cpu(&mut n, base + AT as u32);
            }
            die_out_of_array(&mut n);
            n
        };
        let (mut a, mut b) = (make(), make());
        let batched = interleaved_steps(&mut a, K);
        gated_steps(&mut b, K);
        assert_eq!(a.clock(), b.clock());
        assert!(
            batched > K / 2,
            "{batched} of {K} steps batched with the die out of its array"
        );
        assert!(a.fab().nor_busy(), "the die still answers its identifier");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "every section the general steps' ({})",
            if in_flash {
                "the MCU in the flash window"
            } else {
                "the MCU in PDRAM"
            }
        );
        let bad = a.fab().runner().n_nor_bad_fetch;
        assert_eq!(
            bad,
            if in_flash { K } else { 0 },
            "a fetch the die would answer with status, counted"
        );
        assert!(a.lle().unwrap().agent.core().instret() > 0, "the DSP ran");
    }
}

/// While the die erases, the DSP-only batch runs agent 1 ahead up to the die's next edge, then a step at a time (only
/// the MCU's next access retires the erase). Every section matches the sleeping loop's, with run-ahead on and off.
/// Fails without run-ahead: one run a step while the die is busy.
#[test]
fn the_dsp_runs_ahead_while_the_die_erases_up_to_its_edge() {
    const K: u64 = 150_000;
    let bf = facts(BOARD);
    let mut spin = vec![0x6A, 0xFF, 0xFF, 0x04];
    ins(&mut spin, "0100101E 0LLLLLLL", &[(b'L', 0x80 - 2)], None);
    let timed = UppOptions {
        nor_instant: false,
        ..lle_options()
    };
    let make = |ahead: bool| {
        let mut n = node(&bf, &timed, false);
        rings_ready(&mut n);
        for (k, b) in spin.iter().enumerate() {
            n.fab_mut().write(By::Cpu(MCU_PC), 1, BOOT + k as u32, u32::from(*b));
        }
        n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 4, 0x50FC);
        n.fab_mut().write(By::Cpu(MCU_PC), 2, DSPMIF + 2, 0x0AA9);
        let _ = die_erasing(&mut n);
        let t0 = n.fab().ctx().now;
        n.fab_mut().devs_mut().nor_mut().nor.busy_until = t0 + 140_000;
        n.fab_mut().write(By::Cpu(MCU_PC), 2, CTSI + 0x32, 0x0010);
        let t = now(&n);
        n.device_phase(t);
        assert!(n.agents()[0].gate().holds(GateReasons::CLOCK_CONTROL), "the MCU gated");
        assert!(n.agents()[1].gate().is_open(), "the DSP running");
        let mut lines = Vec::new();
        n.take_diags(&mut lines);
        n.set_run_ahead(ahead);
        n
    };
    let batch = |n: &mut UppNode| {
        let s0 = n.clock().steps;
        let mut batched = 0;
        while n.clock().steps < s0 + K {
            let p = n.run_plain(AgentId(1), s0 + K, &[]);
            assert!(!p.tail && p.halt.is_none(), "{p:?}");
            batched += p.steps;
            if p.steps == 0 {
                gated_steps(n, 1);
            }
        }
        batched
    };
    let (mut a, mut b, mut c) = (make(true), make(false), make(true));
    let runs0 = a.lle().unwrap().agent.stats().runs;
    let batched = batch(&mut a);
    batch(&mut b);
    gated_steps(&mut c, K);
    assert_eq!(a.clock(), c.clock());
    assert!(batched > K / 2, "{batched} of {K} steps batched");
    assert!(
        a.fab()
            .devs()
            .nor()
            .nor
            .next_edge(a.fab().ctx().now)
            .is_some_and(|e| e < a.fab().ctx().now),
        "the erase's end inside the run"
    );
    let sa = sections_of(&mut a);
    assert!(sa == sections_of(&mut c), "every section the sleeping loop's");
    assert!(
        sa == sections_of(&mut b),
        "every section the batch's with run-ahead off"
    );
    let runs = a.lle().unwrap().agent.stats().runs - runs0;
    assert!(
        runs * 4 < K,
        "agent 1 ran ahead while the die erased: {runs} run(s) over {K} step(s)"
    );
}

/// The DSP-only batch (`StepNode::run_plain` for agent 1, the MCU gated) leaves every section as the sleeping loop's
/// steps do: to its budget over a spinning DSP (with the quiet ports on, its writes to the `RHEA_ICR` latch take no
/// device phase), or to the step whose `IDLE` closes agent 1's gate. It declines with the MCU's clock running or the
/// switch off.
#[test]
fn the_dsp_only_batch_leaves_the_sleeping_loops_state() {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    // the boot window: the vector to its byte 4, then `B $`, or `MOV #1, port(#1)` (RHEA_ICR) and `B` back
    let spin = |touch: bool| {
        let mut code = vec![0x6A, 0xFF, 0xFF, 0x04];
        let from = code.len();
        if touch {
            ins(
                &mut code,
                "11100110 MMMMMMMM KKKKKKKK",
                &[(b'M', PORT16), (b'K', 1)],
                Some(1),
            );
        }
        // the branch's offset from its own end back to the loop's first byte (7 bits, two's complement)
        let back = (code.len() - from + 2) as u32;
        ins(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
        code
    };
    // the port-writing loop's sections with the quiet ports off and on
    let mut touched_states = Vec::new();
    for (touch, quiet) in [(false, true), (true, false), (true, true)] {
        let code = spin(touch);
        let (mut a, mut b) = (
            gated_mcu_running_dsp(&bf, Some(&code)),
            gated_mcu_running_dsp(&bf, Some(&code)),
        );
        a.set_quiet_ports(quiet);
        b.set_quiet_ports(quiet);
        let (s0, p0) = (a.clock().steps, a.device_phases());
        let p = a.run_plain(AgentId(1), s0 + K, &[]);
        assert_eq!((p.steps, p.tail, p.halt), (K, false, None), "the batch to its budget");
        gated_steps(&mut b, K);
        assert_eq!(a.clock(), b.clock());
        let sa = sections_of(&mut a);
        assert!(
            sa == sections_of(&mut b),
            "every section the loop's (touch {touch}, quiet ports {quiet})"
        );
        // the steps whose phase ran: the due ones and, with the quiet ports off, each whose item 16b wrote the port
        let phases = a.device_phases() - p0;
        let writes = a.fab().devs().lle().unwrap().rhea.n_wr[1][1];
        match (touch, quiet) {
            (true, false) => {
                assert!(
                    writes > 50 && phases >= writes,
                    "{writes} port write(s), {phases} phase(s)"
                );
                touched_states.push(sa);
            }
            (true, true) => {
                assert!(
                    writes > 50 && phases < K / 100 && a.quiet_accesses() >= writes,
                    "the bridge's latch quiet: {writes} port write(s), {phases} phase(s), {} quiet",
                    a.quiet_accesses()
                );
                touched_states.push(sa);
            }
            _ => assert!(writes == 0 && phases < K / 100, "quiet: {phases} phase(s) in {K} steps"),
        }
        // DSPPLL unlocked: the 13 MHz reference, half a cycle a step (LLE mode's timing)
        let ran = a.lle().unwrap().agent.core().instret();
        assert!(ran > 100, "the DSP ran: {ran} instruction(s)");
    }
    assert!(
        touched_states[0] == touched_states[1],
        "the quiet ports change no section: off and on the same"
    );
    // to the handler's IDLE: the batch's last step closes agent 1's gate
    let (mut a, mut b) = (gated_mcu_running_dsp(&bf, None), gated_mcu_running_dsp(&bf, None));
    let s0 = a.clock().steps;
    let p = a.run_plain(AgentId(1), s0 + K, &[]);
    assert!(p.steps < K && !p.tail && p.halt.is_none(), "{p:?}");
    assert!(a.lle().unwrap().agent.gate().holds(GateReasons::IDLE));
    gated_steps(&mut b, p.steps);
    assert!(
        sections_of(&mut a) == sections_of(&mut b),
        "every section the loop's to the IDLE"
    );
    // declined: the switch off; the MCU's clock running (CTSIMCUCCSR1 <- 0x10)
    let mut c = gated_mcu_running_dsp(&bf, Some(&spin(false)));
    c.set_dsp_batch(false);
    let s0 = c.clock().steps;
    assert_eq!(c.run_plain(AgentId(1), s0 + K, &[]).steps, 0, "the switch off");
    c.set_dsp_batch(true);
    c.fab_mut().write(By::Cpu(MCU_PC), 2, CTSI + 0x30, 0x0010);
    let t = now(&c);
    c.device_phase(t);
    assert_eq!(c.run_plain(AgentId(1), s0 + K, &[]).steps, 0, "the MCU's clock running");
}

/// The boot window's program for a DSP that reads port `port` in a loop: the reset vector to its byte 4, then
/// `MOV port(#port), AC0` and `B` back to it.
fn reading_loop(port: u32) -> Vec<u8> {
    let mut code = vec![0x6A, 0xFF, 0xFF, 0x04];
    let from = code.len();
    ins(&mut code, "1010DDDD MMMMMMMM", &[(b'D', 0), (b'M', PORT16)], Some(port));
    // the branch's offset from its own end back to the loop's first byte (7 bits, two's complement)
    let back = (code.len() - from + 2) as u32;
    ins(&mut code, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
    code
}

/// A batch's device phases and quiet accesses, and every section after it.
type Batched = (u64, u64, Vec<(String, Vec<u8>)>);

/// The DSP-only batch over `K` steps of a DSP reading `port` in a loop, with the quiet ports off and on ([`Batched`]).
fn reading_batches(port: u32) -> [Batched; 2] {
    const K: u64 = 3_000;
    let bf = facts(BOARD);
    let code = reading_loop(port);
    [false, true].map(|quiet| {
        let mut n = gated_mcu_running_dsp(&bf, Some(&code));
        n.set_quiet_ports(quiet);
        let (s0, p0, q0) = (n.clock().steps, n.device_phases(), n.quiet_accesses());
        let p = n.run_plain(AgentId(1), s0 + K, &[]);
        assert_eq!((p.steps, p.tail, p.halt), (K, false, None), "the batch to its budget");
        let ran = n.lle().unwrap().agent.core().instret();
        assert!(ran > 100, "the DSP ran: {ran} instruction(s)");
        (n.device_phases() - p0, n.quiet_accesses() - q0, sections_of(&mut n))
    })
}

/// The DSP's reads of the MFI's latches (`crate::quiet`'s `MfiLatch`) take no device phase: a DSP polling `MFIUPPDONSR`
/// (port `0x848E`), as the 3220's does ~12 K times a guest second while ringing, leaves every section as with the quiet
/// ports off.
#[test]
fn the_dsp_s_reads_of_the_mfi_s_latches_are_quiet() {
    let [(off, _, a), (on, quiet, b)] = reading_batches(0x848E);
    assert!(off > 100, "the quiet ports off: {off} device phase(s)");
    assert!(
        on * 20 < off && quiet > 100,
        "the reads quiet: {on} phase(s) against {off}, {quiet} quiet"
    );
    assert!(a == b, "every section the touched reads'");
}

/// The DSP's reads of the coder's status (`crate::quiet`'s `CoderStatus`) take no device phase: a DSP polling `CODERCR`
/// (port `0x8180`), as the 3220's polls it for the fire code unit's verdict on each paging block while ringing, leaves
/// every section as with the quiet ports off.
#[test]
fn the_dsp_s_reads_of_the_coder_s_status_are_quiet() {
    let [(off, _, a), (on, quiet, b)] = reading_batches(0x8180);
    assert!(off > 100, "the quiet ports off: {off} device phase(s)");
    assert!(
        on * 20 < off && quiet > 100,
        "the reads quiet: {on} phase(s) against {off}, {quiet} quiet"
    );
    assert!(a == b, "every section the touched reads'");
}

/// `CTSIDSPIMSR5` as a DSP port (MCU byte `0x06010062`): its write sets the DSP's mask bits of group 5.
const P_DSPIMSR5: u16 = 0x8031;

/// The repeated-NOP wait and its gate (`ngfxe_cpu_c55x::nopwait`, `crate::lle`): a DSP in the later generation's wait,
/// `RPT #600; NOP`, with `HW_AudioInt` unmasked and masked from outside (taken inside the repeat with INTM clear,
/// pending with it set) and driven in each of the machine's three ways, leaves every section and agent 1's gate as the
/// interpreter does. The core passes the repeats' iterations, and the interleaved batch idles the DSP inside them.
#[test]
fn a_repeated_nop_idles_the_dsp_and_leaves_the_interpreters_state() {
    let bf = facts(BOARD);
    // the boot window: the reset vector to byte 4, the loop; vector 4's record at byte 0x20, its handler `NOP; RETI` at
    // 0x80 (IVPD 0xFFFF: the reset's)
    let code = {
        let mut c = vec![0x6A, 0xFF, 0xFF, 0x04];
        let from = c.len();
        ins(&mut c, "0000110E kkkkkkkk kkkkkkkk", &[(b'k', 600)], None);
        ins(&mut c, "0010000E", &[], None);
        ins(
            &mut c,
            "11100110 MMMMMMMM KKKKKKKK",
            &[(b'M', PORT16), (b'K', 1)],
            Some(1),
        );
        let back = (c.len() - from + 2) as u32;
        ins(&mut c, "0100101E 0LLLLLLL", &[(b'L', 0x80 - back)], None);
        c.resize(0x20, 0x20);
        c.extend_from_slice(&[0x6A, 0xFF, 0xFF, 0x80]);
        c.resize(0x80, 0x20);
        ins(&mut c, "0010000E", &[], None);
        ins(&mut c, "0100100E xxxxx101", &[], None);
        c
    };
    // 0: the MCU gated, step by step; 1: the MCU gated, the DSP-only batch; 2: the MCU running, the interleaved batch
    for (intm, mode) in [(false, 0), (true, 0), (false, 1), (true, 1), (false, 2), (true, 2)] {
        let make = |wait: bool, gate: bool| {
            let mut n = if mode == 2 {
                running_mcu(&bf, Some(&code))
            } else {
                gated_mcu_running_dsp(&bf, Some(&code))
            };
            n.nop_wait_knob(wait, gate);
            // the codec interface's frames (a frame's end raises HW_AudioInt every 3,250 steps)
            n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
            n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
            let core = n.lle_mut().unwrap().agent.core_mut();
            core.regs_mut().ier[0] |= 1 << 4;
            let _ = core.set_mode(ngfxe_cpu_c55x::Mode::Intm, intm);
            n
        };
        let (mut a, mut b, mut c) = (make(true, true), make(true, false), make(false, false));
        // as the machine's sleeping loop: the DSP-only batch while agent 1 runs, else a step; or its interleaved
        // batches
        let drive = |n: &mut UppNode, k: u64| {
            if mode == 2 {
                let _ = interleaved_steps(n, k);
                return;
            }
            let batch = mode == 1;
            let until = n.clock().steps + k;
            while n.clock().steps < until {
                if batch && n.agents()[1].gate().is_open() {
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
        for round in 0..12u64 {
            let k = 700 + 1_337 * (round % 5);
            for n in [&mut a, &mut b, &mut c] {
                // the line up (unmasked) or down (masked) from outside, every other round
                if round % 2 == 1 {
                    dsp_wr(n, if round % 4 == 1 { P_DSPIMCR5 } else { P_DSPIMSR5 }, 0x20);
                }
                drive(n, k);
            }
            assert_eq!(a.clock(), c.clock());
            // the machine's view of agent 1 between calls (the D4SN node table's gate)
            assert_eq!(a.agents()[1].gate(), c.agents()[1].gate(), "round {round}, mode {mode}");
            assert_eq!(b.agents()[1].gate(), c.agents()[1].gate(), "round {round}, mode {mode}");
            let sc = sections_of(&mut c);
            assert!(
                sections_of(&mut a) == sc,
                "round {round}: the gate's sections the interpreter's (INTM {intm}, mode {mode})"
            );
            assert!(
                sections_of(&mut b) == sc,
                "round {round}: the wait's sections the interpreter's (INTM {intm}, mode {mode})"
            );
        }
        let (wa, wb, wc) = (
            a.lle().unwrap().agent.core().nop_waits(),
            b.lle().unwrap().agent.core().nop_waits(),
            c.lle().unwrap().agent.core().nop_waits(),
        );
        assert!(wb.iterations > 1_000 && wc.iterations == 0, "{wb:?} {wc:?}");
        // the node idles the DSP inside the plain batch alone
        let parks = a.lle().unwrap().parks;
        assert!(
            (parks.0 > 3) == (mode == 2) && b.lle().unwrap().parks.0 == 0,
            "mode {mode}: the DSP idled: {parks:?}, {wa:?}"
        );
        assert!(audio_pending(&c), "HW_AudioInt raised");
        // an interrupt's context save left its words under SP (0x3000) with INTM clear; none with it set
        let saved_word = dsp_word(&mut c, 0x2FFF);
        assert_eq!(
            saved_word != 0,
            !intm,
            "INTM {intm}: the stack's word {saved_word:#06x}"
        );
    }
}

/// The DSP port of the codec interface's `UIFCSTR` (`o = 2p`): the only port the poll wait's bus declares steady.
fn uifcstr_port(n: &mut UppNode) -> u16 {
    let ports: Vec<u16> = (0x8000..=0xFFFF)
        .filter(|&p| ngfxe_cpu_c55x::C55xBus::port_steady(n.fab_mut(), p).is_some())
        .collect();
    assert_eq!(ports.len(), 1, "one steady port: {ports:x?}");
    ports[0]
}

/// A passed read is a read (`C55xBus::pass_port_reads`): `n` passed reads of `UIFCSTR` leave the I/O view's reads, the
/// quiet accesses and every section as `n` DSP reads do, with the interface stopped and running. The bus declares the
/// read's answer steady until the frame sync's next edge. Fails if either count is skipped.
#[test]
fn a_passed_read_of_the_frame_sync_is_a_read() {
    let bf = facts(BOARD);
    for running in [false, true] {
        let make = || {
            let mut n = node(&bf, &lle_options(), false);
            if running {
                // the MCU's start and the companion's power (`ngfxe_ip_upp::uif::codec`)
                let now = n.fab().ctx().now;
                let c = &mut n.fab_mut().devs_mut().lle_mut().unwrap().codec;
                c.enabled = true;
                c.set_paths(now, true, false);
                assert!(c.on);
            }
            n
        };
        let (mut a, mut b) = (make(), make());
        let port = uifcstr_port(&mut a);
        let (v, until) = ngfxe_cpu_c55x::C55xBus::port_steady(a.fab_mut(), port).unwrap();
        assert_eq!(v, dsp_rd(&mut a, port), "running {running}: the answer the read's");
        assert_eq!(
            until == u64::MAX,
            !running,
            "running {running}: an edge while the interface runs ({until})"
        );
        let n = 1_000;
        let (q0, r0) = (
            a.quiet_accesses(),
            a.fab().dsp_fabric().unwrap().io_view().counters().n_reads,
        );
        for _ in 0..n {
            assert_eq!(dsp_rd(&mut a, port), v);
        }
        ngfxe_cpu_c55x::C55xBus::pass_port_reads(b.fab_mut(), port, n + 1);
        assert_eq!(a.quiet_accesses() - q0, n, "running {running}: every read quiet");
        assert_eq!(
            a.quiet_accesses(),
            b.quiet_accesses(),
            "running {running}: the quiet accesses"
        );
        let reads = |x: &UppNode| x.fab().dsp_fabric().unwrap().io_view().counters().n_reads;
        assert_eq!(reads(&a) - r0, n);
        assert_eq!(reads(&a), reads(&b), "running {running}: the I/O view's reads");
        assert!(
            sections_of(&mut a) == sections_of(&mut b),
            "running {running}: every section"
        );
    }
}

/// The poll wait and its gate (`ngfxe_cpu_c55x::pollwait`, `crate::lle`'s poll gate): a DSP in the frame-sync wait
/// (`BAND port(#821Fh), #4, TC1`), driven in each of the machine's three ways while the codec interface stops and
/// starts, leaves every section and agent 1's gate as the interpreter does; the interleaved batch idles the DSP in it.
/// Fails if the gate ignores a change in the bus's answer.
#[test]
fn the_poll_wait_idles_the_dsp_and_leaves_the_interpreters_state() {
    let bf = facts(BOARD);
    let boot = poll_boot();
    // the MCU's program (mode 2): counts of 2,000, 20,000 and 15,000, each followed by a write of `UIFCRCR` (0x3C00
    // start, 0 stop, 0x3C00), then a spin
    let mcu = words(&[
        0xE59F_0038,
        0xE59F_1038,
        0xE3A0_3000,
        0xE59F_2034,
        0xE252_2001,
        0x1AFF_FFFD,
        0xE1C0_10B0,
        0xE59F_2028,
        0xE252_2001,
        0x1AFF_FFFD,
        0xE1C0_30B0,
        0xE59F_201C,
        0xE252_2001,
        0x1AFF_FFFD,
        0xE1C0_10B0,
        0xEAFF_FFFE,
        UIF + 0x3A,
        0x0000_3C00,
        2_000,
        20_000,
        15_000,
    ]);
    // 0: the MCU gated, step by step; 1: the MCU gated, the DSP-only batch; 2: the MCU running, the interleaved batch
    for mode in 0..3 {
        let make = |wait: bool, gate: bool| {
            let mut n = if mode == 2 {
                running_mcu(&bf, Some(&boot))
            } else {
                gated_mcu_running_dsp(&bf, Some(&boot))
            };
            lay_poll(&mut n);
            if mode == 2 {
                let base = n.fab().pdram_base() + 0x1000;
                lay(&mut n, base, &mcu);
                reset_cpu(&mut n, base);
                n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
            }
            n.nop_wait_knob(wait, gate);
            n
        };
        let (mut a, mut b, mut c) = (make(true, true), make(true, false), make(false, false));
        let drive = |n: &mut UppNode, k: u64| {
            if mode == 2 {
                let _ = interleaved_steps(n, k);
                return;
            }
            let batch = mode == 1;
            let until = n.clock().steps + k;
            while n.clock().steps < until {
                if batch && n.agents()[1].gate().is_open() {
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
        for round in 0..16u64 {
            for n in [&mut a, &mut b, &mut c] {
                match round {
                    // the companion's paths powered: the MCU's start runs the interface (mode 2: its program's write;
                    // else the write here, between calls)
                    2 if mode != 2 => {
                        n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7;
                        n.fab_mut().write(By::Cpu(MCU_PC), 2, UIF + 0x3A, 0x3C00);
                    }
                    // the paths off: a device phase stops the interface; on again: one starts it
                    8 => n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0,
                    11 => n.fab_mut().devs_mut().uem_mut().reg[reg::AUDIO_CTRL] = 0x3DC7,
                    _ => {}
                }
                drive(n, 5_000 + 1_337 * (round % 5));
            }
            assert_eq!(a.clock(), c.clock());
            assert_eq!(a.agents()[1].gate(), c.agents()[1].gate(), "round {round}, mode {mode}");
            assert_eq!(b.agents()[1].gate(), c.agents()[1].gate(), "round {round}, mode {mode}");
            let sc = sections_of(&mut c);
            assert!(
                sections_of(&mut a) == sc,
                "round {round}: the gate's sections the interpreter's (mode {mode})"
            );
            assert!(
                sections_of(&mut b) == sc,
                "round {round}: the wait's sections the interpreter's (mode {mode})"
            );
        }
        let (pa, pb, pc) = (
            a.lle().unwrap().agent.core().poll_waits(),
            b.lle().unwrap().agent.core().poll_waits(),
            c.lle().unwrap().agent.core().poll_waits(),
        );
        assert!(pc.reads == 0 && pb.confirmed > 0, "mode {mode}: {pb:?} {pc:?}");
        if mode == 1 {
            assert!(pb.reads > 5_000, "mode {mode}: the core passes the reads: {pb:?}");
        }
        let parks = a.lle().unwrap().poll_parks;
        assert!(
            (parks.0 > 3) == (mode == 2) && b.lle().unwrap().poll_parks.0 == 0,
            "mode {mode}: the DSP idled in the poll: {parks:?}, {pa:?}"
        );
        if mode == 2 {
            assert!(parks.1 > 0, "mode {mode}: a sampling released the idled DSP: {parks:?}");
        }
        let codec = &c.fab().devs().lle().unwrap().codec;
        assert!(
            codec.n_starts >= 2 && codec.n_stops >= 1,
            "mode {mode}: the interface started, stopped, started ({} starts, {} stops)",
            codec.n_starts,
            codec.n_stops
        );
    }
}
