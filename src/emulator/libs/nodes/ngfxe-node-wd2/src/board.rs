// SPDX-License-Identifier: MPL-2.0

//! What the assembly reads of a WD2 board without building its node ([`board_facts`]).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_desc::soc::wd2::Wd2Point;
use ngfxe_desc::{Attach, Fact, FactValue, Fitment, MemPackage, Part, PartRef, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;

/// One NOR die as its flash bank decodes it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct NorBank {
    /// The part's position (`D460`), where known.
    pub refdes: Option<&'static str>,
    /// Where the die decodes on the MCU's bus.
    pub base: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// The SDRAM's window on the MCU's bus.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RamWindow {
    /// Where it decodes.
    pub base: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// What the assembly asks of a board without building its node.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct BoardFacts {
    /// The board's id.
    pub board_id: &'static str,
    /// The NOR dies, one per flash bank point, in base order. The boot slot ([`crate::NOR_SLOT`]) holds them end to
    /// end in this order.
    pub banks: Vec<NorBank>,
    /// Where the first bank decodes: the die the reset vector is read from.
    pub flash_base: u32,
    /// The SDRAM.
    pub sdram: RamWindow,
    /// The IrDA transceiver's part name, where the board fits one (`crate::infrared`).
    pub ir: Option<&'static str>,
}

impl BoardFacts {
    /// The boot slot's size: every bank's bytes.
    #[must_use]
    pub fn nor_bytes(&self) -> usize {
        self.banks.iter().map(|b| b.bytes as usize).sum()
    }

    /// Where the bus address `addr` lies in the boot slot: its bank's place there plus its offset in the bank; `None`
    /// off every bank.
    #[must_use]
    pub fn slot_offset(&self, addr: u32) -> Option<usize> {
        let mut at = 0usize;
        for b in &self.banks {
            if addr >= b.base && u64::from(addr) < u64::from(b.base) + u64::from(b.bytes) {
                return Some(at + (addr - b.base) as usize);
            }
            at += b.bytes as usize;
        }
        None
    }
}

fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// A fact the machine needs, or a refusal with its reason ([`Fact::require`]).
fn need<T: FactValue>(f: &Fact<T>, what: &'static str) -> Result<T, NodeRefusal> {
    f.require(what).map_err(|m| err(m.to_string()))
}

/// The memory package fitted at a part's position; `where_` names the point for a refusal.
pub(crate) fn package(p: &Part, where_: &str) -> Result<&'static MemPackage, NodeRefusal> {
    let fitted = match p.fit {
        Fitment::NotFitted => None,
        fit => Some(fit.default_part().ok_or_else(|| {
            err(format!(
                "{where_}: the fitment's default names none of its alternatives"
            ))
        })?),
    };
    match fitted {
        Some(PartRef::Mem(pkg)) => Ok(pkg),
        Some(_) => Err(err(format!("{where_}: the part there is no memory package"))),
        None => Err(err(format!("{where_}: nothing is fitted there"))),
    }
}

