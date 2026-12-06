// SPDX-License-Identifier: MPL-2.0

//! LLE mode's RHEA bus: the DSP's I/O view at `o = 2p`, its latch, the interrupt routes to the Lead3, and HLE mode
//! untouched.

mod support;

use ngfxe_catalogue::{FirmwareIdentity, resolve};
use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, Lead3, Mode, Step, int_line};
use ngfxe_desc::RheaMap;
use ngfxe_emu_bus::{DevId, View, kind, words};
use ngfxe_emu_core::{Diag, IrqInputs, Node, Origin, StepNode, Time, ViewId};
use ngfxe_ip_upp::ctsi::{self, dsp};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::{By, Fab};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::rhea::{self, DSP_ROUTES, RheaBus, dsp_lines, with_io_bus};
use ngfxe_node_upp::wiring;
use support::{carry, facts, node_from, step};

const RHEA: u32 = 0x0600_0000;
const IO: ViewId = ViewId(2);

/// Checks `o = 2p` over one block: each offset `o` of `block`, from the MCU's view at `base + o` and from the DSP's I/O
/// view at port `(base − mcu_base + o) / 2`, must land in the same device at the same offset. Returns the number of
/// offsets checked, or the first break.
fn check_o_eq_2p(
    mcu: &View,
    io: &View,
    mcu_base: u32,
    block: &str,
    offsets: impl IntoIterator<Item = u32>,
) -> Result<usize, String> {
    let at = |v: &View, a: u32| v.region_at(a).and_then(|i| v.region(i)).copied();
    let mr = mcu
        .region_named(block)
        .and_then(|i| mcu.region(i))
        .copied()
        .ok_or_else(|| format!("no block '{block}' in the MCU's view"))?;
    let mut n = 0;
    for o in offsets {
        let a = mr.base.wrapping_add(o);
        let p = words::word_of(a.wrapping_sub(mcu_base));
        let (Some(m), Some(d)) = (at(mcu, a), at(io, words::byte_of(p))) else {
            return Err(format!(
                "{block}+0x{o:03X}: port 0x{p:04X} or MCU 0x{a:08X} decodes nothing"
            ));
        };
        if m.dev != d.dev || a - m.base != words::byte_of(p) - d.base || a - m.base != o {
            return Err(format!(
                "{block}+0x{o:03X}: the MCU reaches {:?}+0x{:03X}, the DSP (port 0x{p:04X}) {:?}+0x{:03X}",
                m.dev,
                a - m.base,
                d.dev,
                words::byte_of(p) - d.base
            ));
        }
        n += 1;
    }
    Ok(n)
}

/// The CTSI's LLE-mode register offsets.
fn ctsi_lle_offsets() -> impl Iterator<Item = u32> {
    dsp::ROWS.iter().map(|r| u32::from(r.off))
}

/// The requests no route carries: a source the DSP unmasked whose vector is not known.
fn unrouted(requests: &[u16; ctsi::GROUPS]) -> [u16; ctsi::GROUPS] {
    let mut out = *requests;
    for r in &DSP_ROUTES {
        if let Some(q) = out.get_mut(usize::from(r.group)) {
            *q &= !r.bits;
        }
    }
    out
}

/// The die's RHEA facts (`Lead3MegacellFacts::rhea`).
fn rhea_map(board: &str) -> RheaMap {
    let r = resolve(&FirmwareIdentity::default(), Some(board)).expect("a registered board");
    r.silicon.dsps[0]
        .lead3_megacell()
        .and_then(|m| m.rhea.value())
        .expect("the RHEA facts")
}

/// A node on `board` (default options, a blank die) with LLE mode's RHEA bus attached, and the bus's I/O view.
fn lle(board: &str) -> (UppNode, View) {
    let mut n = node_from(&facts(board), &UppOptions::default(), 0x0100_0100);
    let io = n.attach_rhea(&rhea_map(board), IO, &[]).expect("the RHEA bus attaches");
    (n, io)
}

fn dsp_rd(f: &mut Fab, io: &mut View, port: u32) -> u16 {
    let ac = rhea::dsp_ac(f, 0x0084_B7C0);
    with_io_bus(f, io, |b| b.read_word(&ac, port))
}

