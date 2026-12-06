// SPDX-License-Identifier: MPL-2.0

//! The entry points the A unit's own rows do not reach: the D unit's dual reads and writes and its coefficient
//! operands on the B bus, alone or with a single operand, and the address-only form; each against SPRU371F's rules.

use alloc::vec::Vec;

use ngfxe_emu_core::AddrSpace;
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::dual_indirect as xy;
use ngfxe_isa_c55x::table::{Qual, ROWS};

use super::{Dual, Size, address, cmem, dual, dual_cmem, dual_kind, modify, smem, smem_cmem};
use crate::bus::BusFault;
use crate::config::Config;
use crate::exec::{Core, Ea, Exec};
use crate::harness::BareBus;
use crate::predecode::{Op, decode_bundle};
use crate::status::{self, Mode};
use crate::stop::Stop;
use crate::tripwire::Trip;
use crate::unit::Table;

/// `bits` with `fields` and `quals`, decoded at program byte 1000h over 128 KiB of RAM.
fn decoded(bits: &str, fields: &[(u8, u32)], ext: Option<u32>, quals: &[Qual]) -> (Op<BareBus>, BareBus) {
    let e = encode_bits(bits, fields, false, ext, quals).unwrap_or_else(|e| panic!("{bits}: {e:?}"));
    let mut code = Vec::new();
    code.extend_from_slice(e.bytes());
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(0x1000, &code);
    let table = Table::empty();
    let b = decode_bundle(&mut bus, &table, Config::lead3().page, 0x1000);
    (b.a, bus)
}

