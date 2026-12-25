// SPDX-License-Identifier: MPL-2.0

//! The DSP's own DMA on the node (`ngfxe_node_wd2`'s `dma`), started through its ports by programs made here
//! ([`support::two`]): when a transfer's words come and whom its end wakes, every memory the DSP sees in its own order,
//! and code the DMA brings.

mod support;

use support::two::*;

use ngfxe_cpu_c55x::C55xBus;
use ngfxe_emu_core::{Node, Origin, StepNode};
use ngfxe_ip_lead3::dma::Dma;
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::dsp_views::{FLASH_WINDOW, LARGE_RAM, MCU_WINDOW_AT, RAM40, RESET_PAGE};
use ngfxe_node_wd2::levers::TWO_CORES;

const AT: Origin = Origin {
    pc: 0x80_0100,
    lr: 0,
    mode: 0,
};

/// Where the die holds what a transfer brings, and the data word it is there for the DSP.
const IN_THE_DIE: usize = 0x20_0000;
const FLASH_WORDS: u32 = (FLASH_WINDOW + IN_THE_DIE as u32) / 2;
/// A local address, and the data word it is for the DSP's core.
const LOCAL: u32 = 0x195E;
const HERE: u32 = 0x995E;

fn dma(n: &Wd2Node) -> &Dma {
    &n.fab().d.lle.as_deref().unwrap().dma
}

/// Whether the end of a transfer is requested of the DSP.
fn requested(n: &Wd2Node) -> bool {
    n.fab().d.ctsi.pending_of(4) & DMA_END as u16 != 0
}

/// Words no memory holds by itself, in the DSP's order.
fn pattern(count: u32) -> Vec<u8> {
    (0..count)
        .flat_map(|k| 0x5A01_u16.wrapping_add(3 * k as u16).to_be_bytes())
        .collect()
}

/// Steps the node until `there`.
fn until(n: &mut Wd2Node, there: impl Fn(&Wd2Node) -> bool) {
    for _ in 0..200_000 {
        if there(n) {
            return;
        }
        let next = n.clock().steps + 1;
        run(n, next);
    }
    panic!("not there after 200,000 steps: {:?}", dma(n));
}

/// The words come together when the transfer is over, a step for each after its start; its end wakes the DSP from its
/// `IDLE` and names the channel, once. The next one runs as the first.
#[test]
fn a_transfer_s_words_come_at_its_end_which_wakes_the_dsp() {
    const COUNT: u32 = 447;
    let words = pattern(COUNT);
    let program = at_its_dma(&|p| transfer(p, 2, COUNT, LOCAL, FLASH_WORDS, 0x0201));
    let make = || {
        let mut n = build(&mcu(57), &program);
        in_the_flash(&mut n, IN_THE_DIE, &words);
        n
    };
    let mut n = make();
    until(&mut n, |n| dma(n).n_started == 1);
    let due = dma(&n).due();
    assert!(due > n.clock().steps + u64::from(COUNT) - 2, "a step a word");
    run(&mut n, due - 1);
    assert_eq!((dma(&n).n_done, own(&n, HERE), requested(&n)), (0, 0, false));
    assert!(!n.agents()[1].gate().is_open(), "the DSP rests");
    run(&mut n, due);
    assert_eq!((dma(&n).n_done, dma(&n).n_words, dma(&n).n_refused), (1, 447, 0));
    for k in 0..COUNT {
        assert_eq!(own(&n, HERE + k), 0x5A01 + 3 * k as u16, "word {k}");
    }
    assert_eq!((own(&n, HERE - 1), own(&n, HERE + COUNT)), (0, 0), "and no other");
    assert!(requested(&n));
    until(&mut n, |n| own(n, ENDS) == 1);
    assert_eq!(own(&n, ENDED), 1 << 2, "the channel");
    until(&mut n, |n| dma(n).n_done == 2);
    let last = n.clock().steps + 100_000;
    run(&mut n, last);
    let ends = own(&n, ENDS);
    assert!(
        ends > 100 && u64::from(ends) + 1 >= dma(&n).n_done,
        "{ends} met: {:?}",
        dma(&n)
    );
    // and at the same steps with the switches on
    let [batches, blocks] = same(
        &|| stacked(make(), CODE),
        [&[], &[BLOCKS]],
        &[2_001, 33_331, 80_003, 200_009],
    );
    for n in [batches, blocks] {
        assert!(dma(&n).n_done > 100, "{:?}", dma(&n));
    }
}

