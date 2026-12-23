// SPDX-License-Identifier: MPL-2.0

//! The DSP's quiet ports (`ngfxe_node_wd2`'s `quiet`) against the machine's own steps, on programs made here
//! ([`support::two`]).

mod support;

use support::two::*;

use ngfxe_ip_upp::ctsi::{dsp, iidr_off, tdma};
use ngfxe_ip_upp::{coder, mfi, scu, uif};
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::levers::{DSP_BATCH, QUIET_PORTS};
use ngfxe_subsys_lead3::bus::Lead3Host;

/// The blocks' first ports: the 2G body's CTSI, coder, UIF, SCU and MFI.
const CTSI0: u32 = 0x8000;
const CODER: u32 = 0x8180;
const UIF: u32 = 0x8200;
const SCU: u32 = 0x8380;
const MFI: u32 = 0x8480;
/// The RHEA bridge's `RHEA_ICR`.
const ICR: u32 = 1;

/// The rows apart, then all of them, then with the DSP's batch.
const ROWS: [&[&str]; 10] = [
    &["quiet-ports.rx-fifo"],
    &["quiet-ports.tx-fifo"],
    &["quiet-ports.mfi-program"],
    &["quiet-ports.mfi-latch"],
    &["quiet-ports.coder-scu"],
    &["quiet-ports.codec"],
    &["quiet-ports.ctsi"],
    &["quiet-ports.rhea"],
    &[QUIET_PORTS],
    &[QUIET_PORTS, DSP_BATCH],
];

/// The DSP at each row's ports, with its own steps between: what it reads in its memory from `0x3020` on, its turns at
/// `0x3000`.
fn at_the_ports() -> Vec<u8> {
    let mut p = Vec::new();
    let reads = [
        MFI + mfi::RXSR / 2,
        MFI + 0x012 / 2,
        MFI + mfi::SIOAAR / 2,
        CODER + coder::CR / 2,
        SCU + scu::AR / 2,
        UIF + uif::CTDB / 2,
        UIF + uif::CSTR / 2,
        CTSI0 + dsp::dsp_imcr(4) / 2,
        CTSI0 + iidr_off(4) / 2,
        CTSI0 + dsp::RTCSR / 2,
        CTSI0 + tdma::FTC / 2,
        ICR,
    ];
    let writes = [
        (MFI + mfi::tx::TXSR / 2, 0x1234),
        (MFI + mfi::fsm::RXPTR / 2, 0),
        (MFI + mfi::fsm::FPRAR / 2, 0x0055),
        (MFI + mfi::SIOALDR / 2, 0x0AA0),
        (SCU + scu::LDR / 2, 0x0F0F),
        (UIF + uif::CRDB / 2, 0x0102),
        (CTSI0 + dsp::dsp_imsr(6) / 2, 0x0400),
        (CTSI0 + dsp::dsp_imcr(6) / 2, 0x0400),
        (CTSI0 + tdma::SCSBFTCR / 2, 0x7FFF),
        (ICR, 1),
    ];
    for (k, port) in (0u32..).zip(reads) {
        from_port(&mut p, port, 0x3020 + k);
        work(&mut p, 1 + k);
    }
    for (k, (port, v)) in (0u32..).zip(writes) {
        port16(&mut p, port, v);
        work(&mut p, 2 + 3 * k);
    }
    add_one(&mut p, 0x3000);
    p.extend_from_slice(&far(CODE));
    p
}

/// The quiet accesses `n` counted.
fn quiet(n: &Wd2Node) -> u64 {
    n.fab().quiet_accesses()
}

/// Each row's ports beside an MCU at work and one that waits: the same state, fewer events.
#[test]
fn each_row_s_ports_leave_the_node_as_it_was() {
    for code in [mcu(57), at_the_timer(4_001, 30, Meets::Waited)] {
        let p = at_the_ports();
        let all = same(&|| build(&code, &p), ROWS, &[2_001, 33_331, 200_009]);
        for (n, row) in all.iter().zip(ROWS) {
            assert!(own(n, 0x3000) > 10 && quiet(n) > 10, "{row:?}: {}", quiet(n));
        }
        let events = |n: &Wd2Node| n.fab().dsp.as_deref().unwrap().events;
        let [first, .., every, _] = &all;
        assert!(
            quiet(every) > 200 && events(every) * 4 < events(first),
            "{}",
            quiet(every)
        );
    }
}

/// The timing engine's compare armed a few quarter bits ahead, again and again: each match wakes the DSP in its step.
#[test]
fn a_compare_armed_near_is_met_in_its_step() {
    let mut a = Vec::new();
    put(&mut a, 0x18, 0x1000); // SP
    put(&mut a, 0x4C, 0x1100); // SSP
    put(&mut a, 0x00, 1 << 10); // IER0: vector 10
    port16(&mut a, CTSI0 + dsp::dsp_imcr(6) / 2, 1 << 10);
    port16(&mut a, CTSI0 + tdma::FTCLR / 2, 4_999); // a TDMA frame
    let top = CODE + a.len() as u32;
    for k in 0..12 {
        // past the step of the acknowledge, whose device phase would weigh the dues again
        work(&mut a, 4);
        port16(&mut a, CTSI0 + tdma::FTCITR / 2, 400 + 9 * k);
        idle(&mut a);
        put(&mut a, 0x01, 1 << 10); // IFR0
        add_one(&mut a, FRAMES);
        port16(&mut a, CTSI0 + iidr_off(6) / 2, 1 << 10);
    }
    a.extend_from_slice(&far(top));
    for code in [mcu(57), at_the_timer(90_001, 9, Meets::Waited)] {
        let every = same(
            &|| build(&code, &a),
            [&[QUIET_PORTS], &[QUIET_PORTS, DSP_BATCH]],
            &[2_001, 150_001, 400_009],
        );
        for n in &every {
            assert!(own(n, FRAMES) > 20 && quiet(n) > 20, "{} {}", own(n, FRAMES), quiet(n));
        }
    }
}

/// A mask of the DSP's opened over a frame's request that waits: the interrupt is taken at that step's end.
#[test]
fn a_mask_opened_over_a_request_interrupts_in_its_step() {
    let turn = |a: &mut Vec<u8>| {
        port16(a, CTSI0 + dsp::dsp_imsr(4) / 2, AUDIO);
        work(a, 300);
        port16(a, CTSI0 + dsp::dsp_imcr(4) / 2, AUDIO);
        work(a, 21);
        add_one(a, 0x3000);
    };
    for code in [mcu(57), at_the_timer(200_003, 9, Meets::Waited)] {
        let every = same(
            &|| interrupted_at(&code, 0x1000, 0x1100, &turn),
            [&[QUIET_PORTS], &[QUIET_PORTS, DSP_BATCH]],
            &[2_001, 40 * FRAME_STEPS + 7, 90 * FRAME_STEPS + 7],
        );
        for n in &every {
            assert!(own(n, FRAMES) > 20 && quiet(n) > 40, "{} {}", own(n, FRAMES), quiet(n));
        }
    }
}