/// Runs `f` on `op` over a Lead3 core whose registers `setup` sets; the result and the core after.
fn with<R>(
    op: &Op<BareBus>,
    bus: &mut BareBus,
    setup: impl FnOnce(&mut Core),
    f: impl FnOnce(&mut Exec<'_, BareBus>, &Op<BareBus>) -> R,
) -> (R, Core) {
    let mut core = Core::new(Config::lead3());
    setup(&mut core);
    let r = f(&mut Exec::new(&mut core, bus, 0x1000, 0x1000), op);
    (r, core)
}

const ADD_XY: &str = "10000001 mmmmmmnn nnnn00dd";

#[test]
fn a_dual_read_s_ymem_and_a_dual_write_s_xmem_do_not_reach_the_mmrs() {
    // SPRU371F Table 6-20: the C bus (a dual read's Ymem) and the F bus (a dual write's Xmem); a move reaches both
    let refused = |write| {
        Err(Stop::Unmapped {
            space: AddrSpace::Data,
            addr: 0x10,
            write,
            fault: BusFault::Refused,
        })
    };
    let (op, mut bus) = decoded(ADD_XY, &[(b'm', xy(2, 0)), (b'n', xy(3, 0))], None, &[]);
    let regs = |c: &mut Core| (c.regs.ar[2], c.regs.ar[3]) = (0x0010, 0x0010);
    for (kind, want) in [
        (Dual::Read, refused(false)),
        (Dual::Write, refused(true)),
        (Dual::Move, Ok((Ea::Mmr(0x10), Ea::Mmr(0x10)))),
    ] {
        let (got, _) = with(&op, &mut bus, regs, |x, o| dual(x, o, Size::Word, kind));
        assert_eq!(got, want, "{kind:?}");
    }
    // a data Ymem for a read is fine
    let (got, _) = with(
        &op,
        &mut bus,
        |c| (c.regs.ar[2], c.regs.ar[3]) = (0x0010, 0x0300),
        |x, o| dual(x, o, Size::Word, Dual::Read),
    );
    assert_eq!(got, Ok((Ea::Mmr(0x10), Ea::Data(0x0300))));
}

#[test]
fn a_port_qualifier_moves_only_the_operand_it_names() {
    // SPRU374G p. 5-363: port() read for a read Xmem, port() write for a written Ymem; else refused; never a long
    let no_operand = Err(Stop::Invalid("a port() qualifier no dual operand takes"));
    let cases = [
        (
            Dual::Read,
            Qual::PortRead,
            Size::Word,
            Ok((Ea::Io(0x0100), Ea::Data(0x0200))),
        ),
        (
            Dual::Write,
            Qual::PortWrite,
            Size::Word,
            Ok((Ea::Data(0x0100), Ea::Io(0x0200))),
        ),
        (Dual::Write, Qual::PortRead, Size::Word, no_operand),
        (Dual::Read, Qual::PortWrite, Size::Word, no_operand),
        (
            Dual::Move,
            Qual::PortRead,
            Size::Long,
            Err(Stop::Invalid("port() on a long dual operand")),
        ),
    ];
    for (kind, q, size, want) in cases {
        let (op, mut bus) = decoded(ADD_XY, &[(b'm', xy(2, 0)), (b'n', xy(3, 0))], None, &[q]);
        let (got, _) = with(
            &op,
            &mut bus,
            |c| (c.regs.ar[2], c.regs.ar[3]) = (0x0100, 0x0200),
            |x, o| dual(x, o, size, kind),
        );
        assert_eq!(got, want, "{kind:?} {q:?} {size:?}");
    }
}

#[test]
fn three_operands_from_one_register_state() {
    // MPY *AR2+, *CDP+, AC0 :: MPY *AR3-, *CDP+, AC1: all three addresses first, then the three updates; CDP's
    // page MDP on the Lead3; a coefficient MMR is refused (the B bus, Table 6-20)
    let (op, mut bus) = decoded(
        "10000010 mmmmmmnn nnnn00cc uwddbbgr",
        &[(b'm', xy(2, 1)), (b'n', xy(3, 2)), (b'c', 1)],
        None,
        &[],
    );
    let (got, core) = with(
        &op,
        &mut bus,
        |c| {
            let r = &mut c.regs;
            (r.ar[2], r.ar[3], r.cdp, r.mdp05, r.dph) = (0x0300, 0x0400, 0x0500, 0x01, 0x00);
        },
        |x, o| dual_cmem(x, o, Size::Word, Dual::Read, Size::Word),
    );
    assert_eq!(got, Ok((Ea::Data(0x01_0300), Ea::Data(0x01_0400), Ea::Data(0x00_0500))));
    assert_eq!(
        (core.regs.ar[2], core.regs.ar[3], core.regs.cdp),
        (0x0301, 0x03FF, 0x0501)
    );
    let (got, _) = with(
        &op,
        &mut bus,
        |c| (c.regs.ar[2], c.regs.ar[3], c.regs.cdp) = (0x0300, 0x0400, 0x0020),
        |x, o| dual_cmem(x, o, Size::Word, Dual::Read, Size::Word),
    );
    assert!(matches!(
        got,
        Err(Stop::Unmapped {
            addr: 0x20,
            fault: BusFault::Refused,
            ..
        })
    ));
}

#[test]
fn smem_and_cmem_together() {
    // MPYM *AR3+, *CDP+, AC0 (the coefficient on the B bus): both formed, both updated
    let (op, mut bus) = decoded("11010001 MMMMMMMM Urdd00cc", &[(b'M', 0x63), (b'c', 1)], None, &[]);
    let (got, core) = with(
        &op,
        &mut bus,
        |c| (c.regs.ar[3], c.regs.cdp) = (0x0300, 0x0600),
        |x, o| smem_cmem(x, o, Size::Word, Size::Word, true),
    );
    assert_eq!(got, Ok((Ea::Data(0x0300), Ea::Data(0x0600))));
    assert_eq!((core.regs.ar[3], core.regs.cdp), (0x0301, 0x0601));
    // Smem *CDP (not modifying) with Cmem *CDP+: both at CDP's old value; *CDP+ with *CDP+ is two updates: a stop
    let (op, mut bus) = decoded("11101111 MMMMMMMM xxxx00cc", &[(b'M', 0x71), (b'c', 1)], None, &[]);
    let (got, core) = with(
        &op,
        &mut bus,
        |c| c.regs.cdp = 0x0600,
        |x, o| smem_cmem(x, o, Size::Word, Size::Word, false),
    );
    assert_eq!((got, core.regs.cdp), (Ok((Ea::Data(0x0600), Ea::Data(0x0600))), 0x0601));
    let (op, mut bus) = decoded("11101111 MMMMMMMM xxxx00cc", &[(b'M', 0x91), (b'c', 1)], None, &[]);
    let (got, _) = with(
        &op,
        &mut bus,
        |c| c.regs.cdp = 0x0600,
        |x, o| smem_cmem(x, o, Size::Word, Size::Word, false),
    );
    assert_eq!(
        got,
        Err(Stop::Invalid(
            "one pointer modified twice by one instruction's operands"
        ))
    );
}

#[test]
fn the_address_only_form() {
    // AMAR Smem, XAdst / AMOV k23, XAdst (SPRU374G pp. 5-56, 5-67): offsets yes, modification and I/O no
    let mov = "1010DDDD MMMMMMMM";
    let modifying = Err(Stop::Invalid(
        "a pointer modification where the row takes an address only",
    ));
    let io = Err(Stop::Invalid("an I/O operand where the row takes a data address"));
    for (m, ext, q, want) in [
        (0x6D_u32, Some(5_u32), &[][..], Ok(0x05_0105)), // *AR3(#5), MDP05 = 5
        (0x31, Some(0x12_3456), &[][..], Ok(0x12_3456)), // *(#k23)
        (0x0A, None, &[][..], Ok(0x10_2005)),            // @5 with DPH = 10h, DP = 2000h
        (0x0A, None, &[Qual::Mmap][..], Ok(0x05)),       // mmap(@5)
        (0x63, None, &[][..], modifying),                // *AR3+
        (0x61, None, &[Qual::PortRead][..], io),         // port(*AR3)
    ] {
        let (op, mut bus) = decoded(mov, &[(b'M', m), (b'D', 7)], ext, q);
        let (got, core) = with(
            &op,
            &mut bus,
            |c| {
                let r = &mut c.regs;
                (r.ar[3], r.mdp05, r.dph, r.dp) = (0x0100, 0x05, 0x10, 0x2000);
            },
            address,
        );
        assert_eq!(got, want, "{m:02X} {q:?}");
        assert_eq!(core.regs.ar[3], 0x0100, "never modified");
    }
}

#[test]
fn amar_of_a_direct_operand_changes_nothing() {
    let (op, mut bus) = decoded("10110100 MMMMMMMM", &[(b'M', 0x0A)], None, &[]);
    let (got, core) = with(&op, &mut bus, |_| {}, modify);
    assert_eq!(got, Ok(()));
    assert_eq!(core.regs, Core::new(Config::lead3()).regs);
}
#[test]
fn the_coefficient_alone() {
    // MPYM *AR3, *CDP+, AC1 formed as the D unit does, Smem first: the coefficient in a circular buffer (CDPLC, BKC
    // = 3, BSAC = 0400h) at index 2 wraps to 0 and has BSAC added (SPRU371F §6.11); MDP's page, MDP05 another: the
    // CDP-page tripwire counts once
    const MPYM: &str = "11010001 MMMMMMMM Urdd00cc";
    let (op, mut bus) = decoded(MPYM, &[(b'M', 3 << 5 | 1), (b'd', 1), (b'c', 1)], None, &[]);
    let setup = |c: &mut Core| {
        assert!(status::set(c.cfg.status, &mut c.regs, Mode::Cdplc, true));
        let r = &mut c.regs;
        (r.ar[3], r.cdp, r.bk[2], r.bsa[4], r.dph, r.mdp05) = (0x0300, 2, 3, 0x0400, 0x01, 0x05);
    };
    let (got, core) = with(&op, &mut bus, setup, |x, o| {
        let s = smem(x, o)?;
        Ok::<_, Stop>((s, cmem(x, o, Size::Word, true)?))
    });
    assert_eq!(got, Ok((Ea::Data(0x05_0300), Ea::Data(0x01_0402))));
    assert_eq!(core.regs.cdp, 0);
    assert_eq!(core.trips.count(Trip::CdpPage), 1);
    // an MMR: refused on the B bus, reached by the memory moves' coefficient (not on it)
    let low = |c: &mut Core| (c.regs.cdp, c.regs.dph) = (0x0010, 0);
    let (got, _) = with(&op, &mut bus, low, |x, o| cmem(x, o, Size::Word, true));
    assert_eq!(
        got,
        Err(Stop::Unmapped {
            space: AddrSpace::Data,
            addr: 0x10,
            write: false,
            fault: BusFault::Refused
        })
    );
    let (got, core) = with(&op, &mut bus, low, |x, o| cmem(x, o, Size::Word, false));
    assert_eq!((got, core.regs.cdp), (Ok(Ea::Mmr(0x10)), 0x0011));
}

/// Every row's dual-operand kind follows its syntax.
#[test]
fn the_dual_kind_table_reads_the_syntax() {
    for (i, r) in ROWS.iter().enumerate() {
        let s = r.syntax;
        let want = if s == "MOV {m}, {n}" || s == "MOV dbl({m}), dbl({n})" || s.contains(":: MOV HI(") {
            Dual::Move
        } else if s == "MOV {s}, {m}, {n}" {
            Dual::Write
        } else {
            Dual::Read
        };
        assert_eq!(dual_kind(u16::try_from(i).unwrap()), want, "{s}");
    }
}
