// SPDX-License-Identifier: MPL-2.0

//! The `lead3` section through `ngfxe-emu-state`'s saver and loader: a fixed layout that round-trips byte for byte, a
//! loaded core that resumes exactly, and the refusals: other knobs (MISMATCH), a stack mode or pending tag no core has
//! (FORMAT), a short or long section.

mod support;

use ngfxe_cpu_c55x::{BareBus, Config, LEAD3_SECTION, LEAD3_STATE_VERSION, Lead3, PageModel, StatusLayout};
use ngfxe_emu_core::{Processor, ResultCode};
use ngfxe_emu_state::{load, save};
use support::{Asm, CODE, core_with, run};

/// A loop that moves, pushes, pops, calls and branches: `loop: MOV #k, AR1; PSH AR1; MOV #40h, MDP05; MOV AR1,
/// *abs16(#2000h); CALL sub; POP AR2; B loop` and `sub: BSET #3, ST1_55; RET`.
fn program() -> Vec<u8> {
    let mut a = Asm::default();
    a.ins("0011110E kkkkDDDD", &[(b'k', 7), (b'D', 9)], None, &[]);
    a.ins("0101000E SSSSx110", &[(b'S', 9)], None, &[]);
    a.ins("0001011E xxxxxkkk kkkk0001", &[(b'k', 0x40)], None, &[]);
    a.ins("1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', 0x11)], Some(0x2000), &[]); // not-a-model-name: an opcode bit pattern
    let call_at = a.here(CODE);
    // CALL L16 to sub, three instructions on: POP (2 bytes) and B L7 (2 bytes) after the call (3 bytes)
    a.ins("0000100E LLLLLLLL LLLLLLLL", &[(b'L', 4)], None, &[]);
    a.ins("0101000E DDDDx010", &[(b'D', 10)], None, &[]);
    let b_at = a.here(CODE);
    let back = (CODE as i64 - (b_at as i64 + 2)) as u32 & 0x7F;
    a.ins("0100101E 0LLLLLLL", &[(b'L', back)], None, &[]);
    assert_eq!(a.here(CODE), call_at + 3 + 4, "sub follows");
    a.ins("0100011E kkkk0011", &[(b'k', 3)], None, &[]);
    a.ins("0100100E xxxxx100", &[], None, &[]);
    a.bytes
}

fn fresh() -> (Lead3<BareBus>, BareBus) {
    let (mut c, bus) = core_with(Config::lead3(), &program());
    let r = c.regs_mut();
    r.sp = 0x3000;
    r.ssp = 0x3100;
    r.sp_init = true;
    r.ssp_init = true;
    (c, bus)
}

fn le32(b: &[u8], at: usize) -> u32 {
    ngfxe_bytes::endian::le_u32(b, at).expect("a word inside the bytes")
}

#[test]
fn the_section_is_fixed_and_named() {
    // the leaf is the instruction set; a node names the section (the UPP node's format names it `lead3`)
    assert_eq!(
        (LEAD3_SECTION.name, LEAD3_SECTION.sub, LEAD3_SECTION.version),
        ("c55x", "", 6)
    );
    assert_eq!(LEAD3_SECTION.version, LEAD3_STATE_VERSION);
    let (mut c, _) = fresh();
    let s = save(LEAD3_SECTION.name, &mut c).unwrap();
    // mark, 6 facts (4 u64, the cost model's length and hash, the instruction cache's model)
    assert_eq!(le32(&s, 0), u32::from_le_bytes(*b"L3K1"));
    assert_eq!(le32(&s, 4 + 7 * 8), u32::from_le_bytes(*b"L3R1"));
    let (mut d, _) = fresh();
    assert_eq!(
        save(LEAD3_SECTION.name, &mut d).unwrap(),
        s,
        "the same state saves the same bytes"
    );
    // the core's 420 bytes, the cache's knob (8), its group (the mark, 256 tags, 256 validity bytes, 4 counts) and the
    // pair-status tripwire (its count and first site, 12)
    assert_eq!(
        s.len(),
        420 + 8 + 4 + 2 * 256 + 256 + 4 * 8 + 12,
        "the layout's size: a change is a version bump"
    );
}

/// The instruction cache's group: its lines and counts round-trip, a loaded core serves from them as the saved one
/// would, and a block no cache leaves (a tag past 12 bits) is refused (FORMAT).
#[test]
fn the_instruction_cache_round_trips_and_a_bad_block_is_refused() {
    struct Slow(BareBus);
    impl ngfxe_cpu_c55x::C55xBus for Slow {
        fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
            self.0.fetch(addr, buf)
        }
        fn read(&mut self, w: u32, at: ngfxe_emu_core::Origin) -> Result<u16, ngfxe_cpu_c55x::BusFault> {
            self.0.read(w, at)
        }
        fn write(&mut self, w: u32, v: u16, at: ngfxe_emu_core::Origin) -> Result<(), ngfxe_cpu_c55x::BusFault> {
            self.0.write(w, v, at)
        }
        fn io_read(&mut self, p: u16, at: ngfxe_emu_core::Origin) -> Result<u16, ngfxe_cpu_c55x::BusFault> {
            self.0.io_read(p, at)
        }
        fn io_write(&mut self, p: u16, v: u16, at: ngfxe_emu_core::Origin) -> Result<(), ngfxe_cpu_c55x::BusFault> {
            self.0.io_write(p, v, at)
        }
        fn fetch_wait(&mut self, _: u32, len: u32) -> u64 {
            36 * u64::from(len.div_ceil(2))
        }
        fn cacheable(&mut self, _: u32) -> bool {
            true
        }
        fn cache_burst(&mut self) -> u8 {
            3
        }
        fn fill_wait(&mut self, _: u32, bytes: u32) -> u64 {
            18 * u64::from(bytes)
        }
    }

    impl ngfxe_emu_core::StepCrossing for Slow {}
    let (_, bare) = core_with(Config::lead3(), &program());
    let mut bus = Slow(bare);
    let mut a: Lead3<Slow> = Lead3::new(Config::lead3());
    a.force_pc(CODE);
    let r = a.regs_mut();
    (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3100, true, true);
    assert!(a.set_mode(ngfxe_cpu_c55x::Mode::Caen, true));
    for _ in 0..37 {
        a.step(&mut bus);
    }
    assert!(a.icache().valid_lines() > 0 && a.icache().hits > 0);
    let s = save(LEAD3_SECTION.name, &mut a).unwrap();
    let mut b: Lead3<Slow> = Lead3::new(Config::lead3());
    load(LEAD3_SECTION.name, &mut b, &s).unwrap();
    assert_eq!(b.icache(), a.icache(), "the lines and counts as saved");
    assert_eq!(save(LEAD3_SECTION.name, &mut b).unwrap(), s);
    let mut bus_b = Slow(bus.0.clone());
    for _ in 0..50 {
        a.step(&mut bus);
        b.step(&mut bus_b);
    }
    assert_eq!((a.cycles(), a.icache()), (b.cycles(), b.icache()), "served alike");
    // a tag of 13 bits in the first block
    let cache = (0..s.len() - 4)
        .find(|&i| le32(&s, i) == u32::from_le_bytes(*b"L3C1"))
        .unwrap();
    let mut bad = s.clone();
    bad[cache + 4 + 1] = 0x10;
    let mut c: Lead3<Slow> = Lead3::new(Config::lead3());
    let e = load(LEAD3_SECTION.name, &mut c, &bad).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert!(e.why.contains("instruction cache"), "{}", e.why);
}