fn dsp_wr(f: &mut Fab, io: &mut View, port: u32, v: u16) {
    let ac = rhea::dsp_ac(f, 0x0084_B7C0);
    with_io_bus(f, io, |b| b.write_word(&ac, port, v));
}

fn lines(n: &mut UppNode) -> Vec<String> {
    let mut out = Vec::new();
    n.fab_mut().ctx_mut().drain_diags(|d| {
        if let Diag::Line { text, .. } = d.diag {
            out.push(text);
        }
    });
    out
}

/// On both products' dies, each of the 21 blocks in the MCU's RHEA window sits in the DSP's I/O view at byte `o` = port
/// `o/2`, with the same device, size and widths; latched gaps make every port decode.
#[test]
fn the_io_view_places_every_block_at_o_eq_2p() {
    for board in ["rh20-0901", "rm37"] {
        let (n, io) = lle(board);
        let mcu = n.fab().view();
        let mut blocks = 0;
        for r in mcu
            .regions()
            .iter()
            .filter(|r| r.base >= RHEA && r.base < RHEA + 0x2_0000)
        {
            let d = io.region(io.region_named(r.name).expect(r.name)).unwrap();
            assert_eq!(
                (d.base, d.size, d.dev, d.widths, d.kind),
                (r.base - RHEA, r.size, r.dev, r.widths, kind::MMIO),
                "{board}: {}",
                r.name
            );
            blocks += 1;
        }
        assert_eq!(blocks, 21, "{board}");
        assert!(io.region_named("BRAIN").is_none(), "BRAIN lies past the 16-bit space");
        assert_eq!(io.space(), ngfxe_emu_core::AddrSpace::Io);
        for p in 0..=0xFFFFu32 {
            assert!(
                io.region_at(words::byte_of(p)).is_some(),
                "{board}: port {p:#06x} decodes nothing"
            );
        }
        assert!(io.regions().len() <= io.geometry().regions());
        // every view the node builds: big-endian, with the default decode geometry
        assert_eq!(
            ngfxe_node_upp::fabric::VIEW_GEOMETRY,
            ngfxe_emu_bus::DecodeGeometry::DEFAULT
        );
        for v in [mcu, &io] {
            assert_eq!(
                (v.geometry(), v.order()),
                (ngfxe_node_upp::fabric::VIEW_GEOMETRY, ngfxe_emu_bus::Order::Be32)
            );
        }
        assert_eq!(
            check_o_eq_2p(mcu, &io, RHEA, "CTSI", ctsi_lle_offsets()),
            Ok(114),
            "{board}: the CTSI's LLE table"
        );
        let bus = n.rhea().unwrap();
        assert_eq!(
            (bus.port_of(0x0601_0000), bus.mcu_of(0x8025)),
            (Some(0x8000), Some(0x0601_004A))
        );
        assert_eq!(bus.port_of(0x0610_0000), None);
    }
}

/// `check_o_eq_2p` names an offset the two views place apart.
#[test]
fn check_o_eq_2p_names_a_misplaced_offset() {
    let (n, io) = lle("rh20-0901");
    let mcu = n.fab().view();
    // DSPMIF (0x0600B000) against the view shifted by one port: the MCU's +0 and the DSP's +2 are not one register
    let err = check_o_eq_2p(mcu, &io, RHEA - 2, "DSPMIF", [0u32]).unwrap_err();
    assert!(err.contains("DSPMIF+0x000"), "{err}");
    assert!(check_o_eq_2p(mcu, &io, RHEA, "NOTABLOCK", [0u32]).is_err());
}

