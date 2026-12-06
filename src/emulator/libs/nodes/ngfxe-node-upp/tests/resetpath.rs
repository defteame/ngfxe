// SPDX-License-Identifier: MPL-2.0

//! The tail of the firmware's `hw_reset_generate`, run one instruction at a time on the node's core against the real
//! STI and CTSI. It is hand-assembled from the published disassembly; the poll's nine halfwords are the image's
//! encodings, produced by assembling, not copied. The node's `sw_reset` takes the latched request at the instruction
//! boundary (the runner's item 20c). `ngfxe-ip-upp` tests the decode, the reason tagging, the STI register and the
//! state round trip.

mod support;

use ngfxe_emu_core::{AgentId, Node, StepNode, Time};
use ngfxe_ip_upp::reset_latch::{CODE_ALT, CODE_COMMON, REASON_ALT, ResetEvent};
use ngfxe_ip_upp::sti::STI_BASE;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::inspect::Insides as _;
use support::{halves, lay, node, reset_cpu, words};

/// The program's addresses: the ARM prologue, the Thumb loop, the literals.
const ENTRY: u32 = 0x0000_1000;
const LOOP_VA: u32 = 0x0000_1014;
const MOVS_VA: u32 = 0x0000_1026;
const STRH_VA: u32 = 0x0000_1028;
const SPIN_VA: u32 = 0x0000_102A;
const LIT_STI: u32 = 0x0000_1038;
const LIT_CTSI: u32 = 0x0000_103C;
/// The bound the firmware seeds the down-counter with (`movs r3,#1 / lsls r3,r3,#0xa`) \[C\] flash `0x0134CF66`.
const POLL_BOUND: u64 = 0x400;
/// The reason byte for a software reset.
const FTD_SW_RESET: u32 = 0x04;

/// Lays `hw_reset_generate`'s tail with `code` (4, or 8 for reason 0x0C) and resets the CPU at its entry.
fn build(bit8: bool, code: u16, reason: u32) -> UppNode {
    let mut n = node("rh20-0901", 0x0100_0100);
    lay(
        &mut n,
        ENTRY,
        &words(&[
            0xE59F_2030, // 0x1000  ldr r2,[pc,#0x30]   ; r2 = [0x1038] = STI
            0xE59F_4030, // 0x1004  ldr r4,[pc,#0x30]   ; r4 = [0x103C] = CTSI
            0xE3A0_3B01, // 0x1008  mov r3,#0x400       ; the down-counter seed
            0xE28F_0001, // 0x100C  add r0,pc,#1        ; -> 0x1015, Thumb
            0xE12F_FF10, // 0x1010  bx  r0
        ]),
    );
    lay(
        &mut n,
        LOOP_VA,
        &halves(&[
            0x1C18, // 0x1014  adds r0,r3,#0     ; loop head
            0x3801, // 0x1016  subs r0,#1        ; the decrement
            0x1C19, // 0x1018  adds r1,r3,#0     ; the PRE-decrement copy
            0x1C03, // 0x101A  adds r3,r0,#0     ; commit the decrement
            0x2900, // 0x101C  cmp  r1,#0        ; ...and test the COPY
            0xD002, // 0x101E  beq  0x1026       ; -> store, WITHOUT polling
            0x8810, // 0x1020  ldrh r0,[r2]      ; STI+0x0000
            0x05C0, // 0x1022  lsls r0,r0,#0x17  ; bit 8 -> N
            0xD5F6, // 0x1024  bpl  0x1014       ; clear => round again
            0x2004, // 0x1026  movs r0,#4        ; patched below
            0x8020, // 0x1028  strh r0,[r4]      ; CTSI+0x0000 = 4 or 8
            0xE7FE, // 0x102A  b    0x102A       ; the terminal self-branch
        ]),
    );
    lay(&mut n, MOVS_VA, &halves(&[0x2000 | (code & 0xFF)]));
    lay(&mut n, LIT_STI, &STI_BASE.to_be_bytes());
    lay(&mut n, LIT_CTSI, &ngfxe_ip_upp::ctsi::BASE.to_be_bytes());
    reset_cpu(&mut n, ENTRY);
    let rp = n.fab_mut().devs_mut().resetpath_mut();
    rp.sti.set_bit8(bit8);
    rp.latch.note_reason(reason);
    n
}

