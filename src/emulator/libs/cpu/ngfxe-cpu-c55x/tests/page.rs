// SPDX-License-Identifier: MPL-2.0

//! The two page models' address generation: the pointer modes take their main data page from MDP05/MDP67 on the
//! Lead3 and from the pointer's high part in revision 2; the direct, absolute and stack modes agree in both.

mod support;

use ngfxe_cpu_c55x::{BareBus, Config, Lead3, Mode, PageModel, Regs, StatusLayout, Step, Stop, Trip, status};
use ngfxe_isa_c55x::operand::ar_indirect as ar;
use ngfxe_isa_c55x::table::Qual;
use support::{Asm, CODE, PORT16, Recorder};

/// `MOV[40] dbl(Lmem), ACx`.
const MOV_DBL_AC: &str = "11101101 MMMMMMMM xxdd100g";
/// `MOV Smem, dst`.
const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";

/// What [`one`] returns: the data words read, the words written, the core and the bus.
type Ran = (Vec<u32>, Vec<(u32, u16)>, Lead3<Recorder<BareBus>>, Recorder<BareBus>);

/// Runs one instruction built by `build` on a fresh core with `cfg`, after `setup`.
fn one(cfg: Config, build: impl FnOnce(&mut Asm), setup: impl FnOnce(&mut Regs)) -> Ran {
    let mut a = Asm::default();
    build(&mut a);
    let mut bus = BareBus::new();
    bus.map_ram("pages 0-1", 0, 0x4_0000);
    for page in [0x05u32, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x40, 0x67] {
        bus.map_ram("a page", page << 17, 0x2_0000);
    }
    bus.load(CODE, &a.bytes);
    let mut bus = Recorder::new(bus);
    let mut c = Lead3::new(cfg);
    c.force_pc(CODE);
    setup(c.regs_mut());
    let s = c.step(&mut bus);
    assert_eq!(s, Step::Ran, "{:?}", c.stopped());
    (bus.reads.clone(), bus.writes.clone(), c, bus)
}

#[test]
fn dbl_ar6_k16_through_mdp67_or_ar6h() {
    // Dbl(*AR6(#0FBF0h)) with MDP67 = 40h reaches word 40FBF0h on the Lead3 and 00FBF0h under revision 2 (XAR6 =
    // AR6H:AR6)
    let build = |a: &mut Asm| {
        a.ins(MOV_DBL_AC, &[(b'M', ar(6, 0b0110)), (b'd', 0)], Some(0xFBF0), &[]);
    };
    let setup = |r: &mut Regs| {
        r.mdp67 = 0x40;
        r.ar[6] = 0;
    };
    let (reads, ..) = one(Config::lead3(), build, setup);
    assert_eq!(
        reads,
        [0x40_FBF0, 0x40_FBF1],
        "the Lead3: MDP67:(AR6 + K16), the long word's halves"
    );
    let (reads, ..) = one(Config::rev2(), build, setup);
    assert_eq!(reads, [0x00_FBF0, 0x00_FBF1], "revision 2: AR6H:(AR6 + K16), AR6H = 0");
    let (reads, ..) = one(Config::rev2(), build, |r| {
        setup(r);
        r.arh[6] = 0x40;
    });
    assert_eq!(reads, [0x40_FBF0, 0x40_FBF1], "revision 2 with AR6H = 40h");
}

#[test]
fn mdp05_serves_ar0_to_ar5_and_mdp67_ar6_and_ar7() {
    for n in 0..8u8 {
        for page in [PageModel::Lead3Mdp, PageModel::Rev2] {
            let cfg = Config {
                page,
                ..Config::lead3()
            };
            let (reads, ..) = one(
                cfg,
                |a| {
                    a.ins(MOV_SMEM_DST, &[(b'M', ar(u32::from(n), 0)), (b'D', 7)], None, &[]);
                },
                |r| {
                    r.ar[usize::from(n)] = 0x1234;
                    r.mdp05 = 0x05;
                    r.mdp67 = 0x67;
                    r.arh = [0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17];
                },
            );
            let want_page = match page {
                PageModel::Lead3Mdp if n <= 5 => 0x05,
                PageModel::Lead3Mdp => 0x67,
                PageModel::Rev2 => 0x10 + u32::from(n),
            };
            assert_eq!(reads, [want_page << 16 | 0x1234], "AR{n}, {page:?}");
        }
    }
}

