// SPDX-License-Identifier: MPL-2.0

//! The CTSI's device tests for TIKU's revision (`ctsi::tiku`), against Nokia's register tool.

use super::*;
use ngfxe_ip_upp::ctsi::CtsiConfig;
use ngfxe_ip_upp::ctsi::tiku::{self, MaskOwner, NoSuchLine, REGS_TIKU, TikuCtsi, TikuPart};

/// TIKU's CTSI as Nokia's register tool lists the "TikuEdge v1.1" device's `2GBody/CTSI` group: `(offset, name,
/// read-only)` — read-only where the tool's access code is 1.
const TOOL_ROWS: [(u32, &str, bool); 167] = [
    (0x000, "CTSIARR", false),
    (0x002, "CTSISSSR", false),
    (0x004, "CTSISSCR", false),
    (0x006, "CTSISWDCR", false),
    (0x008, "CTSIMCUIMSR1", false),
    (0x00A, "CTSIMCUIMCR1", false),
    (0x00C, "CTSIMCUIMSR2", false),
    (0x00E, "CTSIMCUIMCR2", false),
    (0x010, "CTSIMCUIMSR3", false),
    (0x012, "CTSIMCUIMCR3", false),
    (0x014, "CTSIMCUIMSR4", false),
    (0x016, "CTSIMCUIMCR4", false),
    (0x018, "CTSIMCUIMSR5", false),
    (0x01A, "CTSIMCUIMCR5", false),
    (0x01C, "CTSIMCUIMSR6", false),
    (0x01E, "CTSIMCUIMCR6", false),
    (0x020, "CTSIMCUIMSR7", false),
    (0x022, "CTSIMCUIMCR7", false),
    (0x024, "CTSIMCUIMMR", false),
    (0x026, "CTSIMCUIMMCVR", false),
    (0x028, "CTSIMCUFMMR", false),
    (0x02A, "CTSIMCUFMMCVR", false),
    (0x02C, "CTSISFSSR", false),
    (0x02E, "CTSISFSCR", false),
    (0x030, "CTSIMCUCCSR1", false),
    (0x032, "CTSIMCUCCCR1", false),
    (0x034, "CTSIMCUCCSR2", false),
    (0x036, "CTSIMCUCCCR2", false),
    (0x038, "CTSISCCHR", false),
    (0x03A, "CTSISCCLR", false),
    (0x03C, "CTSIDSPDMAIRSR1", false),
    (0x03E, "CTSIDSPDMAIRSR2", false),
    (0x040, "CTSIRETHR", false),
    (0x042, "CTSIRETLR", false),
    (0x044, "CTSIGUBRSR", false),
    (0x046, "CTSIMUBRSR", false),
    (0x048, "CTSISCSBFTCR", false),
    (0x04A, "CTSIDSPCCSR1", false),
    (0x04C, "CTSIDSPCCCR1", false),
    (0x04E, "CTSIDSPCCSR2", false),
    (0x050, "CTSIDSPCCCR2", false),
    (0x052, "CTSIDSPIMSR1", false),
    (0x054, "CTSIDSPIMCR1", false),
    (0x056, "CTSIDSPIMSR2", false),
    (0x058, "CTSIDSPIMCR2", false),
    (0x05A, "CTSIDSPIMSR3", false),
    (0x05C, "CTSIDSPIMCR3", false),
    (0x05E, "CTSIDSPIMSR4", false),
    (0x060, "CTSIDSPIMCR4", false),
    (0x062, "CTSIDSPIMSR5", false),
    (0x064, "CTSIDSPIMCR5", false),
    (0x066, "CTSIDSPIMSR6", false),
    (0x068, "CTSIDSPIMCR6", false),
    (0x06A, "CTSIDSPIMSR7", false),
    (0x06C, "CTSIDSPIMCR7", false),
    (0x06E, "CTSIRTCSR", false),
    (0x070, "CTSIRTCCR", false),
    (0x0B2, "CTSITTR", false),
    (0x0B4, "CTSITSTR", false),
    (0x0B6, "CTSIRTR", false),
    (0x0B8, "CTSIIIDR1", false),
    (0x0BA, "CTSIIIDR2", false),
    (0x0BC, "CTSIGIOOFFTRA", false),
    (0x0BE, "CTSIGIOONTRB", false),
    (0x0C0, "CTSIGIOOFFTRB", false),
    (0x0C2, "CTSIGPFTCITR0", false),
    (0x0C4, "CTSIGPFTCITR1", false),
    (0x0C6, "CTSIGPFTCITR2", false),
    (0x0C8, "CTSIGPFTCITR3", false),
    (0x0CA, "CTSIGPFTCITR4", false),
    (0x0CC, "CTSIGPFTCITR5", false),
    (0x0CE, "CTSIGPFTCITR6", false),
    (0x0D0, "CTSIGPFTCITR7", false),
    (0x0D2, "CTSIGPFTCITR8", false),
    (0x0D4, "CTSINMFTCITR", false),
    (0x0D6, "CTSIPABONTR", false),
    (0x0D8, "CTSIPABOFFTR", false),
    (0x0DA, "CTSIMFICLKONTXTR", false),
    (0x0DC, "CTSIMFICLKOFFTXTR", false),
    (0x0DE, "CTSIMFICLKONRXTR", false),
    (0x0E0, "CTSIMFICLKOFFRXTR", false),
    (0x0E2, "CTSIDSTR", false),
    (0x0E4, "CTSIFTC", false),
    (0x0E6, "CTSIFTCLR", false),
    (0x0E8, "CTSIFTCITR", false),
    (0x0EA, "CTSIFC", false),
    (0x0EC, "CTSIFCLR", false),
    (0x0EE, "CTSIFCITR", false),
    (0x0F0, "TIKU_NOT_USED1", false),
    (0x0F2, "CTSISFTCCR", false),
    (0x0F4, "CTSIFTCCR", false),
    (0x0F6, "CTSIFCCR", false),
    (0x0F8, "CTSIHRFTCLR", false),
    (0x0FA, "CTSISETR", false),
    (0x0FC, "CTSIGIOONTRA", false),
    (0x0FE, "CTSIDSPGPTR", false),
    (0x100, "CTSIIIDR3", false),
    (0x102, "CTSIIIDR4", false),
    (0x104, "CTSIIIDR5", false),
    (0x106, "CTSIIIDR6", false),
    (0x108, "CTSIIIDR7", false),
    (0x10A, "CTSIMCUDMAIRSR1", false),
    (0x10C, "CTSIMCUDMAIRSR2", false),
    (0x10E, "CTSICTCWCR", false),
    (0x110, "NOT_USED1", false),
    (0x112, "CTSIMTPCR", false),
    (0x114, "CTSIMTPLR", false),
    (0x116, "CTSIMTCR", false),
    (0x118, "CTSIMTITR", false),
    (0x11A, "CTSIMNFITR", false),
    (0x11C, "CTSITASTR", false),
    (0x11E, "CTSIFC2ITR", false),
    (0x120, "CTSIFMCFR", false),
    (0x122, "CTSISCFMR", false),
    (0x124, "CTSISCFMTR", false),
    (0x126, "CTSIIIDR8", true),
    (0x128, "CTSIIIDR9", false),
    (0x12A, "CTSIADSPDMAIRSR1", false),
    (0x12C, "CTSIADSPDMAIRSR1B", false),
    (0x12E, "CTSIADSPDMAIRSR2", false),
    (0x130, "CTSIADSPDMAIRSR2B", false),
    (0x132, "CTSIDSPDMAIRSR1B", false),
    (0x134, "CTSIDSPDMAIRSR2B", false),
    (0x136, "CTSIMCUDMAIRSR1B", false),
    (0x138, "CTSIMCUDMAIRSR2B", false),
    (0x13A, "CTSIADSPOSTITR1", false),
    (0x13C, "CTSIADSPOSTITR2", false),
    (0x13E, "CTSICDSPOSTITR1", false),
    (0x140, "CTSICDSPOSTITR2", false),
    (0x142, "CTSIADSPOSTCR1", true),
    (0x144, "CTSIADSPOSTCR2", true),
    (0x146, "CTSICDSPOSTCR1", true),
    (0x148, "CTSICDSPOSTCR2", true),
    (0x14A, "CTSINMFTCITR2", false),
    (0x14C, "CTSISFTCCLVR", false),
    (0x14E, "CTSISFTCCAVR", false),
    (0x150, "CTSISFTCCSVR", false),
    (0x152, "CTSIPSFTCCWVR", false),
    (0x154, "CTSIMCUIMSR8", false),
    (0x156, "CTSIMCUIMCR8", false),
    (0x158, "CTSIMCUIMSR9", false),
    (0x15A, "CTSIMCUIMCR9", false),
    (0x15C, "CTSIDSPIMSR8", false),
    (0x15E, "CTSIDSPIMCR8", false),
    (0x160, "CTSIDSPIMSR9", false),
    (0x162, "CTSIDSPIMCR9", false),
    (0x164, "CTSIADSPIMSR1", false),
    (0x166, "CTSIADSPIMCR1", false),
    (0x168, "CTSIADSPIMSR2", false),
    (0x16A, "CTSIADSPIMCR2", false),
    (0x16C, "CTSIADSPIMSR3", false),
    (0x16E, "CTSIADSPIMCR3", false),
    (0x170, "CTSIADSPIMSR4", false),
    (0x172, "CTSIADSPIMCR4", false),
    (0x174, "CTSIADSPIMSR5", false),
    (0x176, "CTSIADSPIMCR5", false),
    (0x178, "CTSIADSPIMSR6", false),
    (0x17A, "CTSIADSPIMCR6", false),
    (0x17C, "CTSIADSPIMSR7", false),
    (0x17E, "CTSIADSPIMCR7", false),
    (0x180, "CTSIADSPIMSR8", false),
    (0x182, "CTSIADSPIMCR8", false),
    (0x184, "CTSIADSPIMSR9", false),
    (0x186, "CTSIADSPIMCR9", false),
    (0x188, "CTSIDFTR", false),
    (0x18A, "CTSIRTC2SR", false),
    (0x18C, "CTSIRTC2CR", false),
];

