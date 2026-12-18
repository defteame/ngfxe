// SPDX-License-Identifier: MPL-2.0

//! The DSP translator's read refusals against the bus. A block leaves a data read to the interpreter where
//! `Fab::dsp_read_refused` says so; it must say so exactly where `C55xBus::read` (`ngfxe_node_tiku::dsp_bus`, over
//! `ngfxe_subsys_lead3::bus`) refuses, stalls, or counts the read as an event. That holds for each DSP, on every data word
//! class the node knows, in each state that changes the answer. A block's long read of another page (its ports'
//! `data_read2`) is the bus's two reads.

mod support;

use ngfxe_cpu_c55x::{BusFault, C55xBus};
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::Origin;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_node_tiku::dsp_views::{API_RAM, FLASH_BASE, SDRAM_WINDOW, SHARED_RAM, SHARED_SEEN_WORDS};
use ngfxe_node_tiku::{NODE, NOR_SLOT, TikuBuilder, TikuNode, TikuOptions, board_facts};
use ngfxe_part_mem::nor::die::mode;
use ngfxe_products_tiku::products::rh12::RH12_0660;
use ngfxe_subsys_lead3::instance::{MEM, RingsGate};
use ngfxe_xlat::exec::Access;
use ngfxe_xlat_c55x::dispatch::Ram;

/// A read's origin (the pc a refusal's line names).
const AT: Origin = Origin {
    pc: 0x8300C0,
    lr: 0,
    mode: 0,
};

/// The node on an erased die, both DSPs held as at power-on.
fn node() -> TikuNode {
    let r = ResolvedNode::of(&RH12_0660, NODE).unwrap();
    let die = vec![0xFF; board_facts(&r).unwrap().nor_bytes];
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: NOR_SLOT,
        bytes: die.into_boxed_slice(),
    });
    TikuBuilder::build(
        &r,
        &NodeBuildOptions::default(),
        &TikuOptions::default(),
        support::Quiet::off(),
        media,
        &Accel::default(),
    )
    .unwrap()
}

/// DSP `k`'s read of data word `w`, the predicate asked first: whether it refused the read, the read's answer, and
/// whether the read moved the DSP's events.
fn both(n: &mut TikuNode, k: usize, w: u32) -> (bool, Result<u16, BusFault>, bool) {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    let refused = f.dsp_read_refused(w);
    let events = f.dsps[k].events;
    let r = C55xBus::read(f, w, AT);
    let moved = f.dsps[k].events != events;
    f.running = 0;
    (refused, r, moved)
}

/// The predicate refuses `w` exactly where the read fails or is an event; the read's answer for the case's assertion.
fn agree(n: &mut TikuNode, case: &str, k: usize, w: u32) -> Result<u16, BusFault> {
    let (refused, r, moved) = both(n, k, w);
    assert_eq!(
        refused,
        r.is_err() || moved,
        "{case}, DSP {k}, data word {w:#08X}: dsp_read_refused says {refused}, the read {r:?} (an event: {moved})"
    );
    r
}