#[test]
fn cdp_is_paged_by_mdp_on_the_lead3_and_trips_where_mdp05_differs() {
    // MOV *CDP, AR1 with CDP = 1234h, MDP (at DPH's address) = 05h, MDP05 = 10h, CDPH = 67h
    let word = |a: &mut Asm| {
        a.ins(MOV_SMEM_DST, &[(b'M', 0x71), (b'D', 9)], None, &[]);
    };
    let setup = |r: &mut Regs| {
        r.cdp = 0x1234;
        r.dph = 0x05;
        r.mdp05 = 0x10;
        r.cdph = 0x67;
    };
    // the Lead3: MDP's page (US 6,363,470 Table 1, L3-CDP-PAGE) [R]; MDP05 would have read page 10h, so it trips
    let (reads, _, c, _) = one(Config::lead3(), word, setup);
    assert_eq!(reads, [0x05_1234]);
    let t = c.tripwires();
    assert_eq!((t.count(Trip::CdpPage), t.first_pc[Trip::CdpPage as usize]), (1, CODE));
    // a long word through CDP: both halves in MDP's page, one access
    let (reads, _, c, _) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_DBL_AC, &[(b'M', 0x71), (b'd', 0)], None, &[]);
        },
        setup,
    );
    assert_eq!(reads, [0x05_1234, 0x05_1235]);
    assert_eq!(c.tripwires().count(Trip::CdpPage), 1);
    // MDP05 = MDP: the two readings agree, nothing trips
    let (reads, _, c, _) = one(Config::lead3(), word, |r| {
        setup(r);
        r.mdp05 = 0x05;
    });
    assert_eq!(reads, [0x05_1234]);
    assert_eq!(c.tripwires().count(Trip::CdpPage), 0);
    // an I/O access through CDP has no page: nothing trips
    let (reads, _, c, bus) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_SMEM_DST, &[(b'M', 0x71), (b'D', 9)], None, &[Qual::PortRead]);
        },
        setup,
    );
    assert!(reads.is_empty());
    assert_eq!(bus.inner.ports().keys().copied().collect::<Vec<_>>(), [0x1234]);
    assert_eq!(c.tripwires().count(Trip::CdpPage), 0);
    // revision 2: CDPH's page, and no Lead3 reading to trip
    let (reads, _, c, _) = one(Config::rev2(), word, setup);
    assert_eq!(reads, [0x67_1234]);
    assert_eq!(c.tripwires().count(Trip::CdpPage), 0);
}

#[test]
fn direct_absolute_and_stack_modes_agree_in_both_models() {
    for cfg in [Config::lead3(), Config::rev2()] {
        let setup = |r: &mut Regs| {
            r.dph = 0x40;
            r.dp = 0x0100;
            r.sph = 0x01;
            r.sp = 0x2000;
        };
        // @5: DPH:(DP + 5)
        let (reads, ..) = one(
            cfg,
            |a| {
                a.ins(MOV_SMEM_DST, &[(b'M', 5 << 1), (b'D', 7)], None, &[]);
            },
            setup,
        );
        assert_eq!(reads, [0x40_0105], "{:?}: DP direct", cfg.page);
        // *abs16(#0FFFEh): DPH:k16
        let (reads, ..) = one(
            cfg,
            |a| {
                a.ins(MOV_SMEM_DST, &[(b'M', 0x11), (b'D', 7)], Some(0xFFFE), &[]);
            },
            setup,
        );
        assert_eq!(reads, [0x40_FFFE], "{:?}: k16 absolute", cfg.page);
        // *(#01ABCDh): k23
        let (reads, ..) = one(
            cfg,
            |a| {
                a.ins(MOV_SMEM_DST, &[(b'M', 0x31), (b'D', 7)], Some(0x01_ABCD), &[]);
            },
            setup,
        );
        assert_eq!(reads, [0x01_ABCD], "{:?}: k23 absolute", cfg.page);
        // CPL = 1: *SP(5), SPH:(SP + 5)
        let (reads, ..) = one(
            cfg,
            |a| {
                a.ins(MOV_SMEM_DST, &[(b'M', 5 << 1), (b'D', 7)], None, &[]);
            },
            |r| {
                setup(r);
                assert!(status::set(cfg.status, r, Mode::Cpl, true));
            },
        );
        assert_eq!(reads, [0x01_2005], "{:?}: SP direct", cfg.page);
    }
}