/// `f` with the DSP running over the fabric.
fn running<T>(n: &mut Wd2Node, f: impl FnOnce(&mut ngfxe_node_wd2::fabric::Fab) -> T) -> T {
    n.fab_mut().running = true;
    let r = f(n.fab_mut());
    n.fab_mut().running = false;
    r
}

/// A transfer to its end, its registers written from outside: the words it moved and those refused.
fn moved(n: &mut Wd2Node, count: u16, local: u16, ext: u32, ctrl: u16) -> (u64, u64) {
    let (done, before) = (dma(n).n_done, (dma(n).n_words, dma(n).n_refused));
    running(n, |f| {
        for (port, v) in [
            (0x1810, 4),
            (0x1812, count),
            (0x1814, local),
            (0x1816, ext as u16),
            (0x1815, (ext >> 16) as u16),
            (0x1810, ctrl),
        ] {
            C55xBus::io_write(f, port, v, AT).unwrap();
        }
    });
    until(n, |n| dma(n).n_done == done + 1);
    (dma(n).n_words - before.0, dma(n).n_refused - before.1)
}

/// A block out to each memory and back is as the DSP's own accesses have it there, the SDRAM's and the die's words the
/// MCU's halfwords. No word goes into the die, to a place nothing decodes or past the local port's reach; such a transfer
/// ends too.
#[test]
fn a_transfer_meets_each_memory_in_its_order() {
    const N: u16 = 24;
    let mut n = build(&[0xEAFF_FFFE], &idles());
    in_the_flash(&mut n, IN_THE_DIE, &pattern(u32::from(N)));
    let word = |n: &mut Wd2Node, w: u32| running(n, |f| C55xBus::read(f, w, AT).unwrap());
    let fill = |n: &mut Wd2Node, from: u16| {
        for k in 0..N {
            running(n, |f| {
                C55xBus::write(f, HERE + u32::from(k), from.wrapping_mul(k + 1), AT).unwrap()
            });
        }
    };
    let (out, back) = (0x0241, 0x0201);
    for (what, ext) in [
        ("the internal RAM", 0x0800),
        ("the API RAM", 0x6400),
        ("the 32 KiB", RAM40 / 2 + 8),
        ("the large RAM's own part", LARGE_RAM / 2 + 0x800),
        ("the large RAM the MCU sees", (LARGE_RAM + MCU_WINDOW_AT) / 2 + 0x800),
        ("the SDRAM", dsp_word(0x0A10_0000)),
        ("the reset vector's page", RESET_PAGE / 2 + 8),
    ] {
        fill(&mut n, 0x0107);
        assert_eq!(moved(&mut n, N, LOCAL as u16, ext, out), (u64::from(N), 0), "{what}");
        for k in 0..N {
            assert_eq!(word(&mut n, ext + u32::from(k)), 0x0107 * (k + 1), "{what}, word {k}");
        }
        fill(&mut n, 0);
        assert_eq!(moved(&mut n, N, LOCAL as u16, ext, back), (u64::from(N), 0), "{what}");
        for k in 0..N {
            assert_eq!(own(&n, HERE + u32::from(k)), 0x0107 * (k + 1), "{what} back, word {k}");
        }
    }
    let halfword = |n: &Wd2Node, k: u32| {
        let b = n.fab().peek(0x0A10_0000 + 2 * k, 2).unwrap();
        u16::from_le_bytes([b[0], b[1]])
    };
    assert_eq!(
        [0, 1, 2].map(|k| halfword(&n, k)),
        [0x0107, 0x020E, 0x0315],
        "the MCU's"
    );
    let hole = {
        let d = n.fab().dsp.as_deref().unwrap();
        (0..0x0100_0000u32)
            .step_by(0x1000)
            .find(|&b| d.mem_region_peek(b).is_none())
            .expect("a byte no region decodes")
            / 2
    };
    let none = (0, u64::from(N));
    assert_eq!(moved(&mut n, N, LOCAL as u16, FLASH_WORDS, out), none, "into the die");
    assert_eq!(moved(&mut n, N, LOCAL as u16, hole, back), none, "from nowhere");
    assert_eq!(moved(&mut n, N, 0x8000, FLASH_WORDS, back), none, "past the local port");
    assert_eq!(moved(&mut n, N, 0x7FF8, FLASH_WORDS, back), (8, 16), "through its end");
    assert_eq!(own(&n, 0xFFF8), 0x5A01, "the die's word as the DSP reads it");
    assert_eq!(moved(&mut n, N, LOCAL as u16, FLASH_WORDS, back), (u64::from(N), 0));
    assert_eq!(own(&n, HERE + 1), 0x5A04, "the die unchanged");
}