/// Both masters reach one register: the DSP reads the MCU's bits of the two-sided clock control at port `0x8025`, the
/// MCU reads the RET the DSP wrote, and DSPMIF's R2 (in HLE mode's table) is one register from both sides.
#[test]
fn both_masters_reach_one_register_in_the_node() {
    let (mut n, mut io) = lle("rh20-0901");
    let f = n.fab_mut();
    f.write(By::Runner(0), 2, 0x0601_004A, u32::from(dsp::DSPCC1_MCU_BITS));
    assert_eq!(dsp_rd(f, &mut io, 0x8025), 0x0019, "the reset word and the MCU's bits");
    dsp_wr(f, &mut io, 0x8020, 0x0ABC);
    dsp_wr(f, &mut io, 0x8021, 0x0003);
    assert_eq!(
        (
            f.read(By::Runner(0), 2, 0x0601_0040),
            f.read(By::Runner(0), 2, 0x0601_0042)
        ),
        (0x0ABC, 3)
    );
    assert_eq!(f.devs().ctsi().n_ret_dsp_writes, 2);
    f.write(By::Runner(0), 2, 0x0600_B004, 0x50FC);
    assert_eq!(dsp_rd(f, &mut io, 0x5802), 0x50FC, "DSPMIF's R2 through the dual view");
    let h = f.devs().ctsi().dsp_half().unwrap();
    assert_eq!((h.n_dsp_reads, h.n_dsp_writes, h.cc1_by), (1, 2, [0x0018, 0]));
    assert!(f.ctx().fx.touched(), "a DSP device access ends the quiet window");
}

/// The ports the bare boot reads first are served through the dual view by the MCU's devices: DSPMIF's `DSP_UPPIdR`
/// (5800h) returns the die's id and `DSP_DMIfCtrlR2` (5802h) what the MCU wrote before starting the DSP; TESTIF's
/// `TIFPFMSR1/2` (7800h/7801h), MFI's `MFIPCSR` (8482h) and the `0x06010700` block's +0x004 (8382h) read as the MCU
/// reads them; the megacell's 1802h and 1804h are latched.
#[test]
fn the_ports_the_bare_boot_reads_first_are_served() {
    let bf = facts("rh20-0901");
    let (mut n, mut io) = lle("rh20-0901");
    let f = n.fab_mut();
    f.write(By::Runner(0), 2, 0x0600_B004, 0x50FC);
    for (port, mcu) in [
        (0x5800, 0x0600_B000),
        (0x5802, 0x0600_B004),
        (0x7800, 0x0600_F000),
        (0x7801, 0x0600_F002),
        (0x8382, 0x0601_0704),
        (0x8482, 0x0601_0904),
    ] {
        let m = f.read(By::Runner(0), 2, mcu);
        assert_eq!(
            u32::from(dsp_rd(f, &mut io, port)),
            m,
            "port {port:#06x} and MCU {mcu:#010x}: one register"
        );
    }
    assert_eq!(dsp_rd(f, &mut io, 0x5800), bf.asic_id, "the UPP's id");
    assert_eq!(dsp_rd(f, &mut io, 0x5802), 0x50FC);
    assert_eq!((dsp_rd(f, &mut io, 0x1802), dsp_rd(f, &mut io, 0x1804)), (0, 0));
    assert_eq!(n.rhea().unwrap().latch.cells.len(), 2, "the megacell's two, latched");
}

/// A port no model declares is logged and latched: it keeps what the DSP writes (0 if never written), its first access
/// is announced once, its section round-trips, and a UPP reset clears the values but keeps the counts.
#[test]
fn an_undeclared_port_logs_and_latches() {
    let (mut n, mut io) = lle("rh20-0901");
    let f = n.fab_mut();
    dsp_wr(f, &mut io, 0x0801, 0x1234);
    dsp_wr(f, &mut io, 0x1801, 0x00A5);
    dsp_wr(f, &mut io, 0x0801, 0x4321);
    assert_eq!(dsp_rd(f, &mut io, 0x0801), 0x4321);
    assert_eq!(dsp_rd(f, &mut io, 0x1801), 0x00A5);
    assert_eq!(dsp_rd(f, &mut io, 0x3802), 0, "never written");
    assert_eq!(dsp_rd(f, &mut io, 0x87E7), 0, "between MFI and CDMA");
    let text = lines(&mut n);
    assert_eq!(text.len(), 4, "{text:?}");
    assert!(
        text[0].starts_with("RHEA     port 0x0801 (MCU 0x06001002) written by cdsp at pc=0x0084B7C0"),
        "{}",
        text[0]
    );
    let bus = n.rhea().unwrap();
    let c = bus.latch.cells[&0x0801];
    assert_eq!((c.value, c.reads, c.writes, c.first_write), (0x4321, 1, 2, true));
    let mut report = String::new();
    n.write_chipset_report(&mut report).unwrap();
    assert!(
        report.contains("rhea: 4 port(s) no model declares, 4 read(s) 3 write(s) latched"),
        "{report}"
    );
    assert!(report.contains("ctsi.dsp: masks"), "{report}");
    // the section, carried into a twin
    let (mut twin, _) = lle("rh20-0901");
    carry(&mut n, &mut twin);
    assert_eq!(twin.rhea().unwrap().latch, n.rhea().unwrap().latch);
    let mut latch = n.rhea().unwrap().latch.clone();
    assert_eq!(
        ngfxe_emu_state::save(rhea::SECTION.name, &mut latch).unwrap().len(),
        4 + 4 * 18,
        "a count, 18 bytes a port"
    );
    assert_eq!(twin.fab().devs().ctsi().dsp_half(), n.fab().devs().ctsi().dsp_half());
    // a UPP software reset
    n.fab_mut().write(By::Cpu(0x0134_AE04), 2, 0x0601_0000, 8);
    assert!(n.sw_reset().is_some());
    let c = n.rhea().unwrap().latch.cells[&0x0801];
    assert_eq!((c.value, c.writes), (0, 2));
}