/// TIKU's block on the device bracket, as `Fix` holds the UPP's.
struct Tk {
    ctx: Ctx,
    t: TikuCtsi,
    spy: Spy,
    ports: Wiring,
}

/// TIKU's block, as its node builds it (the timer at one edge per tick: no clock given).
fn fix(name: &'static str) -> Tk {
    Tk {
        ctx: Ctx::new(name),
        t: TikuCtsi::build(&CtsiConfig::machine(0), 0).unwrap(),
        spy: Spy::default(),
        ports: Wiring::default(),
    }
}

impl Tk {
    fn access(&self, off: u32, kind: AccessKind) -> Access {
        let ac = AccessCtx {
            master: MasterId::MCU,
            origin: Origin {
                pc: 0x0010_0000,
                lr: 0x0010_0100,
                mode: 0,
            },
            attrs: AccessAttrs::CPU,
            time: clock::time(self.ctx.now),
        };
        Access::new(&ac, AddrSpace::Data, off, Width::W16, kind)
    }

    fn drain(&mut self) {
        let mut fab = Fabric {
            ctsi: &mut self.t.ctsi,
            spy: &mut self.spy,
        };
        self.ctx.drain(&mut fab);
    }

    fn rd16(&mut self, off: u32) -> u16 {
        let a = self.access(off, AccessKind::Read);
        let cb = self.ctx.fx.enter_callback(false);
        let v = self.t.read_with(&a, &mut self.ctx.fx, &mut self.ports);
        if self.ctx.fx.leave_callback(cb) {
            self.drain();
        }
        (v & 0xFFFF) as u16
    }