/// What a run saw.
#[derive(Default)]
struct RunStats {
    steps: u64,
    loop_heads: u64,
    spins: u64,
    sti_reads: u64,
    took: bool,
    ev: ResetEvent,
}

/// Steps one instruction at a time (items 6-16), counting loop heads and self-branches, until a request is latched.
fn run(n: &mut UppNode, budget: u64) -> RunStats {
    let mut st = RunStats::default();
    for _ in 0..budget {
        let pc = n.cpu().exec_pc();
        if pc == LOOP_VA {
            st.loop_heads += 1;
        }
        if pc == SPIN_VA {
            st.spins += 1;
        }
        let _ = n.run_agent(AgentId(0), Time(u64::MAX));
        st.steps += 1;
        let rp = n.fab().devs().resetpath();
        if rp.latch.pending {
            st.sti_reads = rp.sti.n_sti_reads;
            st.ev = rp.latch.last;
            st.took = n.sw_reset().is_some();
            return st;
        }
    }
    st
}

/// Bit 8 set (the shipping default): `bpl` falls through on the first pass, and the store is latched after
/// 5 ARM + 9 + 2 instructions.
#[test]
fn bit8_set_exits_immediately() {
    let mut n = build(true, CODE_COMMON, FTD_SW_RESET);
    let st = run(&mut n, 20_000);
    assert!(st.took, "the store must reach the reset latch");
    assert_eq!(st.loop_heads, 1);
    assert_eq!(st.sti_reads, 1);
    assert_eq!(st.spins, 0);
    assert_eq!(st.ev.code, CODE_COMMON);
    assert_eq!(st.ev.reason, FTD_SW_RESET);
    assert!(st.ev.reason_known);
    assert_eq!(n.fab().devs().resetpath().latch.n_reason_mismatch, 0);
    assert_eq!(n.fab().devs().resetpath().latch.n_reset, 1);
    assert_eq!(st.steps, 5 + 9 + 2);
    // the store's pc is the raw ARM_PC: in Thumb it leads the executing instruction by 4
    assert_eq!(st.ev.pc, STRH_VA + 4);
}

/// Bit 8 clear: 1025 loop heads and 1024 STI reads, then the store. The 1025th pass tests the pre-decrement counter,
/// finds zero and exits without polling.
#[test]
fn bit8_clear_is_bounded_at_1025() {
    let mut n = build(false, CODE_ALT, REASON_ALT);
    let st = run(&mut n, 20_000);
    assert!(
        st.took,
        "a bit-8-clear model must still reach the store: the poll is bounded, it does not spin forever"
    );
    assert_eq!(st.loop_heads, POLL_BOUND + 1, "1025");
    assert_eq!(st.sti_reads, POLL_BOUND, "1024");
    assert_eq!(
        st.loop_heads,
        st.sti_reads + 1,
        "heads = polls + 1: the extra pass is on the exit side"
    );
    assert_eq!(st.spins, 0);
    assert_eq!(st.ev.code, CODE_ALT);
    assert_eq!(st.ev.reason, REASON_ALT);
    assert_eq!(n.fab().devs().resetpath().latch.n_reason_mismatch, 0);
    // 5 ARM + 1024 nine-instruction passes + one six-instruction exit pass + movs + strh
    assert_eq!(st.steps, 5 + POLL_BOUND * 9 + 6 + 2);
}

/// The terminal self-branch never executes: the latch is taken at the boundary after the `strh`.
#[test]
fn the_self_branch_never_runs() {
    let mut n = build(true, CODE_COMMON, FTD_SW_RESET);
    let st = run(&mut n, 4000);
    assert!(st.took);
    assert!(
        st.spins <= 1,
        "hw_reset_generate must never execute its terminal self-branch more than once"
    );
    assert_eq!(st.spins, 0);
    let rp = &n.fab().devs().resetpath().latch;
    assert_eq!((rp.n_reset, rp.n_taken), (1, 1));
    // the node performed the requested reset
    assert_eq!(n.fab().power().n_sw_resets, 1);
}