/// The DMA writes over a loop the DSP runs: from the transfer's end on the DSP runs what came, though its core keeps its
/// bundles decoded and its translator the loop as a block.
#[test]
fn the_dsp_runs_the_code_its_dma_brought() {
    const RUN_AT: u32 = 2 * HERE;
    let turn = |number: u32| {
        let mut p = Vec::new();
        work(&mut p, 3);
        ins(
            &mut p,
            "11110111 MMMMMMMM KKKKKKKK KKKKKKKK",
            &[(b'M', ABS23), (b'K', number)],
            Some(SUM),
        );
        add_one(&mut p, TURNS);
        p.extend_from_slice(&far(RUN_AT));
        p
    };
    let mut start = Vec::new();
    transfer(&mut start, 0, 3_000, LOCAL, FLASH_WORDS, 0x0201);
    start.extend_from_slice(&far(RUN_AT));
    let make = || {
        let mut n = build(&mcu(57), &start);
        in_the_flash(&mut n, IN_THE_DIE, &turn(9));
        let f = n.fab_mut();
        let iram = f.dsp.as_deref().unwrap().iram;
        let old = turn(1);
        f.mem.stores.bytes_mut(iram)[RUN_AT as usize..][..old.len()].copy_from_slice(&old);
        stacked(n, CODE)
    };
    let mut n = make();
    until(&mut n, |n| dma(n).n_done == 1);
    let turns = own(&n, TURNS);
    assert!(turns > 20 && own(&n, SUM) == turns, "the old loop until then");
    for n in same(&make, [&[], &[BLOCKS]], &[1_001, 3_301, 20_011]) {
        let (all, sum) = (own(&n, TURNS), own(&n, SUM));
        assert!(
            all > 5 * turns && sum > 7 * all,
            "{sum} in {all} turns, {turns} of them old"
        );
    }
}

/// The MCU waits at its own timer while the DSP rests and its DMA works: nobody passes the transfer's end.
#[test]
fn a_transfer_ends_in_its_step_while_both_cores_rest() {
    const COUNT: u32 = 611;
    let program = at_its_dma(&|p| transfer(p, 0, COUNT, LOCAL, FLASH_WORDS, 0x0201));
    for how in [Meets::Taken, Meets::Waited] {
        let make = || {
            let mut n = build(&at_the_timer(4_001, 5, how), &program);
            in_the_flash(&mut n, IN_THE_DIE, &pattern(COUNT));
            n
        };
        let [n] = same(&make, [&[]], &[2_001, 33_331, 80_003, 200_009]);
        assert!(own(&n, ENDS) > 100, "{how:?}: {:?}", dma(&n));
        assert_eq!(own(&n, HERE + COUNT - 1), 0x5A01 + 3 * (COUNT as u16 - 1), "{how:?}");
        assert!(n.fab().word(0x0A00_1020).unwrap() > 50, "{how:?}: the MCU's timer");
    }
}

/// A port of the DMA's brings a DSP on a processor core of its own home, and there it stays until the words have come.
#[test]
fn a_transfer_is_made_with_the_dsp_at_home() {
    // longer than the pause after it came home twice, for the DMA's setup and for the first transfer: past that only the
    // transfer keeps it there. Each one brings the same words, so the first is looked at before the second ends.
    const COUNT: u32 = 20_001;
    let program = at_its_dma(&|p| {
        for _ in 0..3 {
            work(p, 3_000);
        }
        transfer(p, 2, COUNT, LOCAL, FLASH_WORDS, 0x0201);
    });
    let make = || {
        // an MCU at the large RAM would have it home before the port does
        let mut n = build(&at_the_timer(4_001, 57, Meets::Taken), &program);
        in_the_flash(&mut n, IN_THE_DIE, &pattern(COUNT));
        n
    };
    let apart = [TWO_CORES, "two-cores.idle", "two-cores.turns"];
    let [n] = same(&make, [&apart], &[2_001, 33_331, 80_003, 400_009]);
    let s = n.two_cores_stats();
    assert!(dma(&n).n_done > 5, "{:?}", dma(&n));
    assert!(s.outs > 3 && s.homes[3] > 3 && s.late == 0, "{s:?}");
}