#[test]
fn qualifiers_move_the_operand_to_the_mmrs_or_the_ports() {
    // MOV mmap(@AR2), AR1: MMR 12h is AR2 -- no bus access
    let (reads, _, c, _) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_SMEM_DST, &[(b'M', 0x12 << 1), (b'D', 7)], None, &[Qual::Mmap]);
        },
        |r| {
            r.ar[2] = 0xBEEF;
            r.dph = 0x40;
            r.dp = 0x100;
        },
    );
    assert!(reads.is_empty());
    assert_eq!(c.regs().t[3], 0xBEEF);
    // an AR pointer into page 0's first 96 words reaches the MMRs too
    let (reads, _, c, _) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_SMEM_DST, &[(b'M', ar(3, 0)), (b'D', 7)], None, &[]);
        },
        |r| {
            r.ar[3] = 0x0020; // T0's address
            r.t[0] = 0x5A5A;
            r.mdp05 = 0;
        },
    );
    assert!(reads.is_empty());
    assert_eq!(c.regs().t[3], 0x5A5A);
    // port() on a pointer: ARn is the port; PDP direct: PDP:dma; port(#k16)
    let (_, _, _, bus) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_SMEM_DST, &[(b'M', ar(0, 0)), (b'D', 7)], None, &[Qual::PortRead]);
        },
        |r| r.ar[0] = 0x5803,
    );
    assert_eq!(bus.inner.ports().keys().copied().collect::<Vec<_>>(), [0x5803]);
    let (_, _, _, bus) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_SMEM_DST, &[(b'M', 3 << 1), (b'D', 7)], None, &[Qual::PortRead]);
        },
        |r| r.pdp = 0x1FF,
    );
    assert_eq!(bus.inner.ports().keys().copied().collect::<Vec<_>>(), [0xFF83]);
    let (_, _, _, bus) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_SMEM_DST, &[(b'M', PORT16), (b'D', 7)], Some(0x8020), &[]);
        },
        |_| {},
    );
    assert_eq!(bus.inner.ports().keys().copied().collect::<Vec<_>>(), [0x8020]);
}

#[test]
fn the_page_registers_are_mmrs_on_the_lead3_only() {
    // MOV mmap(@2Dh), AR1: MDP67 on the Lead3; a reserved address in revision 2
    let build = |a: &mut Asm| {
        a.ins(MOV_SMEM_DST, &[(b'M', 0x2D << 1), (b'D', 7)], None, &[Qual::Mmap]);
    };
    let (_, _, c, _) = one(Config::lead3(), build, |r| r.mdp67 = 0x33);
    assert_eq!(c.regs().t[3], 0x33);
    let mut a = Asm::default();
    build(&mut a);
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(CODE, &a.bytes);
    let mut c: Lead3<BareBus> = Lead3::new(Config::rev2());
    c.force_pc(CODE);
    assert_eq!(c.step(&mut bus), Step::Stopped);
    assert_eq!(
        c.take_stop().map(|r| r.stop),
        Some(Stop::UnknownMmr {
            addr: 0x2D,
            write: false
        })
    );
}