/// The board facts of the resolved node `n`: each NOR die at its flash bank with its size, the SDRAM's window, and the
/// IrDA transceiver.
///
/// # Errors
///
/// [`NodeRefusal`]: a part at another line's point, a base or size the descriptors do not know, a bank without a NOR
/// die, two banks that overlap, no bank, no SDRAM or two, an IrDA transceiver the node can't wire.
pub fn board_facts(n: &ResolvedNode) -> Result<BoardFacts, NodeRefusal> {
    let mut banks: Vec<NorBank> = Vec::new();
    let mut sdram: Option<RamWindow> = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Wd2(point) = a else {
                return Err(err(format!(
                    "{}: it attaches at another SoC line's point, and the WD2 node reads WD2's",
                    part.refdes.value().unwrap_or("a part")
                )));
            };
            match point {
                Wd2Point::FlashBank { base } => {
                    let base = need(base, "a flash bank's base")?;
                    let at = format!("the flash bank at 0x{base:08X}");
                    let die = package(part, &at)?
                        .nor
                        .ok_or_else(|| err(format!("{at}: the package there carries no NOR die")))?;
                    let bytes = need(&die.geometry.total_bytes, "a NOR die's size")?;
                    banks.push(NorBank {
                        refdes: part.refdes.value(),
                        base,
                        bytes,
                    });
                }
                Wd2Point::Sdram { base } => {
                    if sdram.is_some() {
                        return Err(err(
                            "two parts attach at the SDRAM's point, and the WD2 node models one",
                        ));
                    }
                    let base = need(base, "the SDRAM's base")?;
                    let ram = package(part, "the SDRAM's point")?
                        .ram
                        .ok_or_else(|| err("the SDRAM's point: the package there carries no RAM die"))?;
                    let bytes = need(&ram.bytes, "the SDRAM's size")?;
                    sdram = Some(RamWindow { base, bytes });
                }
                // the card's socket: its medium comes with the card
                Wd2Point::Mmc => {}
                // the display port's panel, the RF die's bus, the CBUS master's other targets and the parts on pins:
                // read when the machine is built; the camera port's module, which the node does not model yet
                Wd2Point::Dif { .. }
                | Wd2Point::MmcLp3928 { .. }
                | Wd2Point::RfBus { .. }
                | Wd2Point::Cbus { .. }
                | Wd2Point::CbusBluetooth { .. }
                | Wd2Point::FlashUsb { .. }
                | Wd2Point::Pins { .. }
                | Wd2Point::Ccp { .. } => {}
            }
        }
    }
    banks.sort_by_key(|b| b.base);
    for w in banks.windows(2) {
        if u64::from(w[0].base) + u64::from(w[0].bytes) > u64::from(w[1].base) {
            return Err(err(format!(
                "the flash banks at 0x{:08X} and 0x{:08X} overlap",
                w[0].base, w[1].base
            )));
        }
    }
    let flash_base = banks
        .first()
        .map(|b| b.base)
        .ok_or_else(|| err("no NOR die attaches at a flash bank"))?;
    let sdram = sdram.ok_or_else(|| err("no SDRAM attaches at the SDRAM's point"))?;
    Ok(BoardFacts {
        board_id: n.board.id,
        banks,
        flash_base,
        sdram,
        ir: crate::infrared::fitted(n)?.map(|(part, _)| part.name),
    })
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use ngfxe_desc::{Board, ClockGraph, Ev, Keypad, Node};
    use ngfxe_parts::{nor, ram, wd2};

    use super::*;

    /// A board of `parts` on one WD2 node, as the products crates build one (the catalogue's alone may read those).
    fn board(parts: &'static [&'static Part]) -> ResolvedNode {
        let node: &'static Node = Box::leak(Box::new(Node {
            id: crate::NODE,
            silicon: &wd2::UPP_WD2_V3_2E,
            companions: &[],
            parts,
            links: &[],
            lights: &[],
        }));
        static CLOCKS: ClockGraph = ClockGraph {
            master_hz: Fact::Unknown("a test's board"),
            clocks: &[],
        };
        let board: &'static Board = Box::leak(Box::new(Board {
            id: "a-test-board",
            title: "a test's board",
            hwid: Fact::Unknown("a test's board"),
            nodes: Box::leak(Box::new([node])),
            links: &[],
            clocks: &CLOCKS,
            bands: Fact::Unknown("a test's board"),
            step_node: node,
            ui_node: node,
            keys: &Keypad::NONE,
            battery: None,
            draw_ma: Fact::Unknown("a test's board"),
            legality: &[],
            bulletins: &[],
            connectors: &[],
            poses: &[],
        }));
        ResolvedNode::of(board, crate::NODE).expect("its node")
    }

    /// A part at `points`.
    fn part(refdes: &'static str, fit: PartRef, points: &'static [Attach]) -> &'static Part {
        Box::leak(Box::new(Part {
            refdes: Fact::c(refdes, "ngfxe:a test's part"),
            fit: Fitment::One(fit),
            attach: points,
            ev: Ev::c("ngfxe:a test's part"),
        }))
    }

    /// A flash bank point at `base`.
    const fn bank(base: u32) -> Attach {
        Attach::Wd2(Wd2Point::FlashBank {
            base: Fact::c(base, "ngfxe:a test's bank"),
        })
    }

    /// The first WD2 board's memories, listed out of their banks' order: the stack's two dies, the C: die, the SDRAM.
    fn the_first_board_s_memories() -> &'static [&'static Part] {
        static STACK: [Attach; 2] = [bank(0x0200_0000), bank(0)];
        static C_DRIVE: [Attach; 1] = [bank(0x0400_0000)];
        static SDRAM: [Attach; 1] = [Attach::Wd2(Wd2Point::Sdram {
            base: Fact::c(0x0A00_0000, "ngfxe:a test's point"),
        })];
        Box::leak(Box::new([
            part("D462", PartRef::Mem(&nor::NOR_4347113), &C_DRIVE),
            part("D460", PartRef::Mem(&nor::NOR_4347173), &STACK),
            part("D461", PartRef::Mem(&ram::SDRAM_4347179), &SDRAM),
        ]))
    }

    /// The banks in base order whatever the parts' order, the stack's two dies each a bank; the boot slot is 40 MiB, a
    /// bus address finds its place in it, and the SDRAM's window is 16 MiB at `0x0A000000`.
    #[test]
    fn the_banks_lie_in_base_order_and_the_slot_holds_them_end_to_end() {
        const MIB: u32 = 1 << 20;
        let f = board_facts(&board(the_first_board_s_memories())).expect("its facts");
        let banks: Vec<(Option<&str>, u32, u32)> = f.banks.iter().map(|b| (b.refdes, b.base, b.bytes)).collect();
        assert_eq!(
            banks,
            [
                (Some("D460"), 0, 16 * MIB),
                (Some("D460"), 0x0200_0000, 16 * MIB),
                (Some("D462"), 0x0400_0000, 8 * MIB),
            ]
        );
        assert_eq!((f.flash_base, f.nor_bytes()), (0, 40 << 20));
        assert_eq!(
            f.sdram,
            RamWindow {
                base: 0x0A00_0000,
                bytes: 16 * MIB
            }
        );
        assert_eq!(f.slot_offset(0x0000_A000), Some(0xA000));
        assert_eq!(f.slot_offset(0x0200_0010), Some((16 << 20) + 0x10));
        assert_eq!(f.slot_offset(0x047F_FFFF), Some((40 << 20) - 1));
        assert_eq!(f.slot_offset(0x0100_0000), None, "between the dies");
        assert_eq!(f.slot_offset(0x0480_0000), None, "past the last");
    }

    /// On a board with flash on CS3, its NOR takes the entire chip select. The USB row belongs to boards without it.
    #[test]
    fn four_nor_dies_replace_the_chip_on_the_last_select() {
        use crate::answer::{Answer, answer};
        const MIB: u32 = 1 << 20;
        static SDRAM: [Attach; 1] = [Attach::Wd2(Wd2Point::Sdram {
            base: Fact::c(0x0A00_0000, "ngfxe:a test's point"),
        })];
        let flash = PartRef::Mem(&nor::NOR_4347287);
        let flash_at = |name, base| part(name, flash, Box::leak(Box::new([bank(base)])));
        let parts = Box::leak(Box::new([
            flash_at("D314", 0),
            flash_at("D315", 0x0400_0000),
            flash_at("D316", 0x0200_0000),
            flash_at("D317", 0x0600_0000),
            part("D312", PartRef::Mem(&ram::SDRAM_4347201), &SDRAM),
        ]));
        let four = board_facts(&board(parts)).expect("four selects");
        let three = board_facts(&board(the_first_board_s_memories())).expect("three selects");
        assert_eq!(four.nor_bytes(), 32 << 20);
        for (i, name) in ["D314", "D316", "D315", "D317"].iter().enumerate() {
            let base = i as u32 * 32 * MIB;
            let row = crate::map::blocks_for(&four)
                .find(|b| b.span().is_some_and(|s| s.base == base))
                .expect("chip select");
            assert_eq!(answer(&row), Answer::Board);
            assert_eq!(row.span().unwrap().size, 8 * MIB);
            assert_eq!(four.banks[i].refdes, Some(*name));
            assert_eq!(four.slot_offset(base), Some(i << 23));
            assert_eq!(four.slot_offset(base + 8 * MIB), None);
        }
        let cs3 = crate::map::blocks_for(&three).find(|b| b.name == "USB").unwrap();
        assert_eq!(answer(&cs3), Answer::Usb);
        assert_eq!(three.slot_offset(0x0600_0000), None);
    }

    /// The current gauge where the board fits one at its CBUS point: ZOCUS at the point's device, its identity register
    /// reading the board's value, its interrupt wired where the point names a GPIO line with interrupt sources; none
    /// where no part attaches there; refused in words where the identity is unknown, the interrupt's pin has no
    /// sources, the part is no gauge, or two parts share the point.
    #[test]
    fn the_current_gauge_is_the_board_s() {
        use ngfxe_desc::soc::wd2::Wd2Pin;
        use ngfxe_parts::power;
        const fn gauge_at(id: Fact<u16>, interrupt: Option<Fact<Wd2Pin>>) -> Attach {
            Attach::Wd2(Wd2Point::Cbus {
                device: Fact::c(4, "ngfxe:a test's point"),
                id,
                interrupt,
            })
        }
        const ID: Fact<u16> = Fact::s(0x0400, "ngfxe:a test's point");
        const fn pin(p: Wd2Pin) -> Option<Fact<Wd2Pin>> {
            Some(Fact::d(p, "ngfxe:a test's pin"))
        }
        static AT_4: [Attach; 1] = [gauge_at(ID, None)];
        static AT_4_UNKNOWN: [Attach; 1] = [gauge_at(Fact::Unknown("a test's point"), None)];
        static WIRED: [Attach; 1] = [gauge_at(ID, pin(Wd2Pin::gpio(8)))];
        static ON_GENIO: [Attach; 1] = [gauge_at(ID, pin(Wd2Pin::genio(8)))];
        static PAST_THE_SOURCES: [Attach; 1] = [gauge_at(ID, pin(Wd2Pin::gpio(22)))];
        let zocus = PartRef::CurrentGauge(&power::ZOCUS_C_4341705);
        let fitted: &'static [&'static Part] = Box::leak(Box::new([part("N130", zocus, &AT_4)]));
        let (z, irq) = crate::builder::zocus(&board(fitted)).expect("read").expect("a gauge");
        assert_eq!((z.device(), z.id(), z.wired(), irq), (4, 0x0400, false, None));
        let wired: &'static [&'static Part] = Box::leak(Box::new([part("N130", zocus, &WIRED)]));
        let (z, irq) = crate::builder::zocus(&board(wired)).expect("read").expect("a gauge");
        assert_eq!((z.wired(), irq.map(|g| g.line)), (true, Some(8)));
        assert!(
            crate::builder::zocus(&board(the_first_board_s_memories()))
                .expect("read")
                .is_none()
        );
        let why = |parts: &'static [&'static Part]| crate::builder::zocus(&board(parts)).expect_err("refused").0;
        let unknown: &'static [&'static Part] = Box::leak(Box::new([part("N130", zocus, &AT_4_UNKNOWN)]));
        assert!(
            why(unknown).contains("what the current gauge's identity reads on the board"),
            "{}",
            why(unknown)
        );
        for at in [&ON_GENIO, &PAST_THE_SOURCES] {
            let parts: &'static [&'static Part] = Box::leak(Box::new([part("N130", zocus, at)]));
            assert_eq!(
                why(parts),
                "the current gauge's interrupt is on a pin without interrupt sources on the node"
            );
        }
        let not_a_gauge: &'static [&'static Part] =
            Box::leak(Box::new([part("N130", PartRef::Mem(&nor::NOR_4347113), &AT_4)]));
        assert_eq!(why(not_a_gauge), "the part on the CBUS is not a current gauge");
        let two: &'static [&'static Part] =
            Box::leak(Box::new([part("N130", zocus, &AT_4), part("N131", zocus, &AT_4)]));
        assert_eq!(
            why(two),
            "two parts attach at the CBUS's target point, and the WD2 node models one"
        );
    }

    /// The Bluetooth module on the CBUS: none on pins alone or not fitted; a device no other part has, a pin with a GenIO
    /// interrupt line, a module with a model here, and one of them.
    #[test]
    fn a_fitted_module_takes_a_free_cbus_device_and_an_interrupt_pin() {
        use ngfxe_desc::soc::wd2::Wd2Pin;
        use ngfxe_part_power::{Zocus, ZocusConfig};
        use ngfxe_parts::wireless;
        use ngfxe_pmic_uem::{Backend, Uem};
        let uem = Uem::new(Backend::Uemek, crate::TIME_BASE.step_hz()).unwrap();
        let gauge = Zocus::build(&ZocusConfig {
            device: 4,
            id: 0x0400,
            interrupt: false,
        });
        let select =
            |parts: &'static [&'static Part]| crate::builder::bluetooth_place(&board(parts), &uem, Some(&gauge));
        let bt = PartRef::Bluetooth(&wireless::LRB5_0700101);
        let at = |device, interrupt| Box::leak(Box::new([Attach::Wd2(Wd2Point::CbusBluetooth { device, interrupt })]));
        let d = |d| Fact::d(d, "ngfxe:a test's device");
        let pin = |p| Fact::c(p, "ngfxe:a test's interrupt");
        let module = |n| part("N430", bt, at(d(n), pin(Wd2Pin::genio(22))));
        let one = |p| select(Box::leak(Box::new([p])));
        assert_eq!(select(&[]).unwrap(), None);
        assert_eq!(one(part("N430", bt, &[])).unwrap(), None);
        let empty = Box::leak(Box::new(Part {
            fit: Fitment::NotFitted,
            ..*module(6)
        }));
        assert_eq!(one(empty).unwrap(), None);
        assert_eq!(one(module(6)).unwrap(), Some((6, 22)));
        for n in [1, 2, 4, 8] {
            assert!(one(module(n)).is_err());
        }
        let genio = pin(Wd2Pin::genio(22));
        for bad in [pin(Wd2Pin::gpio(22)), pin(Wd2Pin::genio(34)), Fact::Unknown("test")] {
            assert!(one(part("N430", bt, at(d(6), bad))).is_err());
        }
        assert!(one(part("N430", bt, at(Fact::Unknown("test"), genio))).is_err());
        assert!(one(part("D314", PartRef::Mem(&nor::NOR_4347287), module(6).attach)).is_err());
        let other = PartRef::Bluetooth(&wireless::BC213143A_4370975);
        assert!(one(part("N430", other, module(6).attach)).is_err());
        assert!(select(Box::leak(Box::new([module(5), module(6)]))).is_err());
    }

    /// Only a fitted interface with two different GenIO pins selects separate MMC enables.
    #[test]
    fn the_mmc_interface_names_two_pins() {
        use ngfxe_desc::soc::wd2::Wd2Pin;
        use ngfxe_parts::power;
        let at = |en1, en2| Box::leak(Box::new([Attach::Wd2(Wd2Point::MmcLp3928 { en1, en2 })]));
        let pin = |p| Fact::c(p, "ngfxe:a test's enable");
        let chip = PartRef::MmcInterface(&power::LP3928_4341761);
        let en1 = pin(Wd2Pin::genio(0));
        let en2 = pin(Wd2Pin::genio(1));
        let slot = |parts| crate::builder::card_interface(&board(parts));
        let one = |fit, e2| slot(Box::leak(Box::new([part("N470", fit, at(en1, e2))])));
        assert_eq!(slot(&[]).unwrap(), None);
        assert_eq!(one(chip, en2).unwrap(), Some(crate::card::Lp3928 { en1: 0, en2: 1 }));
        for bad in [en1, pin(Wd2Pin::gpio(1)), pin(Wd2Pin::genio(48)), Fact::Unknown("test")] {
            assert!(one(chip, bad).is_err());
        }
        assert!(one(PartRef::Mem(&nor::NOR_4347287), en2).is_err());
        let fitted = part("N470", chip, at(en1, en2));
        assert!(slot(Box::leak(Box::new([fitted, fitted]))).is_err());
    }

    /// The display port's panel is the module the board fits there, by its display model, its glass the controller's
    /// cells the part's record names; refused in words where none attaches, two do, the part is no display module, or
    /// the glass shows a part of the cells alone.
    #[test]
    fn the_panel_is_the_board_s() {
        use crate::panel::PanelOnDif;
        use ngfxe_desc::LcdView;
        use ngfxe_desc::soc::wd2::Wd2Pin;
        use ngfxe_parts::panels;
        const fn dif(rows: u16) -> Attach {
            Attach::Wd2(Wd2Point::Dif {
                view: Fact::c(
                    LcdView {
                        org_row: 0,
                        org_col: 0,
                        rows,
                        cols: 176,
                    },
                    "ngfxe:a test's view",
                ),
                reset: Fact::c(Wd2Pin::genio(4), "ngfxe:a test's pin"),
            })
        }
        static WHOLE: [Attach; 1] = [dif(208)];
        static TOP: [Attach; 1] = [dif(200)];
        let module = PartRef::Panel(&panels::TFT_4850831);
        let fitted: &'static [&'static Part] = Box::leak(Box::new([part("I005", module, &WHOLE)]));
        let p = PanelOnDif::new(&board(fitted)).expect("the panel");
        assert_eq!(
            (p.lcd.panel().name, p.lcd.panel().cols, p.lcd.panel().rows),
            ("4850831", 176, 208)
        );
        let ram = panels::TFT_4850831.ram.value().expect("the module's cells");
        assert_eq!((ram.w, ram.h), (p.lcd.panel().cols, p.lcd.panel().rows));
        let why = |parts: &'static [&'static Part]| PanelOnDif::new(&board(parts)).expect_err("refused").0;
        assert_eq!(
            why(the_first_board_s_memories()),
            "the display port: no display module attaches there"
        );
        let two: &'static [&'static Part] =
            Box::leak(Box::new([part("I005", module, &WHOLE), part("I006", module, &WHOLE)]));
        assert_eq!(
            why(two),
            "the display port: two parts attach there, and the WD2 node models one"
        );
        let memory: &'static [&'static Part] =
            Box::leak(Box::new([part("I005", PartRef::Mem(&nor::NOR_4347113), &WHOLE)]));
        assert_eq!(why(memory), "the display port: the part there is no display module");
        let top: &'static [&'static Part] = Box::leak(Box::new([part("I005", module, &TOP)]));
        assert!(why(top).contains("its RAM whole, 176 x 208"), "{}", why(top));
    }

    /// A board the node cannot read is refused in words: no SDRAM, no bank, two banks that overlap, another line's
    /// point.
    #[test]
    fn a_board_it_cannot_read_is_refused_in_words() {
        let why = |parts: &'static [&'static Part]| board_facts(&board(parts)).expect_err("refused").0;
        static AT_0: [Attach; 1] = [bank(0)];
        static AT_1M: [Attach; 1] = [bank(0x0010_0000)];
        let lone: &'static [&'static Part] =
            Box::leak(Box::new([part("D460", PartRef::Mem(&nor::NOR_4347173), &AT_0)]));
        assert_eq!(why(lone), "no SDRAM attaches at the SDRAM's point");
        assert_eq!(why(&[]), "no NOR die attaches at a flash bank");
        let overlap: &'static [&'static Part] = Box::leak(Box::new([
            part("D460", PartRef::Mem(&nor::NOR_4347173), &AT_0),
            part("D462", PartRef::Mem(&nor::NOR_4347113), &AT_1M),
        ]));
        assert_eq!(why(overlap), "the flash banks at 0x00000000 and 0x00100000 overlap");
        static UPP: [Attach; 1] = [Attach::Upp(ngfxe_desc::soc::upp::UppPoint::FlashCs0)];
        let other: &'static [&'static Part] = Box::leak(Box::new([part("D1", PartRef::Mem(&nor::NOR_4347173), &UPP)]));
        assert_eq!(
            why(other),
            "D1: it attaches at another SoC line's point, and the WD2 node reads WD2's"
        );
        // a RAM package at a flash bank
        static RAM_AT_BANK: [Attach; 1] = [bank(0)];
        let not_nor: &'static [&'static Part] = Box::leak(Box::new([part(
            "D461",
            PartRef::Mem(&ram::SDRAM_4347179),
            &RAM_AT_BANK,
        )]));
        assert_eq!(
            why(not_nor),
            "the flash bank at 0x00000000: the package there carries no NOR die"
        );
    }
}