    fn wr16(&mut self, off: u32, v: u16) {
        self.wr16_by(MasterId::MCU, off, v);
    }

    /// A write by bus master `master`.
    fn wr16_by(&mut self, master: MasterId, off: u32, v: u16) {
        let mut a = self.access(off, AccessKind::Write);
        a.master = master;
        let cb = self.ctx.fx.enter_callback(true);
        self.t.write_with(&a, u32::from(v), &mut self.ctx.fx, &mut self.ports);
        if self.ctx.fx.leave_callback(cb) {
            self.drain();
        }
    }

    fn raise(&mut self, id: u32) {
        self.ctx.fx.raise(NetId(id as u16));
        self.drain();
    }

    fn tick(&mut self) {
        let now = self.ctx.now;
        self.t.ctsi.tick(now, &mut self.ctx.fx, &mut self.ports);
        self.drain();
    }

    fn reset(&mut self) {
        self.t.reset_at(self.ctx.now);
    }

    fn peek(&self, off: u32) -> u32 {
        self.t.peek_at(off, self.ctx.now)
    }
}

/// The table is the tool's: each of its 167 rows is a register of that name at that offset (TIKU's own read-only ones
/// without a writer), the UPP's 32 holes stay reserved, and there is nothing else. Every register HLE mode's table
/// decodes is kept as it is there, including the two write-only command ports and six read-only counters that the tool
/// marks read-write.
#[test]
fn tiku_table_is_the_tools() {
    let (mut regs, mut holes) = (0, 0);
    for off in (0..tiku::SIZE).step_by(2) {
        match (REGS_TIKU.slot(off), TOOL_ROWS.iter().find(|r| r.0 == off)) {
            (Some(Slot::Reg(s)), Some(&(_, name, ro))) => {
                regs += 1;
                assert_eq!(s.name, name, "+0x{off:03X}");
                if !matches!(ctsi::REGS.slot(off), Some(Slot::Reg(_))) {
                    assert!(s.read.is_some(), "+0x{off:03X} {name} reads");
                    assert_eq!(
                        s.write.is_none(),
                        ro,
                        "+0x{off:03X} {name}: read-only as the tool marks it"
                    );
                }
            }
            (Some(Slot::Reserved), None) => {
                holes += 1;
                assert!((0x72..=0xB0).contains(&off), "+0x{off:03X} reserved");
            }
            (s, r) => panic!("+0x{off:03X}: slot {:?}, row {r:?}", s.map(|_| ())),
        }
    }
    assert_eq!((regs, holes), (167, 32));
    assert_eq!(REGS_TIKU.slots.len() as u32, tiku::NREGS);
    for off in (0..ctsi::SIZE).step_by(2) {
        if let Some(Slot::Reg(u)) = ctsi::REGS.slot(off) {
            let Some(Slot::Reg(t)) = REGS_TIKU.slot(off) else {
                panic!("+0x{off:03X} {} is not in TIKU's table", u.name)
            };
            assert_eq!(
                (
                    t.name,
                    t.rung,
                    t.contract,
                    t.legal_mask,
                    t.read.is_some(),
                    t.write.is_some()
                ),
                (
                    u.name,
                    u.rung,
                    u.contract,
                    u.legal_mask,
                    u.read.is_some(),
                    u.write.is_some()
                ),
                "+0x{off:03X} as HLE mode's"
            );
        }
    }
    assert_eq!((ctsi::SIZE, tiku::SIZE), (0x12E, 0x18E));
}