/// The routes are disjoint, each to a maskable vector with a core line, and each route bit asserts exactly its vector's
/// line. Through the CTSI's masks a source the DSP unmasked reaches its vector and not the MCU; one only the MCU
/// unmasked reaches the MCU alone.
#[test]
fn the_routes_carry_each_source_to_its_vector() {
    for (i, r) in DSP_ROUTES.iter().enumerate() {
        assert!(
            (2..=23).contains(&r.vector) && int_line(r.vector).is_some(),
            "v{}",
            r.vector
        );
        assert_eq!(
            int_line(r.vector),
            IrqInputs::line(r.vector),
            "the core's map: line n is vector n"
        );
        for o in &DSP_ROUTES[i + 1..] {
            assert!(
                r.group != o.group || r.bits & o.bits == 0,
                "v{} and v{} share a bit",
                r.vector,
                o.vector
            );
        }
        for bit in (0..16).filter(|b| r.bits & (1 << b) != 0) {
            let mut q = [0u16; ctsi::GROUPS];
            q[usize::from(r.group)] = 1 << bit;
            assert_eq!(
                dsp_lines(&q, int_line),
                int_line(r.vector).unwrap(),
                "group {} bit {bit}",
                r.group
            );
            assert_eq!(unrouted(&q), [0; ctsi::GROUPS]);
        }
    }
    assert_eq!(
        unrouted(&[0, 0, 0, 0, 0x000C, 0, 0x0800]),
        [0, 0, 0, 0, 0x000C, 0, 0x0800]
    );
    // through the node's CTSI: every source the tables know on a routed bit
    let (mut n, mut io) = lle("rh20-0901");
    let f = n.fab_mut();
    for id in (0..0x18u32).chain(ctsi::IRQ_ID_OFFSET..ctsi::IRQ_AMOUNT) {
        let Some((g, b)) = ctsi::src_lookup(id) else { continue };
        let Some(r) = DSP_ROUTES
            .iter()
            .find(|r| u32::from(r.group) == g && r.bits & (1 << b) != 0)
        else {
            continue;
        };
        f.devs_mut().ctsi_mut().raise_source(id).unwrap();
        assert_eq!(
            dsp_lines(&f.devs().ctsi().dsp_requests(), int_line),
            IrqInputs::NONE,
            "{id:#x}: masked for the DSP"
        );
        dsp_wr(f, &mut io, 0x8000 + dsp::dsp_imcr(g) / 2, 1 << b);
        assert_eq!(
            dsp_lines(&f.devs().ctsi().dsp_requests(), int_line),
            int_line(r.vector).unwrap(),
            "{id:#x}"
        );
        assert!(
            !f.devs().ctsi().irq_active() && !f.devs().ctsi().fiq_active(),
            "{id:#x}: the MCU's masks are its own"
        );
        dsp_wr(f, &mut io, 0x8000 + dsp::dsp_imsr(g) / 2, 1 << b);
        dsp_wr(f, &mut io, 0x8000 + ctsi::iidr_off(g) / 2, 1 << b);
    }
    // the MCU's own: 0x405 unmasked by the MCU alone
    f.devs_mut().ctsi_mut().raise_source(0x405).unwrap();
    f.write(By::Runner(0), 2, 0x0601_0000 + ctsi::imcr(2), 0x0400);
    assert!(f.devs().ctsi().irq_active());
    assert_eq!(dsp_lines(&f.devs().ctsi().dsp_requests(), int_line), IrqInputs::NONE);
}