#[test]
fn linear_ar_modes_step_by_the_operand_size() {
    // AR1 = 100h, T0 = 10h, T1 = 20h, AR0 = 30h: (code, (address, AR1 after) as a word, (address, AR1 after) as a
    // long word)
    type Case = (u8, (u32, u16), (u32, u16));
    let cases: [Case; 12] = [
        (0b0000, (0x100, 0x100), (0x100, 0x100)), // *AR1
        (0b0001, (0x100, 0x101), (0x100, 0x102)), // *AR1+
        (0b0010, (0x100, 0x0FF), (0x100, 0x0FE)), // *AR1-
        (0b0011, (0x100, 0x110), (0x100, 0x110)), // *(AR1 + T0)
        (0b0100, (0x100, 0x0F0), (0x100, 0x0F0)), // *(AR1 - T0)
        (0b0101, (0x110, 0x100), (0x110, 0x100)), // *AR1(T0)
        (0b0110, (0x105, 0x100), (0x105, 0x100)), // *AR1(#5)
        (0b0111, (0x105, 0x105), (0x105, 0x105)), // *+AR1(#5)
        (0b1001, (0x100, 0x120), (0x100, 0x120)), // *(AR1 + T1)
        (0b1010, (0x100, 0x0E0), (0x100, 0x0E0)), // *(AR1 - T1)
        (0b1100, (0x101, 0x101), (0x102, 0x102)), // *+AR1
        (0b1101, (0x0FF, 0x0FF), (0x0FE, 0x0FE)), // *-AR1
    ];
    for (code, word, long) in cases {
        let ext = matches!(code, 0b0110 | 0b0111).then_some(5);
        let setup = |r: &mut Regs| {
            r.ar[1] = 0x100;
            r.t[0] = 0x10;
            r.t[1] = 0x20;
            r.ar[0] = 0x30; // C54CM reads 0 on the Lead3 (L3-ST1-BIT5): T0 serves
        };
        let (reads, _, c, _) = one(
            Config::lead3(),
            |a| {
                a.ins(MOV_SMEM_DST, &[(b'M', ar(1, u32::from(code))), (b'D', 7)], ext, &[]);
            },
            setup,
        );
        assert_eq!((reads[0], c.regs().ar[1]), word, "word, code {code:04b}");
        let (reads, _, c, _) = one(
            Config::lead3(),
            |a| {
                a.ins(MOV_DBL_AC, &[(b'M', ar(1, u32::from(code))), (b'd', 0)], ext, &[]);
            },
            setup,
        );
        assert_eq!((reads[0], c.regs().ar[1]), long, "long, code {code:04b}");
    }
    // C54CM = 1: AR0 replaces T0 (SPRU371F Table 6-4) in revision 2's layout, which resets it to 1; the Lead3 has no
    // C54CM and indexes with T0
    for (status, c54cm, want) in [(StatusLayout::Rev2, true, 0x130), (StatusLayout::Lead3, false, 0x110)] {
        let (reads, _, c, _) = one(
            Config {
                status,
                ..Config::lead3()
            },
            |a| {
                a.ins(MOV_SMEM_DST, &[(b'M', ar(1, 0b0101)), (b'D', 7)], None, &[]);
            },
            |r| {
                r.ar[1] = 0x100;
                r.ar[0] = 0x30;
                r.t[0] = 0x10;
            },
        );
        assert_eq!(c.mode(Mode::C54cm), c54cm, "{status:?}: C54CM after the reset");
        assert_eq!(reads, [want], "{status:?}");
    }
}

#[test]
fn a_long_word_odd_address_pairs_with_the_previous_word() {
    // SPRU371F §3.3.2: the least significant word's address is the most significant's with its LSB complemented
    let (reads, ..) = one(
        Config::lead3(),
        |a| {
            a.ins(MOV_DBL_AC, &[(b'M', ar(1, 0)), (b'd', 0)], None, &[]);
        },
        |r| r.ar[1] = 0x101,
    );
    assert_eq!(reads, [0x101, 0x100]);
}