/// Every data word class, for each DSP, in each state that changes the answer: the die in its array or answering
/// anything else, the rings' gate open, holding the DSP or stalling its API RAM.
#[test]
fn the_translator_s_read_refusals_are_the_bus_s() {
    let mut n = node();
    let unmapped = (0..0x0100_0000u32)
        .step_by(0x1000)
        .map(|b| b / 2)
        .find(|&w| (0..2).all(|k| n.fab().dsps[k].mem_region_peek(w * 2).is_none()))
        .expect("a data word no region decodes");
    let (iram, block, sdram, flash) = (0x800, 0x40_0000, SDRAM_WINDOW / 2, FLASH_BASE / 2);
    let (api, shared, past) = (
        API_RAM / 2,
        SHARED_RAM / 2 + 0x100,
        SHARED_RAM / 2 + SHARED_SEEN_WORDS + 8,
    );
    for k in 0..2 {
        assert_eq!(agree(&mut n, "nothing decodes", k, unmapped), Err(BusFault::Unmapped));
        for (case, w) in [
            ("the internal RAM", iram),
            ("the block the MCU's window shows", block),
            ("the SDRAM window", sdram),
            ("the API RAM", api),
            ("the shared RAM", shared),
            ("the flash window, the die in its array", flash),
        ] {
            assert!(agree(&mut n, case, k, w).is_ok(), "{case}, DSP {k}: a plain read");
        }
        // past the firmware's reach: answered, but an event and a printed line, so the interpreter's
        let (refused, r, moved) = both(&mut n, k, past);
        assert!(
            refused && r.is_ok() && moved,
            "past the shared RAM's reach: {refused} {r:?} {moved}"
        );
    }
    // the die answering its identification, then its status: the flash window refuses, the rest reads on
    for m in [mode::ID, mode::STATUS] {
        n.fab_mut().d.nor.nor.mode = m;
        for k in 0..2 {
            assert_eq!(
                agree(&mut n, "the flash window, the die out of its array", k, flash),
                Err(BusFault::Refused)
            );
            assert!(agree(&mut n, "the shared RAM, the die out of its array", k, shared).is_ok());
        }
    }
    n.fab_mut().d.nor.nor.mode = mode::ARRAY;
    // the rings' gate: holding the whole DSP (its bit clear), the reads answer as before; stalling the API RAM, they
    // stall there alone
    for (gate, stalls) in [(RingsGate::Run, false), (RingsGate::Access, true)] {
        n.set_rings_gate(gate);
        for k in 0..2 {
            let r = agree(&mut n, "the API RAM, its system-select bit clear", k, api);
            assert_eq!(
                r == Err(BusFault::Stall),
                stalls,
                "the API RAM under {gate:?}, DSP {k}: {r:?}"
            );
            assert!(agree(&mut n, "the internal RAM under the gate", k, iram).is_ok());
        }
    }
}

/// What a DSP's reads leave on the node: its events, its memory view's counts, its waits not taken.
fn marks(n: &TikuNode, k: usize) -> (u64, u64, u64, u64, u64) {
    let d = &n.fab().dsps[k];
    let c = d.views[MEM].counters();
    (d.events, c.n_reads, c.n_writes, c.n_unmapped, d.wait)
}

/// DSP `k`'s long read of `w` as the interpreter makes it (`Exec::read32`), each word asked of the predicate first:
/// the two words (`None` where the predicate refuses either), then the waits.
fn long_by_bus(n: &mut TikuNode, k: usize, w: u32) -> (Option<(u16, u16)>, u64) {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    let got = if f.dsp_read_refused(w) || f.dsp_read_refused(w ^ 1) {
        None
    } else {
        let hi = C55xBus::read(f, w, AT).expect("a read the predicate lets through");
        let lo = C55xBus::read(f, w ^ 1, AT).expect("a read the predicate lets through");
        Some((hi, lo))
    };
    let wait = C55xBus::take_wait(f);
    f.running = 0;
    (got, wait)
}

/// DSP `k`'s long read of `w` through a block's ports (`Ports::data_read2`): the answer, then the waits the ports held.
fn long_by_ports(n: &mut TikuNode, k: usize, w: u32) -> ((u32, Access), u64) {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    let mut out = ((0, Access::Refused), u64::MAX);
    f.with_parts(&mut |_, p| {
        let r = p.data_read2(w, AT.pc);
        out = (r, p.take_wait());
    });
    f.running = 0;
    out
}