// --- a bare Lead3 on the RHEA bus -------------------------------------------------------------------------------

/// The Lead3's bus: RAM for program and data, the node's RHEA bus for I/O, and interrupt lines from the node's routing
/// of the CTSI's DSP-side requests.
struct DspOnRhea<'a> {
    ram: BareBus,
    fab: &'a mut Fab,
    io: &'a mut View,
}

impl C55xBus for DspOnRhea<'_> {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.ram.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.ram.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.ram.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        let ac = rhea::dsp_ac(self.fab, at.pc);
        Ok(with_io_bus(self.fab, self.io, |b| b.read_word(&ac, u32::from(port))))
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        let ac = rhea::dsp_ac(self.fab, at.pc);
        with_io_bus(self.fab, self.io, |b| b.write_word(&ac, u32::from(port), value));
        Ok(())
    }
    fn irq_inputs(&mut self) -> Option<IrqInputs> {
        Some(dsp_lines(&self.fab.devs().ctsi().dsp_requests(), int_line))
    }
}

impl ngfxe_emu_core::StepCrossing for DspOnRhea<'_> {}

/// One instruction, built with the encoder (no firmware byte).
fn ins(out: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)], ext: Option<u32>) {
    out.extend_from_slice(
        encode_bits(bits, fields, false, ext, &[])
            .unwrap_or_else(|e| panic!("{bits}: {e:?}"))
            .bytes(),
    );
}

const MOV_K16_SMEM: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
const MOV_SMEM_DST: &str = "1010DDDD MMMMMMMM";
const NOP: &str = "0010000E";
const RETI: &str = "0100100E xxxxx101";
/// `port(#k16)`: the absolute I/O operand.
const PORT16: u32 = 0x51;
const T0: u32 = 4;
const CODE: u32 = 0x1000;
const VEC_PAGE: u16 = 0x0100;
const HANDLER14: u32 = 0x01_1380;