/// An MMR case: the address, the register as stored, its stored value and the load's value (`None`: only that the
/// store runs; `tests/status.rs` checks the status registers).
type MmrCase = (u8, fn(&Regs) -> u64, Option<u64>, Option<u16>);

/// The value the MMR cases store.
const V: u16 = 0xA5C3;

/// The MMR cases of a page model (SPRU371F Table 2-2) but the accumulators'.
fn mmr_cases(lead3: bool) -> Vec<MmrCase> {
    let mut v: Vec<MmrCase> = vec![
        (0x00, |r| u64::from(r.ier[0]), Some(0xA5C0), Some(0xA5C0)),
        (
            0x01,
            |r| u64::from(r.ifr[0]),
            Some(0xFFFC & !0xA5C0),
            Some(0xFFFC & !0xA5C0),
        ),
        (0x0E, |r| u64::from(r.t[3]), Some(0xA5C3), Some(V)),
        (0x0F, |r| u64::from(r.trn[0]), Some(0xA5C3), Some(V)),
        (0x10, |r| u64::from(r.ar[0]), Some(0xA5C3), Some(V)),
        (0x11, |r| u64::from(r.ar[1]), Some(0xA5C3), Some(V)),
        (0x12, |r| u64::from(r.ar[2]), Some(0xA5C3), Some(V)),
        (0x13, |r| u64::from(r.ar[3]), Some(0xA5C3), Some(V)),
        (0x14, |r| u64::from(r.ar[4]), Some(0xA5C3), Some(V)),
        (0x15, |r| u64::from(r.ar[5]), Some(0xA5C3), Some(V)),
        (0x16, |r| u64::from(r.ar[6]), Some(0xA5C3), Some(V)),
        (0x17, |r| u64::from(r.ar[7]), Some(0xA5C3), Some(V)),
        (0x18, |r| u64::from(r.sp), Some(0xA5C3), Some(V)),
        (0x19, |r| u64::from(r.bk[0]), Some(0xA5C3), Some(V)),
        (0x1A, |r| u64::from(r.brc[0]), Some(0xA5C3), Some(V)),
        (0x1B, |r| u64::from(r.rsa[0]), Some(0xA5C3), Some(V)),
        (0x1C, |r| u64::from(r.rea[0]), Some(0xA5C3), Some(V)),
        (0x1E, |r| u64::from(r.xpc), Some(0xC3), Some(0xC3)),
        (0x20, |r| u64::from(r.t[0]), Some(0xA5C3), Some(V)),
        (0x21, |r| u64::from(r.t[1]), Some(0xA5C3), Some(V)),
        (0x22, |r| u64::from(r.t[2]), Some(0xA5C3), Some(V)),
        (0x23, |r| u64::from(r.t[3]), Some(0xA5C3), Some(V)),
        (0x27, |r| u64::from(r.cdp), Some(0xA5C3), Some(V)),
        (0x2B, |r| u64::from(r.dph), Some(0x43), Some(0x43)),
        (0x2E, |r| u64::from(r.dp), Some(0xA5C3), Some(V)),
        (0x2F, |r| u64::from(r.pdp), Some(0x1C3), Some(0x1C3)),
        (0x30, |r| u64::from(r.bk[1]), Some(0xA5C3), Some(V)),
        (0x31, |r| u64::from(r.bk[2]), Some(0xA5C3), Some(V)),
        (0x32, |r| u64::from(r.bsa[0]), Some(0xA5C3), Some(V)),
        (0x33, |r| u64::from(r.bsa[1]), Some(0xA5C3), Some(V)),
        (0x34, |r| u64::from(r.bsa[2]), Some(0xA5C3), Some(V)),
        (0x35, |r| u64::from(r.bsa[3]), Some(0xA5C3), Some(V)),
        (0x36, |r| u64::from(r.bsa[4]), Some(0xA5C3), Some(V)),
        (0x38, |r| u64::from(r.trn[1]), Some(0xA5C3), Some(V)),
        (
            0x39,
            |r| u64::from(r.brc[1]) << 16 | u64::from(r.brs1),
            Some(0xA5C3_A5C3),
            Some(V),
        ),
        (0x3A, |r| u64::from(r.brs1), Some(0xA5C3), Some(V)),
        (0x3B, |r| u64::from(r.csr), Some(0xA5C3), Some(V)),
        (0x3C, |r| u64::from(r.rsa[0]), Some(0xC3_0000), Some(0xC3)),
        (0x3D, |r| u64::from(r.rsa[0]), Some(0xA5C3), Some(V)),
        (0x3E, |r| u64::from(r.rea[0]), Some(0xC3_0000), Some(0xC3)),
        (0x3F, |r| u64::from(r.rea[0]), Some(0xA5C3), Some(V)),
        (0x40, |r| u64::from(r.rsa[1]), Some(0xC3_0000), Some(0xC3)),
        (0x41, |r| u64::from(r.rsa[1]), Some(0xA5C3), Some(V)),
        (0x42, |r| u64::from(r.rea[1]), Some(0xC3_0000), Some(0xC3)),
        (0x43, |r| u64::from(r.rea[1]), Some(0xA5C3), Some(V)),
        (0x44, |r| u64::from(r.rptc), Some(0xA5C3), Some(V)),
        (0x45, |r| u64::from(r.ier[1]), Some(0x05C3), Some(0x05C3)),
        (
            0x46,
            |r| u64::from(r.ifr[1]),
            Some(0x07FF & !0x05C3),
            Some(0x07FF & !0x05C3),
        ),
        (0x47, |r| u64::from(r.dbier[0]), Some(0xA5C0), Some(0xA5C0)),
        (0x48, |r| u64::from(r.dbier[1]), Some(0x05C3), Some(0x05C3)),
        (0x49, |r| u64::from(r.ivpd), Some(0xA5C3), Some(V)),
        (0x4A, |r| u64::from(r.ivph), Some(0xA5C3), Some(V)),
        (0x4C, |r| u64::from(r.ssp), Some(0xA5C3), Some(V)),
        (0x4D, |r| u64::from(r.sp), Some(0xA5C3), Some(V)),
        // the status registers and their C54x aliases
        (0x02, |_| 0, None, None),
        (0x03, |_| 0, None, None),
        (0x04, |_| 0, None, None),
        (0x06, |_| 0, None, None),
        (0x07, |_| 0, None, None),
        (0x1D, |_| 0, None, None),
        (0x4B, |_| 0, None, None),
    ];
    if lead3 {
        v.push((0x2C, |r| u64::from(r.mdp05), Some(0x43), Some(0x43)));
        v.push((0x2D, |r| u64::from(r.mdp67), Some(0x43), Some(0x43)));
        // the acknowledgement word: a store leaves it
        v.push((0x37, |r| u64::from(r.mmr37), Some(0), None));
    } else {
        v.push((0x37, |r| u64::from(r.mmr37), Some(0xA5C3), Some(V)));
        v.push((0x4E, |r| u64::from(r.sph), Some(0x43), Some(0x43)));
        v.push((0x4F, |r| u64::from(r.cdph), Some(0x43), Some(0x43)));
    }
    v
}

