// SPDX-License-Identifier: MPL-2.0

//! What a block of the DSP's leaves to the interpreter, against the bus. `Fab::dsp_read_refused` must refuse a data read
//! exactly where `C55xBus::read` (`ngfxe_node_wd2`'s `dsp_bus`, over `ngfxe_subsys_lead3::bus`) refuses it, stalls or
//! counts it as an event; `Fab::dsp_write_refused` must let through only a write that is a plain store of the DSP's own
//! memory. On every data word class the node knows, in each state that changes the answer.

mod support;

use support::two::*;

use ngfxe_cpu_c55x::{BusFault, C55xBus};
use ngfxe_emu_core::Origin;
use ngfxe_node_wd2::Wd2Node;
use ngfxe_node_wd2::dsp_views::{FLASH_WINDOW, LARGE_RAM, MCU_WINDOW_AT, RAM40, RESET_PAGE, SDRAM_WINDOW};
use ngfxe_part_mem::nor::die::mode;
use ngfxe_subsys_lead3::instance::{MEM, RingsGate};
use ngfxe_xlat::exec::Access;
use ngfxe_xlat_c55x::dispatch::Ram;

const AT: Origin = Origin {
    pc: 0x80_0100,
    lr: 0,
    mode: 0,
};

/// A word of each class, and whether the DSP's plain store reaches it: its own memory, then memory the MCU sees, then
/// what no write reaches.
const CLASSES: [(&str, u32, bool); 9] = [
    ("the internal RAM", 0x0800, true),
    ("the internal RAM past the API RAM", 0x7000, true),
    ("the 32 KiB", RAM40 / 2 + 8, true),
    ("the large RAM's own part", LARGE_RAM / 2 + 0x800, true),
    (
        "the large RAM the MCU has a window on",
        (LARGE_RAM + MCU_WINDOW_AT) / 2 + 0x800,
        false,
    ),
    ("the API RAM", 0x6100, false),
    ("the SDRAM", SDRAM_WINDOW / 2 + 0x800, false),
    ("the flash window", FLASH_WINDOW / 2 + 0x800, false),
    ("the reset vector's page", RESET_PAGE / 2 + 8, false),
];

fn node() -> Wd2Node {
    build(&[0xEAFF_FFFE], &idles())
}

/// What an access leaves: the DSP's events, its memory view's counts, its waits not taken, whether the MCU's side was
/// touched.
fn marks(n: &Wd2Node) -> (u64, u64, u64, u64, u64, bool) {
    let f = n.fab();
    let d = f.dsp.as_deref().unwrap();
    let c = d.views[MEM].counters();
    (d.events, c.n_reads, c.n_writes, c.n_unmapped, d.wait, f.cx.fx.touched())
}

/// `f` with the DSP running over the fabric.
fn running<T>(n: &mut Wd2Node, f: impl FnOnce(&mut ngfxe_node_wd2::fabric::Fab) -> T) -> T {
    n.fab_mut().running = true;
    let r = f(n.fab_mut());
    n.fab_mut().running = false;
    r
}

/// The refusal of `w`'s read asked first, then the read: refused exactly where it fails or is an event.
fn read(n: &mut Wd2Node, what: &str, w: u32) -> Result<u16, BusFault> {
    let refused = n.fab().dsp_read_refused(w);
    let events = marks(n).0;
    let r = running(n, |f| C55xBus::read(f, w, AT));
    let moved = marks(n).0 != events;
    assert_eq!(
        refused,
        r.is_err() || moved,
        "{what}, data word {w:#08X}: refused {refused}, the read {r:?}, an event {moved}"
    );
    r
}

/// A data word nothing decodes.
fn unmapped(n: &Wd2Node) -> u32 {
    let d = n.fab().dsp.as_deref().unwrap();
    (0..0x0100_0000u32)
        .step_by(0x1000)
        .find(|&b| d.mem_region_peek(b).is_none())
        .expect("a byte no region decodes")
        / 2
}

#[test]
fn a_block_s_read_refusals_are_the_bus_s() {
    let mut n = node();
    let (api, flash) = (0x6100, FLASH_WINDOW / 2 + 0x800);
    let hole = unmapped(&n);
    // the rings' gate open or shut, the API RAM reads on unless it stalls the access
    for (gate, stalls) in [(RingsGate::Run, false), (RingsGate::Access, true)] {
        n.fab_mut().dsp.as_deref_mut().unwrap().rings = gate;
        assert_eq!(read(&mut n, "nothing decodes", hole), Err(BusFault::Unmapped));
        for (what, w, _) in CLASSES {
            let r = read(&mut n, what, w);
            assert_eq!(r.is_err(), stalls && w == api, "{what} under {gate:?}: {r:?}");
        }
    }
    n.fab_mut().dsp.as_deref_mut().unwrap().rings = RingsGate::Run;
    // the die answering its identification, then its status
    for m in [mode::ID, mode::STATUS] {
        n.fab_mut().d.nor[0].nor.mode = m;
        assert_eq!(read(&mut n, "the die out of its array", flash), Err(BusFault::Refused));
        assert!(read(&mut n, "the die out of its array", 0x0800).is_ok());
    }
}

