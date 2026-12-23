// SPDX-License-Identifier: MPL-2.0

//! **MMRs through a circular pointer**: a `.CR` bundle whose pointer stands still on an accumulator's word, as the
//! full-rate speech codec's filter reads AC3's high word (`MACR.CR *AR7, *CDP+, AC1 :: MACR *AR0+, *CDP+, AC3`). A block
//! takes the pointer and its buffer's start at their entry values, checked there, and maps the access to the register.
//! Where the pointer moves, the bundle is the interpreter's.

use super::*;

use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect;
use ngfxe_isa_c55x::table::Qual;
use ngfxe_xlat::field::Field;
use ngfxe_xlat_c55x::cache::{ProfileEntry, parse_profile};
use ngfxe_xlat_c55x::field::C55xFields as _;
use ngfxe_xlat_native::{Native, NativeOptions};

/// `MAC[R] Xmem, Cmem, ACx :: MAC[R] Ymem, Cmem, ACy`.
const MAC_MAC: &str = "10000011 mmmmmmnn nnnn00cc uwddbbgr";
/// `MOV src, Smem`.
const STORE: &str = "1100SSSS MMMMMMMM";
/// `ADD src, dst`.
const ADD: &str = "0010010E SSSSDDDD";
/// `ADD #k4, dst`.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `B L7`.
const B_L7: &str = "0100101E 0LLLLLLL";
/// `*AR7` and `*AR7+` as a single operand.
const AT_AR7: [u32; 2] = [0xE1, 0xE3];
/// AC3's high word, its register's address.
const AC3H: u16 = 0x29;
/// The codes of AC1, AC3 and T1.
const REGS: [u32; 3] = [1, 3, 5];

/// A program under construction.
#[derive(Default)]
struct Prog(Vec<u8>);

impl Prog {
    fn ins(mut self, bits: &str, fields: &[(u8, u32)], second: bool, quals: &[Qual]) -> Prog {
        let enc = encode_bits(bits, fields, second, None, quals).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
        self.0.extend_from_slice(enc.bytes());
        self
    }

    /// The codec's bundle, `AR7` moved after it where `moves`.
    fn filter(self, moves: bool) -> Prog {
        let fields = [
            (b'm', dual_indirect(7, u32::from(moves))),
            (b'n', dual_indirect(0, 1)),
            (b'c', 1),
            (b'd', REGS[0]),
            (b'b', REGS[1]),
            (b'r', 1),
        ];
        self.ins(MAC_MAC, &fields, false, &[Qual::Cr])
    }

    /// `ADD #1, T1`, then a branch back to the start.
    fn again(self) -> Vec<u8> {
        let p = self.ins(ADD_K4, &[(b'k', 1), (b'D', REGS[2])], false, &[]);
        let back = 0x80 - (p.0.len() as u32 + 2);
        p.ins(B_L7, &[(b'L', back)], false, &[]).0
    }
}

/// Two cores and their buses at `code`: AR7 in a buffer of four words, AR0 and CDP in buffers of eight in the RAM, every
/// pointer linear but under `.CR`.
struct World {
    cores: [Box<Lead3<SynthBus>>; 2],
    buses: [SynthBus; 2],
}

impl World {
    fn new(code: &[u8]) -> World {
        let (a, b, ba, bb) = loop_case(1);
        let mut w = World {
            cores: [a, b],
            buses: [ba, bb],
        };
        for bus in &mut w.buses {
            let at = synth::CODE as usize;
            bus.ram[at..at + code.len()].copy_from_slice(code);
        }
        for c in &mut w.cores {
            let r = c.regs_mut();
            r.st[2] &= !0x1FF;
            (r.mdp05, r.mdp67, r.dph) = (0, 0, 0);
            (r.bk, r.ar[0], r.cdp) = ([8, 4, 8], 1, 2);
            (r.bsa[0], r.bsa[4]) = (0x4800, 0x5200);
            // signed words, as the codec has them
            assert!(c.set_mode(ngfxe_cpu_c55x::Mode::Sxmd, true));
        }
        w
    }

    /// AR7's buffer starts at `start`, AR7 its index.
    fn point(&mut self, start: u16, index: u16) {
        for c in &mut self.cores {
            let r = c.regs_mut();
            (r.bsa[3], r.ar[7]) = (start, index);
        }
    }

    /// `steps` bundles in lockstep over `xl`; those that ran in blocks.
    fn run<E: Executor<C55x>>(&mut self, xl: &mut Dispatcher<E>, steps: u64) -> u64 {
        let ([a, b], [ba, bb]) = (&mut self.cores, &mut self.buses);
        let ran = lockstep(a, b, ba, bb, xl, steps).unwrap();
        assert_eq!((ba.reads, ba.writes), (bb.reads, bb.writes), "the bus's accesses");
        assert_eq!((a.stopped(), b.stopped()), (None, None));
        ran
    }
}

fn translator<E: Executor<C55x>>(exec: E, segment: u32) -> Dispatcher<E> {
    Dispatcher::of(
        exec,
        DispatchOptions {
            hot: 1,
            min_start: 1,
            front: FrontOptions {
                segment,
                ..FrontOptions::default()
            },
            ..DispatchOptions::default()
        },
    )
}