/// The banks' and the masks' places are the tool's names: `CTSIMCUIMSR/IMCR<b>`, `CTSIIIDR<b>`, `CTSIDSPIMSR<b>`,
/// `CTSIADSPIMSR<b>` for the nine banks; `mask_at` names the pairs TIKU adds.
#[test]
fn tiku_banks_are_the_tools() {
    let name = |off: u32| REGS_TIKU.name_at(off).unwrap_or("");
    for b in 0..9u32 {
        let n = b + 1;
        assert_eq!(name(tiku::imsr(b)), format!("CTSIMCUIMSR{n}"));
        assert_eq!(name(tiku::imcr(b)), format!("CTSIMCUIMCR{n}"));
        assert_eq!(name(tiku::iidr_off(b)), format!("CTSIIIDR{n}"));
        assert_eq!(name(tiku::cdsp_imsr(b)), format!("CTSIDSPIMSR{n}"));
        assert_eq!(name(tiku::cdsp_imsr(b) + 2), format!("CTSIDSPIMCR{n}"));
        assert_eq!(name(tiku::adsp_imsr(b)), format!("CTSIADSPIMSR{n}"));
        assert_eq!(name(tiku::adsp_imsr(b) + 2), format!("CTSIADSPIMCR{n}"));
        assert_eq!(
            tiku::mask_at(tiku::cdsp_imsr(b)),
            Some((MaskOwner::CDsp, b as usize, true))
        );
        assert_eq!(
            tiku::mask_at(tiku::adsp_imsr(b) + 2),
            Some((MaskOwner::ADsp, b as usize, false))
        );
        if b < 7 {
            assert_eq!(tiku::imsr(b), ctsi::imsr(b));
            assert_eq!(tiku::mask_at(tiku::imsr(b)), None, "the UPP's seven are HLE mode's");
        } else {
            assert_eq!(tiku::mask_at(tiku::imcr(b)), Some((MaskOwner::Mcu, b as usize, false)));
        }
    }
    assert_eq!(tiku::iidr_off(9), 0xFFFF_FFFF);
}