#[test]
fn a_block_s_write_is_a_plain_store_of_the_dsp_s_own_memory() {
    let mut n = node();
    let hole = unmapped(&n);
    let _ = n.fab_mut().cx.fx.take_touched();
    assert!(n.fab().dsp_write_refused(hole));
    for (what, w, own) in CLASSES {
        assert_eq!(n.fab().dsp_write_refused(w), !own, "{what}");
        let before = marks(&n);
        let r = running(&mut n, |f| C55xBus::write(f, w, 0x1357, AT));
        let after = marks(&n);
        let plain = r.is_ok() && (after.0, after.2, after.5) == (before.0, before.2 + 1, before.5);
        assert_eq!(plain, own, "{what}: {r:?}, {before:?} {after:?}");
        let _ = n.fab_mut().cx.fx.take_touched();
    }
}

/// A block's accesses through its ports against the bus's own calls: the same values, counts, events and waits; what is
/// refused leaves nothing done. The internal RAM is the block's own meanwhile, and no port reaches it.
#[test]
fn a_block_s_ports_are_the_bus_s_calls() {
    let (mut a, mut b) = (node(), node());
    let hole = unmapped(&a);
    let mut met = [0; 3];
    let own_ram = |w: u32| {
        let d = a.fab().dsp.as_deref().unwrap();
        let r = d.mem_region_peek(2 * w).and_then(|i| d.views[MEM].region(i)).unwrap();
        r.backing.unwrap().store == d.iram
    };
    let (inside, outside): (Vec<_>, Vec<_>) = CLASSES.into_iter().partition(|c| own_ram(c.1));
    for (what, w, _) in inside {
        let before = marks(&b);
        let (r, waits) = through(&mut b, |p| (p.data_read(w, AT.pc).1, p.data_write(w, 1, AT.pc)));
        assert_eq!((r, waits), ((Access::Refused, Access::Refused), 0), "{what}");
        assert_eq!(marks(&b), before, "{what}");
    }
    for (what, w, own) in outside.into_iter().chain([("nothing decodes", hole, false)]) {
        for w in [w, w + 1] {
            let v = 0x2468 ^ w as u16;
            // a write, where the ports take it
            let by_ports = through(&mut b, |p| p.data_write(w, v, AT.pc));
            assert_eq!(by_ports.0 != Access::Refused, own, "{what}: {by_ports:?}");
            let waits = running(&mut a, |f| {
                own.then(|| C55xBus::write(f, w, v, AT).unwrap());
                C55xBus::take_wait(f)
            });
            assert_eq!((waits, marks(&a)), (by_ports.1, marks(&b)), "{what}: a write");
            // a word, and a long word as its two reads
            for long in [false, true] {
                let (got, held) = through(&mut b, |p| match long {
                    true => p.data_read2(w, AT.pc),
                    false => {
                        let (v, a) = p.data_read(w, AT.pc);
                        (u32::from(v), a)
                    }
                });
                let refused = a.fab().dsp_read_refused(w) || (long && a.fab().dsp_read_refused(w ^ 1));
                let (want, waits) = running(&mut a, |f| {
                    let r = (!refused).then(|| {
                        let hi = u32::from(C55xBus::read(f, w, AT).unwrap());
                        match long {
                            true => hi << 16 | u32::from(C55xBus::read(f, w ^ 1, AT).unwrap()),
                            false => hi,
                        }
                    });
                    (r, C55xBus::take_wait(f))
                });
                assert_eq!((want.unwrap_or(0), waits), (got.0, held), "{what}: a read, long {long}");
                assert_eq!(want.is_none(), got.1 == Access::Refused, "{what}: {got:?}");
                assert!(waits == 0 || got.1 == Access::Waited, "{what}: {got:?}");
                assert_eq!(marks(&a), marks(&b), "{what}: a read, long {long}");
                met[if want.is_none() { 0 } else { 1 + usize::from(waits != 0) }] += 1;
            }
        }
    }
    assert!(met[0] > 0 && met[1] > 0, "{met:?}");
}

/// `f` over a block's ports, then the waits they held.
fn through<T>(n: &mut Wd2Node, f: impl FnOnce(&mut dyn ngfxe_xlat_c55x::Ports) -> T) -> (T, u64) {
    let (mut f, mut out) = (Some(f), None);
    running(n, |fab| {
        fab.with_parts(&mut |_, p| {
            let r = f.take().unwrap()(p);
            out = Some((r, p.take_wait()));
        });
    });
    out.expect("the internal RAM is lent")
}