/// `MOV AR1, mmap(@addr)` with AR1 = [`V`] (a status register's own value for one of those), then `MOV mmap(@addr),
/// T3`, on a core in `cfg` with IFR0 = FFFCh and IFR1 = 7FFh, after `prep`: the registers after the store and T3.
fn store_and_load(cfg: Config, addr: u8, prep: &dyn Fn(&mut Regs)) -> (Regs, u16) {
    const MOV_SRC_SMEM: &str = "1100SSSS MMMMMMMM"; // not-a-model-name: an opcode bit pattern
    let mut a = Asm::default();
    a.ins(
        MOV_SRC_SMEM,
        &[(b'S', 9), (b'M', u32::from(addr) << 1)],
        None,
        &[Qual::Mmap],
    );
    a.ins(
        MOV_SMEM_DST,
        &[(b'M', u32::from(addr) << 1), (b'D', 7)],
        None,
        &[Qual::Mmap],
    );
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(CODE, &a.bytes);
    let mut c: Lead3<BareBus> = Lead3::new(cfg);
    c.force_pc(CODE);
    let r = c.regs_mut();
    (r.ifr, r.ar[1]) = ([0xFFFC, 0x07FF], V);
    prep(r);
    let status = [
        (0x02, 0),
        (0x03, 1),
        (0x04, 3),
        (0x06, 0),
        (0x07, 1),
        (0x1D, 3),
        (0x4B, 2),
    ];
    if let Some(&(_, i)) = status.iter().find(|(x, _)| *x == addr) {
        let s = c.regs().status(i);
        c.regs_mut().ar[1] = s;
    }
    assert_eq!(
        c.step(&mut bus),
        Step::Ran,
        "{:?} store {addr:02X}h: {:?}",
        cfg.page,
        c.stopped()
    );
    let stored = *c.regs();
    assert_eq!(
        c.step(&mut bus),
        Step::Ran,
        "{:?} load {addr:02X}h: {:?}",
        cfg.page,
        c.stopped()
    );
    (stored, c.regs().t[3])
}