/// **A block's long read of another page** (a far `dbl(Lmem)`, `Ports::data_read2`) is the interpreter's two reads in
/// one access: the word at `w`, then the one at `w ^ 1` (an odd `w`'s second the word below), the first in the high
/// half, the waits and every count theirs, the accesses in their order (a step observer's record); refused, with
/// nothing read or counted, where the predicate refuses either word. For each DSP, at even and odd words of every
/// class, the words around each made distinct first.
#[test]
fn a_long_read_through_a_block_s_ports_is_the_bus_s_two_reads() {
    let (mut a, mut b) = (node(), node());
    let unmapped = (0..0x0100_0000u32)
        .step_by(0x1000)
        .map(|b| b / 2)
        .find(|&w| (0..2).all(|k| a.fab().dsps[k].mem_region_peek(w * 2).is_none()))
        .expect("a data word no region decodes");
    let past = SHARED_RAM / 2 + SHARED_SEEN_WORDS + 8;
    let written = [
        ("the block's own part", 0x41_0200),
        ("the block the MCU's window shows", 0x40_0200),
        ("the SDRAM window", SDRAM_WINDOW / 2 + 0x10),
        ("the API RAM", API_RAM / 2 + 0x10),
        ("the shared RAM", SHARED_RAM / 2 + 0x100),
    ];
    let read_only = [
        ("the flash window, the die in its array", FLASH_BASE / 2 + 0x10),
        ("past the shared RAM's reach", past),
        ("nothing decodes", unmapped),
    ];
    let mut checked = [0u32; 3];
    for k in 0..2 {
        // the words around each written alike on both nodes: four values apart
        for (_, w0) in written {
            for (i, w) in (w0 - 1..w0 + 3).enumerate() {
                let v = 0x1357 + (k as u16) * 0x1000 + (i as u16) * 0x0101;
                for n in [&mut a, &mut b] {
                    let f = n.fab_mut();
                    f.running = 1 + k as u8;
                    let _ = C55xBus::take_wait(f);
                    let _ = C55xBus::write(f, w, v, AT);
                    let _ = C55xBus::take_wait(f);
                    f.running = 0;
                }
            }
        }
        assert_eq!(marks(&a, k), marks(&b, k), "DSP {k}: the writes left the nodes apart");
        for (case, w0) in written.iter().chain(read_only.iter()).copied() {
            for w in [w0, w0 + 1] {
                let what = format!("{case}, DSP {k}, data word {w:#08X}");
                // a step observer on both: each access recorded in its order
                for n in [&mut a, &mut b] {
                    n.fab_mut().dsps[k].steps = Some(Vec::new());
                }
                let (bus, bus_wait) = long_by_bus(&mut a, k, w);
                let ((v, access), ports_wait) = long_by_ports(&mut b, k, w);
                match bus {
                    None => {
                        assert_eq!((v, access), (0, Access::Refused), "{what}: the ports did not refuse");
                        checked[0] += 1;
                    }
                    Some((hi, lo)) => {
                        assert_eq!(v, u32::from(hi) << 16 | u32::from(lo), "{what}: the long word");
                        assert_ne!(access, Access::Refused, "{what}: the ports refused");
                        assert!(bus_wait == 0 || access == Access::Waited, "{what}: a wait not answered");
                        checked[1 + usize::from(bus_wait != 0)] += 1;
                    }
                }
                assert_eq!(bus_wait, ports_wait, "{what}: the waits");
                assert_eq!(marks(&a, k), marks(&b, k), "{what}: the counts");
                let [ra, rb] = [&mut a, &mut b].map(|n| n.fab_mut().dsps[k].steps.take());
                assert_eq!(ra, rb, "{what}: the accesses in order");
            }
        }
    }
    // refused, read, read with waits: each met
    assert!(checked.iter().all(|&c| c > 0), "the cases met: {checked:?}");
}

/// **The second word checked too**: a made-up map, the store under the A-DSP's own part of its block cut short right
/// after an even word, where a long read's first word reads and its second does not. The ports refuse the read with
/// nothing read or counted, as the bus's two reads never start (the predicate refuses the second). No node's map has
/// this shape (regions, stores and the reach end at even words); the test holds the check for maps to come.
#[test]
fn a_long_read_whose_second_word_alone_is_refused_reads_nothing() {
    let (mut a, mut b) = (node(), node());
    let (k, w) = (1, 0x41_0200u32);
    for n in [&mut a, &mut b] {
        let f = n.fab_mut();
        let d = &f.dsps[k];
        let i = d.mem_region_peek(w * 2).expect("the block's own part decodes");
        let r = d.views[MEM].region(i).expect("its region");
        let back = r.backing.expect("a backed region");
        let end = (back.offset + (w * 2 - r.base) + 2) as usize;
        let bytes = f.stores.lend(back.store);
        assert!(bytes.len() > end + 2, "a store longer than the cut");
        f.stores.put_back(back.store, bytes[..end].to_vec().into_boxed_slice());
    }
    {
        let f = a.fab_mut();
        f.running = 1 + k as u8;
        let (first, second) = (f.dsp_read_refused(w), f.dsp_read_refused(w ^ 1));
        f.running = 0;
        assert_eq!(
            (first, second),
            (false, true),
            "the made-up map: the first word reads, the second does not"
        );
    }
    let (bus, bus_wait) = long_by_bus(&mut a, k, w);
    let ((v, access), ports_wait) = long_by_ports(&mut b, k, w);
    assert_eq!(bus, None, "the bus's reads never start");
    assert_eq!((v, access), (0, Access::Refused), "the ports refuse");
    assert_eq!((bus_wait, ports_wait), (0, 0), "no waits");
    assert_eq!(marks(&a, k), marks(&b, k), "nothing read or counted");
}