/// Under the abort policy every row answers each read and write its slot declares, with no abort and nothing unknown,
/// reserved, write-only or read-only. The refused accesses are only counted: reads of HLE mode's two write-only command
/// ports, and writes of its six read-only counters and TIKU's five read-only rows.
#[test]
fn tiku_every_row_answers() {
    let mut f = fix("tiku-rows");
    f.ctx.fx.set_fault_policy(FaultPolicy::Abort);
    let slot = |off: u32| match REGS_TIKU.slot(off) {
        Some(Slot::Reg(s)) => (s.read.is_some(), s.write.is_some()),
        _ => (false, false),
    };
    for &(off, name, _) in &TOOL_ROWS {
        let (r, w) = slot(off);
        if r {
            f.rd16(off);
        }
        if w {
            f.wr16(off, 0);
        }
        assert!(f.ctx.fx.take_abort().is_none(), "+0x{off:03X} {name}");
    }
    let c = *f.ctx.fx.counters();
    assert_eq!(
        (
            c.n_unknown_reads,
            c.n_unknown_writes,
            c.n_reserved_access,
            c.n_wo_reads,
            c.n_ro_writes
        ),
        (0, 0, 0, 0, 0)
    );
    let (mut wo, mut ro) = (0, 0);
    for &(off, _, _) in &TOOL_ROWS {
        let (r, w) = slot(off);
        if !r {
            f.rd16(off);
            wo += 1;
        }
        if !w {
            f.wr16(off, 0x1234);
            ro += 1;
        }
    }
    assert_eq!((wo, ro), (2, 6 + 5));
    let c = *f.ctx.fx.counters();
    assert_eq!(
        (c.n_wo_reads, c.n_ro_writes, c.n_unknown_reads, c.n_unknown_writes),
        (2, 11, 0, 0)
    );
    // past TIKU's window: unknown, as anywhere past a table
    f.rd16(tiku::SIZE);
    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 1);
}

/// TIKU's rows past the UPP's window are unknown on the UPP's block. TIKU's block refuses a raise past the ninth bank
/// or bit 15.
#[test]
fn tiku_rows_are_unknown_on_the_upps_block() {
    let mut f = Fix::new("upp-rows");
    f.rd16(tiku::imsr(7));
    f.wr16(tiku::adsp_imsr(0), 0xFFFF);
    let c = *f.ctx.fx.counters();
    assert_eq!((c.n_unknown_reads, c.n_unknown_writes), (1, 1));
    let mut t = fix("tiku-lines");
    assert_eq!(t.t.raise_at(9, 0), Err(NoSuchLine { bank: 9, bit: 0 }), "nine banks");
    assert_eq!(
        t.t.raise_at(8, 16),
        Err(NoSuchLine { bank: 8, bit: 16 }),
        "sixteen bits"
    );
}

/// Banks 8 and 9: masked at reset; the pair (set ORs, clear clears and is audited, the set half reads the mask, the
/// clear half its complement); a source at (bank, bit) pending in `CTSIIIDR8`/`9` and on nIRQ once unmasked, not on
/// nFIQ; `CTSIIIDR9` write-1-to-clear with its acknowledgement, `CTSIIIDR8` read-only; the poll of ids untouched.
#[test]
fn tiku_banks_8_and_9() {
    let mut f = fix("tiku-banks");
    assert_eq!(tiku::BANKS, 9);
    for b in 7..9u32 {
        assert_eq!(f.rd16(tiku::imsr(b)), 0xFFFF, "bank {} masked at reset", b + 1);
        assert_eq!(f.rd16(tiku::imcr(b)), 0x0000);
        assert_eq!(f.t.mask_word(b as usize), 0xFFFF);
    }
    f.wr16(tiku::imcr(7), 0x0081);
    f.wr16(tiku::imcr(8), 0x8000);
    assert_eq!((f.rd16(tiku::imsr(7)), f.rd16(tiku::imcr(7))), (0xFF7E, 0x0081));
    assert_eq!(f.t.part.ever_mask_cleared, [0x0081, 0x8000]);
    f.wr16(tiku::imsr(7), 0x0001);
    assert_eq!(f.rd16(tiku::imsr(7)), 0xFF7F);

    assert!(!f.t.irq_active());
    f.t.raise_at(7, 1).unwrap();
    assert_eq!(f.rd16(tiku::IIDR8), 0x0002);
    assert!(!f.t.irq_active(), "a masked bit");
    f.t.raise_at(7, 7).unwrap();
    assert!(f.t.irq_active(), "bank 8 bit 7 unmasked");
    assert!(!f.t.ctsi.fiq_active());
    assert_eq!(f.t.ctsi.poll_irq(), ctsi::IRQ_NONE, "banks 8 and 9 have no ids");
    f.wr16(tiku::IIDR8, 0x0080);
    assert_eq!(f.rd16(tiku::IIDR8), 0x0082, "CTSIIIDR8 is read-only");
    f.t.lower_at(7, 7);
    f.t.lower_at(7, 1);
    assert_eq!(f.rd16(tiku::IIDR8), 0);
    assert!(!f.t.irq_active());

    f.t.raise_at(8, 15).unwrap();
    assert!(f.t.irq_active());
    f.wr16(ctsi::IMMR, 0x0010);
    assert!(!f.t.irq_active(), "the IRQ depth holds bank 9 too");
    f.wr16(ctsi::IMMR, 0x0008);
    f.ports.hooks.clear();
    f.wr16(tiku::IIDR9, 0x8000);
    assert_eq!(f.rd16(tiku::IIDR9), 0);
    assert_eq!(f.ports.hooks, [Hook::Ack { group: 8, bits: 0x8000 }]);
    assert_eq!(f.t.part.n_acks, 1);
    assert_eq!(f.t.part.ever_raised, [0x0082, 0x8000]);
    assert_eq!(f.t.ctsi.n_raise, 3);
    assert_eq!(f.t.ctsi.n_lower, 2);
    assert_eq!(f.t.raise_at(9, 0), Err(NoSuchLine { bank: 9, bit: 0 }));
    assert_eq!(f.t.raise_at(8, 16), Err(NoSuchLine { bank: 8, bit: 16 }));
    // the seven banks by (bank, bit) as by id: HW_UEMInt, group 2 bit 15
    f.wr16(ctsi::imcr(2), 0x8000);
    f.t.raise_at(2, 15).unwrap();
    assert_eq!(f.t.ctsi.poll_irq(), 0x400);
    assert_eq!(f.t.pending_word(2), f.rd16(ctsi::iidr_off(2)));
}