#[test]
fn a_loaded_core_resumes_exactly() {
    let (mut a, mut bus_a) = fresh();
    run(&mut a, &mut bus_a, 37);
    let s = save(LEAD3_SECTION.name, &mut a).unwrap();
    let (mut b, _) = fresh();
    load(LEAD3_SECTION.name, &mut b, &s).unwrap();
    assert_eq!(
        save(LEAD3_SECTION.name, &mut b).unwrap(),
        s,
        "load, then save: the same bytes"
    );
    // memory is the node's: copy it
    let mut bus_b = bus_a.clone();
    assert_eq!(a.regs(), b.regs());
    for i in 0..200 {
        run(&mut a, &mut bus_a, 1);
        run(&mut b, &mut bus_b, 1);
        assert_eq!(a.regs(), b.regs(), "bundle {i}");
    }
    assert_eq!(
        (a.instret(), a.cycles(), a.local()),
        (b.instret(), b.cycles(), b.local())
    );
    assert_eq!(
        save(LEAD3_SECTION.name, &mut a).unwrap(),
        save(LEAD3_SECTION.name, &mut b).unwrap()
    );
    // Processor::visit is the same visit
    let mut via: Lead3<BareBus> = Lead3::new(Config::lead3());
    load(LEAD3_SECTION.name, &mut via, &s).unwrap();
    let mut buf = Vec::new();
    {
        let mut sv = ngfxe_emu_state::Saver::new(LEAD3_SECTION.name);
        Processor::visit(&mut via, &mut sv);
        buf.extend(sv.finish().unwrap());
    }
    assert_eq!(buf, s);
}

#[test]
fn a_section_from_other_knobs_is_refused() {
    let (mut c, _) = fresh();
    let s = save(LEAD3_SECTION.name, &mut c).unwrap();
    for cfg in [
        Config {
            page: PageModel::Rev2,
            ..Config::lead3()
        },
        Config {
            status: StatusLayout::Rev2,
            ..Config::lead3()
        },
        Config::rev2(),
    ] {
        let mut other: Lead3<BareBus> = Lead3::new(cfg);
        let e = load(LEAD3_SECTION.name, &mut other, &s).unwrap_err();
        assert_eq!(e.code, ResultCode::ErrMismatch, "{}", e.why);
    }
    let mut cost = Config::lead3();
    cost.cost.cycles[1] = 7;
    let mut other: Lead3<BareBus> = Lead3::new(cost);
    let e = load(LEAD3_SECTION.name, &mut other, &s).unwrap_err();
    assert!(e.why.contains("the cost model"), "{}", e.why);
}

