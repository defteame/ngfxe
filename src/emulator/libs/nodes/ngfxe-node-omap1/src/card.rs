// SPDX-License-Identifier: MPL-2.0

//! The memory card's slot: the line that switches a card's supply on, and what the card on the controller's bus
//! (`ngfxe_ip_omap::omap1::mmc`) answers (`ngfxe_part_mem::mmc`).
//!
//! The session lays a card in the slot [`crate::MMC_SLOT`]; it stays in for the machine's life. No line of the chip
//! tells that one is in: the 9500's driver takes the back cover's switch for it \[C:fw: its EPBUSM.DLL's slot object
//! always says "in" (`0x5003B884`)\]. In an empty slot nobody answers.

use ngfxe_card::Image;
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::Effects;
use ngfxe_ip_omap::omap1::gpio::Gpio;
use ngfxe_ip_omap::omap1::mmc::{Mmc, Op, Response};
use ngfxe_part_mem::mmc::{Answer, MmcCard};

/// The card's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a card is in from the machine's start, and its times are chosen
    Fidelity {
        device: "card",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// Master ticks a microsecond.
const US: u64 = crate::TIME_BASE.master_hz() / 1_000_000;
/// The time a card takes to find a block, as on the other nodes \[S\].
pub const ACCESS: u64 = 100 * US;
/// The time a card takes to store a block, as on the other nodes, or to erase \[S\].
pub const STORE: u64 = 250 * US;
/// The command that erases, after whose response a card is busy.
const ERASE: u8 = 38;

/// The slot on the controller's bus.
#[derive(Debug, Default)]
pub struct Slot {
    /// The GPIO line that switches the supply on, high; `None` on a board with no slot.
    pub supply: Option<u8>,
    /// The card, where the session lays one.
    pub card: Option<MmcCard>,
}

impl Slot {
    /// Lays `card` in the slot, its supply off.
    pub(crate) fn lay(&mut self, card: Image) {
        self.card = Some(MmcCard::new(card));
    }

    /// The card's supply as the line has it, then what the controller did on its bus, answered. A line nobody drives
    /// is low, by the regulator's resistor. Whether the controller did anything.
    pub(crate) fn turn(&mut self, mmc: &mut Mmc, gpio: &Gpio, fx: &mut Effects) -> bool {
        if let (Some(card), Some(line)) = (&mut self.card, self.supply) {
            card.supply(gpio.driven(u32::from(line)) == Some(true));
        }
        let mut did = false;
        while let Some(op) = mmc.take_op() {
            did = true;
            let card = self.card.as_mut();
            match op {
                Op::Command { index, argument } => {
                    let response = card.and_then(|c| c.command(index, argument)).map(|a| match a {
                        Answer::Status(word) | Answer::Conditions(word) => Response::Short(word),
                        Answer::Register(words) => Response::Long(words),
                    });
                    mmc.answer(response, if index == ERASE { STORE } else { 0 });
                }
                Op::Read => {
                    let block = card.and_then(MmcCard::read_block);
                    mmc.give(block.as_ref().map(<[u8; 512]>::as_slice), ACCESS);
                }
                Op::Write => {
                    let took = card.is_some_and(|c| c.write_block(mmc.block()));
                    mmc.stored(took.then_some(STORE), fx);
                }
            }
        }
        did
    }

    /// The report's line, where the controller sent `commands`.
    pub(crate) fn line(&self, commands: u64) -> Option<alloc::string::String> {
        (commands != 0).then(|| match &self.card {
            Some(c) => alloc::format!(
                "mmc       {commands} command(s), {} unanswered; {} block(s) read, {} written",
                c.n_unanswered,
                c.n_read,
                c.n_written
            ),
            None => alloc::format!("mmc       {commands} command(s), no card in the slot"),
        })
    }
}