/// The seven shared banks carry TIKU's sources on every bit (`tiku::IRQ_BITS_TIKU`). The A-DSP's two mail lines on
/// bank 4 (`0x41B`, bit 10; `0x419`, bit 12), past the UPP's nine sources there, assert nIRQ on TIKU once unmasked,
/// while the held UPP block's own reading does not; so do bank 6's bit 1 and bank 7's bits 14 and 15. The IRQ depth
/// holds them; the FIQ banks carry none.
#[test]
fn tiku_banks_3_to_7_every_bit_a_source() {
    let mut f = fix("tiku-irq-bits");
    assert_eq!(tiku::IRQ_BITS_TIKU, [0, 0, 0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF]);
    // the A-DSP's "there is mail" and "took mail", CTSIIIDR4 bits 10 and 12
    f.wr16(ctsi::imcr(3), 0x1400);
    for bit in [10u32, 12] {
        assert!(!f.t.irq_active());
        f.t.raise_at(3, bit).unwrap();
        assert!(f.t.irq_active(), "bank 4 bit {bit} unmasked asserts nIRQ on TIKU");
        assert!(
            !f.t.ctsi.irq_active(),
            "the UPP's block reads only its own nine sources there"
        );
        f.wr16(ctsi::IMMR, 0x0010);
        assert!(!f.t.irq_active(), "the IRQ depth holds bank 4 bit {bit}");
        f.wr16(ctsi::IMMR, 0x0008);
        assert!(f.t.irq_active());
        f.t.lower_at(3, bit);
    }
    // masked, nothing
    f.wr16(ctsi::imsr(3), 0x1400);
    f.t.raise_at(3, 10).unwrap();
    assert!(!f.t.irq_active(), "a masked bit");
    f.t.lower_at(3, 10);
    // bank 6 bit 1 and bank 7 bits 14 and 15: past the UPP's sources too
    for (bank, bit) in [(5u32, 1u32), (6, 14), (6, 15)] {
        f.wr16(ctsi::imcr(bank), 1 << bit);
        f.t.raise_at(bank, bit).unwrap();
        assert!(f.t.irq_active(), "bank {} bit {bit}", bank + 1);
        assert!(!f.t.ctsi.irq_active());
        f.t.lower_at(bank, bit);
        assert!(!f.t.irq_active());
    }
    // the FIQ banks: nIRQ never
    f.wr16(ctsi::imcr(0), 0x0001);
    f.t.raise_at(0, 0).unwrap();
    assert!(!f.t.irq_active());
    assert!(f.t.ctsi.fiq_active());
}