#[test]
fn every_declared_mmr_stores_and_loads_by_table_2_2() {
    // SPRU371F Table 2-2 (the map) and Table 2-1 (the widths) [C:doc], every address the page model declares: a
    // register narrower than 16 bits keeps the write's low bits and loads zero-extended (IER1/DBIER1 bits 10-0,
    // IER0/DBIER0 bits 15-2, PDP 9 bits, the page registers 7, XPC 8), a guard register ACxG holds bits 39-32, the
    // repeat addresses' high words bits 23-16, IFR0/IFR1 clear the bits a write sets (§2.8.2), BRC1 loads BRS1 too
    // (note 3); under the Lead3 MMR 37h is an acknowledgement a store leaves
    for cfg in [Config::lead3(), Config::rev2()] {
        let lead3 = cfg.page == PageModel::Lead3Mdp;
        for (addr, get, stored, read) in mmr_cases(lead3) {
            let (s, t3) = store_and_load(cfg, addr, &|_| {});
            if let Some(want) = stored {
                assert_eq!(get(&s), want, "{:?} {addr:02X}h stored", cfg.page);
            }
            if let Some(want) = read {
                assert_eq!(t3, want, "{:?} {addr:02X}h loaded", cfg.page);
            }
        }
        // the accumulators' three words over AC = 12_3456_7890h: bits 15-0, 31-16, 39-32
        for (addr, n, want, read) in [
            (0x08, 0, 0x12_3456_A5C3, V),
            (0x09, 0, 0x12_A5C3_7890, V),
            (0x0A, 0, 0xC3_3456_7890, 0xC3),
            (0x0B, 1, 0x12_3456_A5C3, V),
            (0x0C, 1, 0x12_A5C3_7890, V),
            (0x0D, 1, 0xC3_3456_7890, 0xC3),
            (0x24, 2, 0x12_3456_A5C3, V),
            (0x25, 2, 0x12_A5C3_7890, V),
            (0x26, 2, 0xC3_3456_7890, 0xC3),
            (0x28, 3, 0x12_3456_A5C3, V),
            (0x29, 3, 0x12_A5C3_7890, V),
            (0x2A, 3, 0xC3_3456_7890, 0xC3),
        ] {
            let (s, t3) = store_and_load(cfg, addr, &|r| r.ac[n] = 0x12_3456_7890);
            assert_eq!((s.ac[n], t3), (want, read), "{:?} {addr:02X}h", cfg.page);
        }
    }
}