/// A DSP interrupt reaches a bare Lead3 on the node's RHEA bus through the routing: the program unmasks the pending
/// `HW_M2DSMInt` (IIDR5 bit 0) at `CTSIDSPIMCR5` (port `8032h`), the core takes vector 14 at the next boundary, and the
/// handler's acknowledge at IIDR5 (port `8082h`) drops the line.
#[test]
fn a_dsp_interrupt_reaches_the_core_through_the_routing() {
    let (mut n, mut io) = lle("rh20-0901");
    let mut ram = BareBus::new();
    ram.map_ram("ram", 0, 0x2_0000);
    let mut code = Vec::new();
    ins(&mut code, MOV_K16_SMEM, &[(b'M', PORT16), (b'K', 1)], Some(0x8032));
    for _ in 0..8 {
        ins(&mut code, NOP, &[], None);
    }
    ram.load(CODE, &code);
    let mut handler = Vec::new();
    ins(&mut handler, MOV_SMEM_DST, &[(b'M', PORT16), (b'D', T0)], Some(0x8082));
    ins(&mut handler, MOV_K16_SMEM, &[(b'M', PORT16), (b'K', 1)], Some(0x8082));
    ins(&mut handler, RETI, &[], None);
    ram.load(HANDLER14, &handler);
    // vector 14's record at IVPD's page: byte 0, the handler's address, four NOPs (the core's tests' layout)
    let rec = (u32::from(VEC_PAGE) << 8) | (14 << 3);
    ram.load(
        rec,
        &[
            0x6A,
            (HANDLER14 >> 16) as u8,
            (HANDLER14 >> 8) as u8,
            HANDLER14 as u8,
            0x20,
            0x20,
            0x20,
            0x20,
        ],
    );

    let fab = n.fab_mut();
    fab.devs_mut()
        .ctsi_mut()
        .raise_source(u32::from(wiring::MDI_SM.m2d.0))
        .unwrap(); // the source pending first: the DSP's masks hold it
    let mut bus = DspOnRhea { ram, fab, io: &mut io };
    let mut c: Lead3<DspOnRhea<'_>> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    {
        let r = c.regs_mut();
        (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
        (r.ivpd, r.ivph) = (VEC_PAGE, VEC_PAGE);
        r.ier = [1 << 14, 0];
    }
    let _ = c.set_mode(Mode::Intm, false);
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!(bus.fab.devs().ctsi().dsp_requests()[4], 0x0001, "the DSP's own unmask");
    assert_eq!(
        c.regs().pc,
        CODE + 6,
        "no interrupt yet: the line was low at that boundary"
    );
    // the next boundary takes vector 14 and runs the handler's first instruction: T0 = IIDR5
    assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    assert_eq!(c.regs().t[0], 0x0001, "the handler read IIDR5 through port 8082h");
    assert!(
        c.regs().pc > HANDLER14 && c.regs().pc < HANDLER14 + 0x10,
        "in vector 14's handler"
    );
    assert_eq!(c.step(&mut bus), Step::Ran); // the acknowledge
    assert_eq!(
        bus.fab.devs().ctsi().pending[4] & 1,
        0,
        "acknowledged: one latch, both sides"
    );
    assert_eq!(
        dsp_lines(&bus.fab.devs().ctsi().dsp_requests(), int_line),
        IrqInputs::NONE
    );
    assert_eq!(c.step(&mut bus), Step::Ran); // RETI
    assert_eq!(c.regs().pc, CODE + 6, "back where it was taken");
    for _ in 0..4 {
        assert_eq!(c.step(&mut bus), Step::Ran);
    }
    assert!(c.regs().pc >= CODE + 6 && c.regs().pc < CODE + 6 + 8, "no re-entry");
    assert!(!bus.fab.devs().ctsi().irq_active(), "the MCU's line never rose");
    let h = bus.fab.devs().ctsi().dsp_half().unwrap();
    assert_eq!((h.n_dsp_reads, h.n_dsp_writes, h.ever_unmasked[4]), (1, 2, 0x0001));
}

/// Unmasking the wrong group (`CTSIDSPIMCR4`, port `8030h`) leaves `HW_M2DSMInt` masked for the DSP; the core runs on
/// without entering vector 14.
#[test]
fn a_source_the_dsp_left_masked_does_not_reach_the_core() {
    let (mut n, mut io) = lle("rh20-0901");
    let mut ram = BareBus::new();
    ram.map_ram("ram", 0, 0x2_0000);
    let mut code = Vec::new();
    ins(&mut code, MOV_K16_SMEM, &[(b'M', PORT16), (b'K', 1)], Some(0x8030));
    for _ in 0..8 {
        ins(&mut code, NOP, &[], None);
    }
    ram.load(CODE, &code);
    let fab = n.fab_mut();
    fab.devs_mut()
        .ctsi_mut()
        .raise_source(u32::from(wiring::MDI_SM.m2d.0))
        .unwrap();
    let mut bus = DspOnRhea { ram, fab, io: &mut io };
    let mut c: Lead3<DspOnRhea<'_>> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    {
        let r = c.regs_mut();
        (r.sp, r.ssp, r.sp_init, r.ssp_init) = (0x3000, 0x3800, true, true);
        (r.ivpd, r.ivph) = (VEC_PAGE, VEC_PAGE);
        r.ier = [1 << 14, 0];
    }
    let _ = c.set_mode(Mode::Intm, false);
    for _ in 0..6 {
        assert_eq!(c.step(&mut bus), Step::Ran, "{:?}", c.stopped());
    }
    assert_eq!(c.regs().pc, CODE + 6 + 5, "straight on: no vector taken");
    assert_eq!(
        bus.fab.devs().ctsi().dsp_requests(),
        [0; ctsi::GROUPS],
        "the source still masked on the DSP's side"
    );
    assert_eq!(
        bus.fab.devs().ctsi().dsp_half().unwrap().ever_unmasked[3],
        0x0001,
        "group 4 (IIDR4) unmasked instead"
    );
}

// --- HLE mode untouched --------------------------------------------------------------------------------------------