/// The two DSPs' nine mask pairs: all masked at reset; each pair's set ORs and reads the mask, its clear clears and
/// reads the complement; the C-DSP's and the A-DSP's are apart; none reaches a DSP (`dsp_requests` all zero).
#[test]
fn tiku_dsp_masks() {
    let mut f = fix("tiku-dsp-masks");
    for b in 0..9u32 {
        let (c, a) = (tiku::cdsp_imsr(b), tiku::adsp_imsr(b));
        assert_eq!((f.rd16(c), f.rd16(a)), (0xFFFF, 0xFFFF), "bank {}", b + 1);
        f.wr16(c + 2, 1 << b);
        f.wr16(a + 2, 0x8000 >> b);
        assert_eq!((f.rd16(c), f.rd16(c + 2)), (!(1u16 << b), 1 << b));
        assert_eq!((f.rd16(a), f.rd16(a + 2)), (!(0x8000u16 >> b), 0x8000 >> b));
        f.wr16(c, 1 << b);
        assert_eq!(f.rd16(c), 0xFFFF);
    }
    assert_eq!(f.t.part.cdsp_mask, [0xFFFF; 9]);
    assert_eq!(f.t.part.adsp_mask[0], 0x7FFF);
    f.t.raise_at(7, 0).unwrap();
    assert_eq!(f.t.ctsi.dsp_requests(), [0; 7], "no DSP half: nothing reaches a DSP");
}

/// The C-DSP's write to a pending register clears every bit it names, and so does the A-DSP's: a source only the MCU
/// has unmasked, one all three have, one nobody has. The half a TIKU node attaches for the timing engine holds neither
/// DSP's masks, so the UPP's rule for the MCU's own sources (`ctsi_lle.rs`) doesn't act, before a reset and after one.
#[test]
fn tiku_a_dsp_s_write_clears_what_it_names() {
    /// The node's master table (`ngfxe_node_tiku::masters`).
    const CDSP: MasterId = MasterId(2);
    const ADSP: MasterId = MasterId(3);
    /// The sources raised, by bit: the MCU's alone, all three's, nobody's.
    const MCU_ALONE: u16 = 0x0002;
    const SHARED: u16 = 0x0040;
    const NOBODY_S: u16 = 0x0100;
    let mut f = fix("tiku-dsp-acks");
    f.t.ctsi.attach_timing_half(CDSP);
    for round in 0..2 {
        for dsp in [CDSP, ADSP] {
            for b in [1u32, 2, 4, 5, 6] {
                f.wr16(tiku::imcr(b), MCU_ALONE | SHARED);
                f.wr16_by(CDSP, tiku::cdsp_imsr(b) + 2, SHARED);
                f.wr16_by(ADSP, tiku::adsp_imsr(b) + 2, SHARED);
                for bit in [1, 6, 8] {
                    f.t.raise_at(b, bit).unwrap();
                }
                let iidr = tiku::iidr_off(b);
                // bank 3 reads with its four level-high software interrupts, which no write clears
                let level = if b == 2 { ctsi::SWINT_MASK } else { 0 };
                assert_eq!(f.rd16(iidr), MCU_ALONE | SHARED | NOBODY_S | level);
                f.ports.hooks.clear();
                f.wr16_by(dsp, iidr, MCU_ALONE);
                assert_eq!(f.rd16(iidr), SHARED | NOBODY_S | level, "bank {} by {dsp:?}", b + 1);
                f.wr16_by(dsp, iidr, 0xFFFF);
                assert_eq!(f.rd16(iidr), level, "bank {} whole by {dsp:?}", b + 1);
                assert_eq!(
                    f.ports.hooks,
                    [MCU_ALONE, 0xFFFF].map(|bits| Hook::Ack { group: b, bits }),
                    "the peers are told of every bit"
                );
            }
        }
        assert!(!f.t.ctsi.dsp_half().unwrap().holds_masks, "round {round}");
        f.reset();
    }
}

/// The stores: each at the UPP block map's reset value for its name (0 for TIKU's own rows and `+0x0F0`), keeping what
/// is written until the block's reset. A peek of any of TIKU's rows equals its read.
#[test]
fn tiku_stores_and_their_reset() {
    let mut f = fix("tiku-stores");
    // CTSIDSPDMAIRSR1, CTSISCSBFTCR, CTSIDSPCCSR1, CTSITTR as the block map's; TIKU's +0x0F0 and its own rows 0
    for (off, v) in [
        (0x03C, 0x8000),
        (0x048, 0xFFFF),
        (0x04A, 0x0001),
        (0x0B2, 0xFFFF),
        (0x0F0, 0),
        (0x188, 0),
    ] {
        assert_eq!(f.rd16(off), v, "+0x{off:03X} at reset");
    }
    f.wr16(0x188, 0xBEEF);
    f.wr16(0x03C, 0x0001);
    assert_eq!((f.rd16(0x188), f.rd16(0x03C)), (0xBEEF, 0x0001));
    assert_eq!(f.t.part.n_store_writes, 2);
    for &(off, name, _) in &TOOL_ROWS {
        if matches!(ctsi::REGS.slot(off), Some(Slot::Reg(_))) {
            continue;
        }
        assert_eq!(f.peek(off), u32::from(f.rd16(off)), "+0x{off:03X} {name}'s peek");
    }
    f.reset();
    assert_eq!((f.rd16(0x188), f.rd16(0x03C)), (0, 0x8000), "the reset");
    assert_eq!(f.t.part.n_store_writes, 0);
}