#[test]
fn a_malformed_section_is_refused() {
    let (mut c, _) = fresh();
    let good = save(LEAD3_SECTION.name, &mut c).unwrap();
    // the hidden group: loop context (1), then the stack mode
    let hidden = (0..good.len() - 4)
        .find(|&i| le32(&good, i) == u32::from_le_bytes(*b"L3H1"))
        .unwrap();
    let mut bad = good.clone();
    bad[hidden + 4 + 1] = 3;
    let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
    let e = load(LEAD3_SECTION.name, &mut b, &bad).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert!(e.why.contains("stack mode"), "{}", e.why);
    let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
    assert!(
        load(LEAD3_SECTION.name, &mut b, &good[..good.len() - 1]).is_err(),
        "short"
    );
    let mut long = good;
    long.push(0);
    let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
    assert!(load(LEAD3_SECTION.name, &mut b, &long).is_err(), "long");
}

#[test]
fn a_section_whose_flow_bookkeeping_no_core_leaves_is_refused() {
    // the program-flow unit's bookkeeping loaded as saved, each value one the unit produces (`FlowState::valid`): an
    // XCC decision, the loop levels ending and a branch category of 3 at most, the local loop's queue an interval. Each
    // out of range alone is refused (FORMAT); all at their limits load
    let at_limits = |c: &mut Lead3<BareBus>| {
        let f = &mut c.regs_mut().flow;
        (f.xcc, f.loop_back, f.branch_cat, f.ibq) = (3, 3, 3, [0x40, 0x40]);
    };
    let bad: [fn(&mut Lead3<BareBus>); 4] = [
        |c| c.regs_mut().flow.xcc = 4,
        |c| c.regs_mut().flow.loop_back = 4,
        |c| c.regs_mut().flow.branch_cat = 4,
        |c| c.regs_mut().flow.ibq = [0x41, 0x40],
    ];
    let (mut c, _) = fresh();
    at_limits(&mut c);
    let good = save(LEAD3_SECTION.name, &mut c).unwrap();
    let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
    load(LEAD3_SECTION.name, &mut b, &good).unwrap();
    assert_eq!(b.regs().flow, c.regs().flow);
    for (i, spoil) in bad.iter().enumerate() {
        let (mut c, _) = fresh();
        at_limits(&mut c);
        spoil(&mut c);
        let bytes = save(LEAD3_SECTION.name, &mut c).unwrap();
        let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
        let e = load(LEAD3_SECTION.name, &mut b, &bytes).unwrap_err();
        assert_eq!(e.code, ResultCode::ErrFormat, "case {i}");
        assert!(e.why.contains("program-flow bookkeeping"), "case {i}: {}", e.why);
    }
}

#[test]
fn a_loaded_register_file_is_masked_to_its_widths() {
    // a section's registers wider than the architecture's (SPRU371F Table 2-1) are narrowed as they load
    // (`Regs::mask`): the accumulators 40 bits, the page registers 7, PDP 9, the program addresses 24, IER0/IFR0/DBIER0
    // bits 15-2, their second words bits 10-0, XPC 8
    let (mut c, _) = fresh();
    let r = c.regs_mut();
    r.ac = [u64::MAX; 4];
    (r.dph, r.mdp05, r.mdp67, r.pdp, r.xpc) = (0xFF, 0xFF, 0xFF, 0xFFFF, 0xFFFF);
    (r.rsa, r.rea, r.reta) = ([u32::MAX; 2], [u32::MAX; 2], u32::MAX);
    (r.ier, r.ifr, r.dbier) = ([0xFFFF; 2], [0xFFFF; 2], [0xFFFF; 2]);
    let pc = r.pc;
    let bytes = save(LEAD3_SECTION.name, &mut c).unwrap();
    let mut b: Lead3<BareBus> = Lead3::new(Config::lead3());
    load(LEAD3_SECTION.name, &mut b, &bytes).unwrap();
    let r = b.regs();
    assert_eq!(r.ac, [0xFF_FFFF_FFFF; 4]);
    assert_eq!((r.dph, r.mdp05, r.mdp67, r.pdp, r.xpc), (0x7F, 0x7F, 0x7F, 0x1FF, 0xFF));
    assert_eq!((r.rsa, r.rea, r.reta), ([0xFF_FFFF; 2], [0xFF_FFFF; 2], 0xFF_FFFF));
    assert_eq!(
        (r.ier, r.ifr, r.dbier),
        ([0xFFFC, 0x07FF], [0xFFFC, 0x07FF], [0xFFFC, 0x07FF])
    );
    assert_eq!(r.pc, pc & 0xFF_FFFF);
}