fn names(n: &UppNode) -> Vec<(String, u32)> {
    n.sections().iter().map(|d| (d.name.to_string(), d.version)).collect()
}

/// HLE mode has no DSP half, no RHEA bus, no CTSI LLE registers and no LLE report lines. Attaching LLE mode's bus adds
/// exactly `upp.ctsi.dsp` (after `upp.ctsi`) and `upp.rhea` (after `upp.scratch`) and declares the registers.
#[test]
fn hle_mode_is_untouched() {
    let bf = facts("rh20-0901");
    let mut hle = node_from(&bf, &UppOptions::default(), 0x0100_0100);
    let (mut lle, _) = lle("rh20-0901");
    assert!(hle.rhea().is_none() && hle.fab().devs().ctsi().dsp_half().is_none());
    let (h, l) = (names(&hle), names(&lle));
    assert!(!h.iter().any(|s| s.0 == "upp.ctsi.dsp" || s.0 == "upp.rhea"));
    let at = |v: &[(String, u32)], s: &str| v.iter().position(|x| x.0 == s).unwrap();
    let mut want = h.clone();
    want.insert(
        at(&h, "upp.ctsi") + 1,
        (String::from("upp.ctsi.dsp"), dsp::SECTION.version),
    );
    want.insert(
        at(&want, "upp.scratch") + 1,
        (String::from("upp.rhea"), rhea::SECTION.version),
    );
    assert_eq!(l, want, "LLE mode's two sections and nothing else");
    // the MCU's +0x4A: forgotten in HLE mode, kept in LLE mode
    for (n, kept) in [(&mut hle, false), (&mut lle, true)] {
        let f = n.fab_mut();
        let unknown = f.ctx_mut().fx.counters_mut().n_unknown_writes;
        f.write(By::Runner(0), 2, 0x0601_004A, 0x0008);
        assert_eq!(f.read(By::Runner(0), 2, 0x0601_004A) == 0x0009, kept);
        assert_eq!(
            f.ctx_mut().fx.counters_mut().n_unknown_writes - unknown,
            u64::from(!kept)
        );
    }
    let mut report = String::new();
    hle.write_chipset_report(&mut report).unwrap();
    assert!(
        !report.contains("ctsi.dsp") && !report.contains("rhea:"),
        "HLE mode's report is the recorded one"
    );
}

/// The RHEA bus adds nothing timed: an HLE node and an attached one, stepped alike, are due at the same times and run
/// the same device phases.
#[test]
fn the_rhea_bus_adds_no_due_time() {
    let bf = facts("rh20-0901");
    let mut hle = node_from(&bf, &UppOptions::default(), 0x0100_0100);
    let (mut lle, _) = lle("rh20-0901");
    for k in 1..=300u64 {
        for n in [&mut hle, &mut lle] {
            step(n);
            n.device_phase(Time(k * 90));
        }
        assert_eq!(hle.next_due(), lle.next_due(), "step {k}");
    }
    assert_eq!(hle.device_phases(), lle.device_phases());
    assert_eq!(hle.clock(), lle.clock());
    assert_eq!(hle.agents(), lle.agents(), "agent 1 as it was: the bus runs no agent");
}

/// A DSP-only block (a megacell page) splits its gap; one over another block is refused.
#[test]
fn a_dsp_only_block_splits_its_gap() {
    let n = node_from(&facts("rh20-0901"), &UppOptions::default(), 0x0100_0100);
    let mut bus = RheaBus::of(n.fab().view(), &rhea_map("rh20-0901")).unwrap();
    let before = bus.gaps.len();
    bus.add_block("page-0800", 0x0800, 0x20, DevId(0x0200)).unwrap();
    assert_eq!(bus.gaps.len(), before + 1);
    assert!(bus.add_block("over-ctsi", 0x8010, 2, DevId(0x0201)).is_err());
    let io = bus.io_view(IO, n.fab().stores()).unwrap();
    let r = io.region(io.region_at(words::byte_of(0x0801)).unwrap()).unwrap();
    assert_eq!((r.name, r.dev), ("page-0800", Some(DevId(0x0200))));
    assert!(
        RheaBus::of(
            n.fab().view(),
            &RheaMap {
                scale: 4,
                ..rhea_map("rh20-0901")
            }
        )
        .is_err()
    );
}