/// The 6230's start (05.50, from reset to its MMU on): the sleep state cleared through the other window, the nine MCU
/// banks masked, the masters' commands 1 then 4 twice, the sleep-state word read and set. Every access is answered, the
/// nine banks end masked and both nesting depths 0.
#[test]
fn tiku_the_6230s_early_sequence() {
    let mut f = fix("tiku-early");
    f.ctx.fx.set_fault_policy(FaultPolicy::Abort);
    f.wr16(0x0004, 0x0080);
    for b in 0..9 {
        f.wr16(tiku::imsr(b), 0xFFFF);
    }
    for v in [0x0001, 0x0004] {
        f.wr16(ctsi::IMMR, v);
        f.wr16(ctsi::FMMR, v);
    }
    assert_eq!(f.rd16(0x0002), 0);
    f.wr16(0x0002, 0x0040);
    assert_eq!(f.rd16(0x0002), 0x0040);
    assert!(f.ctx.fx.take_abort().is_none());
    let c = *f.ctx.fx.counters();
    assert_eq!((c.n_unknown_reads, c.n_unknown_writes, c.n_reserved_access), (0, 0, 0));
    assert!((0..9).all(|b| f.t.mask_word(b) == 0xFFFF));
    assert_eq!((f.t.ctsi.immcvr, f.t.ctsi.fmmcvr), (0, 0));
}

/// TIKU's part is its own section: `upp.ctsi` saves the same bytes on the UPP's block and on TIKU's driven alike, and
/// `ctsi.tiku` round-trips (466 bytes, as the crate's README gives).
#[test]
fn tiku_part_is_its_own_section() {
    let mut upp = Fix::new("upp-section");
    let mut tk = fix("tiku-section");
    upp.wr16(ctsi::imcr(2), 0x0480);
    upp.wr16(ctsi::MTPLR, ctsi::PRESCALER_9F);
    upp.raise(0x405);
    upp.ctx.now = 12_345;
    upp.tick();
    tk.wr16(ctsi::imcr(2), 0x0480);
    tk.wr16(ctsi::MTPLR, ctsi::PRESCALER_9F);
    tk.raise(0x405);
    tk.ctx.now = 12_345;
    tk.tick();
    tk.wr16(tiku::imcr(8), 0x0003);
    tk.wr16(tiku::adsp_imsr(4) + 2, 0x0100);
    tk.wr16(0x0188, 0x1234);
    tk.t.raise_at(7, 3).unwrap();
    tk.t.lower_at(7, 3);
    // the raise and lower by bank count in the held block's counters: the same on the UPP's
    upp.ctsi.n_raise += 1;
    upp.ctsi.n_lower += 1;
    let a = save(ctsi::SECTION.name, &mut upp.ctsi).unwrap();
    let b = save(ctsi::SECTION.name, &mut tk.t.ctsi).unwrap();
    assert_eq!(a, b, "upp.ctsi does not see TIKU's part");
    let t = &mut tk.t.part;
    let bytes = save(tiku::SECTION.name, t).unwrap();
    assert_eq!(bytes.len(), 466, "the section's size (the crate's README)");
    let mut back = TikuPart::new();
    load(tiku::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(&back, &*t);
    assert_eq!(back.store[0x188 >> 1], 0x1234);
    assert_eq!(back.mask[1], 0xFFFC);
    assert_eq!(back.ever_raised[0], 0x0008);
}

/// The block as a node builds it holds no DSP half and answers TIKU's table.
#[test]
fn tiku_holds_no_dsp_half() {
    let mut f = fix("tiku-lle");
    assert!(f.t.ctsi.dsp_half().is_none());
    f.wr16(tiku::imsr(8), 0x0001);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 0, "TIKU's table");
}