/// The filter's bundle over `exec`: AC3's and AC2's words read in the block wherever the buffer's start and the index
/// put the pointer, then the RAM's through the same translator.
fn stands_still<E: Executor<C55x>>(exec: impl Fn() -> E) {
    for segment in [0, 1, 8] {
        let mut w = World::new(&Prog::default().filter(false).again());
        let mut xl = translator(exec(), segment);
        for (start, index) in [
            (0, AC3H),
            (0x20, AC3H - 0x20),
            (0, 0x28),
            (1, AC3H),
            (0, 0x25),
            (0x24, 0),
            (0x3000, AC3H),
            (0, AC3H),
        ] {
            w.point(start, index);
            let ran = w.run(&mut xl, 600);
            assert!(ran > 570, "{start:#x} + {index:#x}: {ran} of 600 bundles in blocks");
        }
    }
}

/// **A circular pointer that stands still on a register is read in the block**, as the interpreter reads it: before the
/// bundle's own write of that accumulator.
#[test]
fn a_circular_pointer_at_rest_on_a_register_runs_in_the_block() {
    stands_still(Safe::new);
}

/// Over the desktop executor.
#[test]
fn a_circular_pointer_at_rest_on_a_register_runs_in_the_block_on_the_desktop_executor() {
    stands_still(|| {
        Native::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap()
    });
}

/// **A warm start makes the filter's blocks as the cold run did**, AR7 at a small index of a buffer in the RAM or on a
/// register: the run translates nothing. The RAM's are made so from a profile without the buffers' starts too, as
/// profiles were once written.
#[test]
fn a_warm_start_makes_a_circular_pointers_blocks_again() {
    let code = Prog::default().filter(false).again();
    let run = |(start, index): (u16, u16), profile: Option<&[ProfileEntry]>| {
        let mut w = World::new(&code);
        w.point(start, index);
        let mut xl = translator(Safe::new(), 8);
        if let Some(p) = profile {
            let n = xl.warm(&mut w.cores[1], &mut w.buses[1], p);
            assert_eq!(
                n as usize,
                p.len(),
                "{start:#x} + {index:#x}: every profiled block made ahead"
            );
        }
        let ahead = xl.stats.translated;
        let ran = w.run(&mut xl, 600);
        assert!(ran > 570, "{start:#x} + {index:#x}: {ran} of 600 bundles in blocks");
        let made = parse_profile(&xl.cache.profile_bytes()).expect("a profile");
        (made, xl.stats.translated - ahead)
    };
    for (at, starts) in [
        ((0x4800, 1), true),
        ((0x4800, 1), false),
        ((0, AC3H), true),
        ((0x20, AC3H - 0x20), true),
    ] {
        let (mut profile, cold) = run(at, None);
        assert!(cold != 0);
        if !starts {
            for e in &mut profile {
                e.hints.retain(|(f, _)| !Field::BSA.contains(f));
            }
        }
        let (_, after) = run(at, Some(&profile));
        assert_eq!(
            after, 0,
            "{at:x?}, the starts kept: {starts}: blocks translated in the warm run"
        );
    }
}

/// A circular pointer that moves over the registers leaves its bundle to the interpreter, one of three here.
#[test]
fn a_moving_circular_pointer_on_a_register_stays_the_core_s() {
    let mut w = World::new(&Prog::default().filter(true).again());
    let mut xl = translator(Safe::new(), 8);
    // AC3L, AC3H and AC3G, then the buffer's fourth word
    w.point(0x28, 1);
    let ran = w.run(&mut xl, 600);
    assert!(ran <= 400, "{ran} of 600 bundles in blocks");
}

/// **A write through it**, in a bundle whose other half reads the accumulator or adds to it (the interpreter's order, or
/// its stop), then the filter's bundle, which reads the word back.
#[test]
fn a_write_through_a_circular_pointer_meets_its_accumulator_in_the_same_bundle() {
    let store = [(b'S', REGS[2]), (b'M', AT_AR7[0])];
    let read = [(b'S', REGS[1]), (b'D', REGS[0])];
    let write = [(b'S', REGS[0]), (b'D', REGS[1])];
    for (other, in_blocks) in [(read, true), (write, false)] {
        let code = Prog::default()
            .ins(STORE, &store, false, &[Qual::Cr])
            .ins(ADD, &other, true, &[])
            .filter(false)
            .again();
        for (start, index) in [(0, AC3H), (0x28, 1), (0x28, 0), (0x3000, AC3H)] {
            let mut w = World::new(&code);
            w.point(start, index);
            let ran = w.run(&mut translator(Safe::new(), 8), 600);
            assert!(
                !in_blocks || ran > 570,
                "{start:#x} + {index:#x}: {ran} of 600 bundles in blocks"
            );
        }
    }
    let moving = [store[0], (b'M', AT_AR7[1])];
    let code = Prog::default()
        .ins(STORE, &moving, false, &[Qual::Cr])
        .ins(ADD, &read, true, &[])
        .again();
    let mut w = World::new(&code);
    w.point(0x28, 1);
    let ran = w.run(&mut translator(Safe::new(), 8), 600);
    assert!(ran <= 400, "moving: {ran} of 600 bundles in blocks");
}