/// What a DSP's write leaves on the node besides the word: its events and counts (`marks`), whether the step was touched,
/// code owed to its core or the ARM.
fn write_marks(n: &TikuNode, k: usize) -> ((u64, u64, u64, u64, u64), bool, bool, bool) {
    let f = n.fab();
    let d = &f.dsps[k];
    (marks(n, k), f.cx.fx.touched(), d.code_owed(), d.arm_code.owed())
}

/// **A block's far write is the bus's plain store, or refused**: where `Fab::dsp_write_refused` passes a word, the
/// ports' `data_write` and the interpreter's `C55xBus::write` leave the node alike (the word, its counts and waits, no
/// event, nothing touched, no code owed); where it refuses, the ports write nothing, and the bus's write would have
/// been an event, a fault, a stall, shared memory or code. For each DSP, at every class of word.
#[test]
fn a_far_write_through_a_block_s_ports_is_the_bus_s_plain_store() {
    let (mut a, mut b) = (node(), node());
    let unmapped = (0..0x0100_0000u32)
        .step_by(0x1000)
        .map(|b| b / 2)
        .find(|&w| (0..2).all(|k| a.fab().dsps[k].mem_region_peek(w * 2).is_none()))
        .expect("a data word no region decodes");
    let classes = [
        ("the block's own part", 0x41_0200),
        ("the block the MCU's window shows", 0x40_0200),
        ("the SDRAM window", SDRAM_WINDOW / 2 + 0x10),
        ("the API RAM", API_RAM / 2 + 0x10),
        ("the shared RAM", SHARED_RAM / 2 + 0x100),
        ("the flash window", FLASH_BASE / 2 + 0x10),
        ("past the shared RAM's reach", SHARED_RAM / 2 + SHARED_SEEN_WORDS + 8),
        ("nothing decodes", unmapped),
    ];
    let mut met = [0u32; 2];
    for k in 0..2 {
        for (case, w) in classes {
            let what = format!("{case}, DSP {k}, data word {w:#08X}");
            let v = 0x5A00 | (k as u16) << 4 | (w as u16 & 0xF);
            // the interpreter's write, where the predicate lets it through
            let refused = {
                let f = a.fab_mut();
                f.running = 1 + k as u8;
                let r = f.dsp_write_refused(w);
                if !r {
                    let events = f.dsps[k].events;
                    C55xBus::write(f, w, v, AT).expect("a write the predicate lets through");
                    assert_eq!(f.dsps[k].events, events, "{what}: a plain store met an event");
                }
                let _ = C55xBus::take_wait(f);
                f.running = 0;
                r
            };
            let (access, ports_wait) = {
                let f = b.fab_mut();
                f.running = 1 + k as u8;
                let mut out = (Access::Refused, u64::MAX);
                f.with_parts(&mut |_, p| {
                    let r = p.data_write(w, v, AT.pc);
                    out = (r, p.take_wait());
                });
                f.running = 0;
                out
            };
            assert_eq!(
                access == Access::Refused,
                refused,
                "{what}: the ports and the predicate"
            );
            // the own part alone holds plain stores: every other class refused on both DSPs
            assert!(refused || case == "the block's own part", "{what}: let through");
            assert_eq!(
                write_marks(&a, k),
                write_marks(&b, k),
                "{what}: the node after the write"
            );
            if !refused {
                let read = |n: &mut TikuNode| {
                    let f = n.fab_mut();
                    f.running = 1 + k as u8;
                    let r = C55xBus::read(f, w, AT);
                    let _ = C55xBus::take_wait(f);
                    f.running = 0;
                    r
                };
                assert_eq!(read(&mut a), Ok(v), "{what}: the interpreter's word");
                assert_eq!(read(&mut b), Ok(v), "{what}: the ports' word");
                assert_eq!(ports_wait, 0, "{what}: the own part waits for nothing");
            }
            met[usize::from(refused)] += 1;
        }
    }
    // the own part written on both DSPs' maps where it is theirs; every other class refused
    assert!(met[0] > 0 && met[1] > 0, "plain and refused writes met: {met:?}");
}
