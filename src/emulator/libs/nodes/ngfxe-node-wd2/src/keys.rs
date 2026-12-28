// SPDX-License-Identifier: MPL-2.0

//! The board's keys on the node: each key's wire resolved once from the board (`KeyLine`) and driven on a press
//! (`Wd2Node::key_input`), as the 7610's keyboard driver scans them \[C:fw: `ekeyb.dll` on 4.0421.4: its line map
//! `0x5036867C`, its set-up `0x50368CA0`, its scan `0x50367C80` and its reads `0x50368AD8`\].
//!
//! | Wire | What the node moves |
//! |---|---|
//! | `KeyWire::Matrix { col, row }` | the UIF's keypad matrix, as on the UPP: port 0's lines the columns, which the scan drives, port 1's the rows, which it senses; six rows here (`Uif::set_kbd_rows`) |
//! | `KeyWire::PinMatrix { bank, line, row }` | a matrix position whose column is a PDA GPIO line the scan drives: the key joins the line to the row both ways (`join`) |
//! | `KeyWire::Pin { bank: 0, line }` | a PDA GPIO line the key grounds, low pressed and high released through the board's pull-up |
//! | `KeyWire::Pin { bank: 1, line }` | a GenIO input on the PUP, also low pressed. The firmware routes its edges through the CTSI |
//! | `KeyWire::Pmic(Pwronx)` | the power chip's power key |
//! | `KeyWire::Pmic` of the others | the power chip's inputs for the charger, a headset and its button, and the SIM card (`crate::plugs`) |
//! | `KeyWire::UsbCable` | the cable's voltage at the USB controller (`crate::usb`), a plug as well |
//!
//! The driver's scan \[C:fw\]: at rest it drives every column low (port 0's lines 0–4 and its sixth column, GPIO 18, as
//! outputs) and senses the rows (port 1's lines 0–5, inputs with the UIF's pull-ups), so a press pulls its row low
//! and the UIF's edge latch raises the keypad's interrupt, the CTSI's `0x40D`; it then turns each sensed row into an
//! output driven low and reads the columns, port 0's through the UIF and the sixth through the GPIO's `DATAIN`. The
//! five-way key's lines, GPIO 3 to 7, are read through `DATAIN` too, low pressed, each with its interrupt source
//! `IrqGPIO<n>Low`.
//!
//! The other wiring \[C:fw: 5.53.0's `ekeyb.dll` at `0x50366CEC`, 3.42.1's at `0x503649EC`\] reads column six
//! through PDA GPIO 19 and its rocker through GenIO. The fourth direction has two wires. Its level is on GenIO 10
//! and the driver binds the low interrupt on GPIO 23 for the same mask bit \[C:fw: 3.42.1 at `0x50364484` and
//! `0x50364918`\]. The wiring of the two pads together is inferred \[D\].
//!
//! The board's pull-ups \[C:fw: doc:rh51/Schematics 5.0 sheet A-7\]: 18 kΩ to the 1.8 V rail on the five-way key's
//! lines (R110 to R114) and on the sixth column (R115), so each reads high where nothing drives it low.
//!
//! The GPIO's interrupt sources of the direct keys' lines follow their levels, `IrqGPIO<n>Low` while low and
//! `IrqGPIO<n>High` while high, as every source of the interrupt controllers is a level \[C:fw: the kernel's names,
//! its IRQ name table at `0x5031AF88` placing `IrqGPIO<n>Low` at source `29 + 2n` and `IrqGPIO<n>High` at `30 + 2n`;
//! `ekeyb.dll` binds `IrqGPIO3Low` to `IrqGPIO7Low`; D: the controller's sources are levels, the kernel's dispatcher
//! acknowledging none in the GPIO\]. The GPIO's other lines raise nothing: no part on them is modelled (row
//! `ngfxe-node-wd2::gpio`).
//!
//! Every key starts released (`Wd2Node::release_keys`). The build refuses any other wire, and one past the UIF's
//! matrix or the GPIO's lines.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{KeyWire, PmicInput, ResolvedNode};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::Effects;
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::Applied;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_upp::pup::Pup;
use ngfxe_ip_upp::uif::Uif;
use ngfxe_ip_wd2::gpio::{self, Gpio};

use crate::Wd2Node;
use crate::plugs::Plug;

/// The keys' known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the PDA GPIO: only the board's key lines driven, only the direct keys' lines raising their sources
    Fidelity {
        device: "gpio",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The keypad's rows on this board: port 1's lines 0–5 \[C:fw: `ekeyb.dll`'s line map senses port 1's bits 0–5\].
pub const KBD_ROWS: usize = 6;

/// The lines whose edge latches the keypad's acknowledge clears: port 0's five columns, port 1's six rows \[D: the
/// driver never writes the ports' `ISR`; it acknowledges the CTSI's group 2 bits 2 and 3 (`0x50368D3C`), as the UPP's
/// does, and the UPP's acknowledge clears the matrix's latches \[S\]\].
pub const KBD_ACK_LINES: [u8; 2] = [0x1F, 0x3F];

/// The number of GPIO lines with both interrupt sources in the first kernel's name table
/// (`IrqGPIO21High`, source 72) \[C:fw\].
pub const GPIO_IRQ_LINES: u8 = 22;

/// Another line with a low interrupt alone in the keyboard driver. No high interrupt has been seen.
const GPIO_LOW_ONLY: u8 = 23;

/// The interrupt controllers' source of `IrqGPIO<line>Low` (`high` false) or `IrqGPIO<line>High` \[C:fw: the kernel's
/// IRQ name table at `0x5031AF88`, its vectors' handler slots falling by 8 a source from `IrqTimer0`'s `0x80000864`:
/// `IrqGPIO0Low`'s `0x8000077C` is source 29\].
#[must_use]
pub const fn gpio_source(line: u8, high: bool) -> u16 {
    29 + 2 * line as u16 + high as u16
}

/// A key's wire as the node drives it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum KeyLine {
    /// The power chip's power key.
    Power,
    /// An input of the power chip for something plugged in (`crate::plugs`).
    Plug(Plug),
    /// A position of the UIF's matrix.
    Matrix {
        /// The column: a port 0 line.
        col: u8,
        /// The row: a port 1 line.
        row: u8,
    },
    /// A matrix position whose column is a GPIO line: its index among the node's pin columns ([`PinColumns`]).
    PinColumn {
        /// Its index in [`PinColumns::keys`].
        k: u8,
    },
    /// A GPIO line the key grounds.
    Pin {
        /// The line.
        line: u8,
    },
    /// A PUP input with its edge routed by the chip's GenIO selectors.
    Genio { line: u8 },
    /// The USB cable: in while its key is held.
    UsbCable,
}

/// The keys whose column is a GPIO line: their wiring, and which are held (the `keys` section).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinColumns {
    /// Each such key: its GPIO line and its row (wiring).
    pub keys: Vec<(u8, u8)>,
    /// Bit `k`: `keys[k]` held.
    pub held: u32,
    /// Presses and releases.
    pub n_events: u64,
}

/// The `keys` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`wd2.keys`), registered only where the board has a key whose column is a GPIO line.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("keys", STATE_VERSION);

/// The section: the keys' count as a fact, the held keys, the count of presses and releases.
impl Visit for PinColumns {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("k->keys");
        v.fact(self.keys.len() as u64, "the keys whose column is a GPIO line");
        v.field("k->held");
        v.u32(&mut self.held);
        v.field("k->n_events");
        v.u64(&mut self.n_events);
        if v.loading() && v.ok() && self.held.checked_shr(self.keys.len() as u32).unwrap_or(0) != 0 {
            let why = format!("section {}: a held key past the {} keys", v.section(), self.keys.len());
            v.fail(ngfxe_emu_core::ResultCode::ErrFormat, why);
        }
    }
}

/// The board's keys on the node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BoardKeys {
    /// Each key's index in the board's set with its wire.
    pub(crate) keys: Vec<(u16, KeyLine)>,
    /// The keys whose column is a GPIO line: each one's line and row, in their [`KeyLine::PinColumn`] order.
    pub(crate) cols: Vec<(u8, u8)>,
}

/// The board's keys on `n`'s node: each key's index in the board's set with its wire, and the pin columns' wiring.
///
/// # Errors
///
/// [`NodeRefusal`]: a wire the node does not drive.
pub(crate) fn keys(n: &ResolvedNode) -> Result<BoardKeys, NodeRefusal> {
    let name = |key: usize| n.board.keys.keys.get(key).map_or("?", |k| k.name);
    let refuse = |key: usize, why: String| NodeRefusal(format!("board {}: key '{}' {why}", n.board.id, name(key)));
    let line_of = |key: usize, wire: KeyWire| -> Result<u8, NodeRefusal> {
        match wire.pin_index(gpio::LINES) {
            Some(l) if l < gpio::LINES => Ok(l as u8),
            _ => Err(refuse(
                key,
                String::from("is on a pin past the PDA GPIO's one bank of 32 lines"),
            )),
        }
    };
    let mut cols: Vec<(u8, u8)> = Vec::new();
    let mut out = Vec::new();
    for (key, wire) in n.key_wires() {
        let line = match wire {
            KeyWire::Matrix { col, row }
                if usize::from(col) < ngfxe_ip_upp::uif::KBD_COLS && usize::from(row) < KBD_ROWS =>
            {
                KeyLine::Matrix { col, row }
            }
            KeyWire::Matrix { col, row } => {
                return Err(refuse(key, format!("is at ({col}, {row}), past the UIF's matrix")));
            }
            KeyWire::PinMatrix { row, .. } if usize::from(row) >= KBD_ROWS => {
                return Err(refuse(key, format!("is on row {row}, past the UIF's matrix")));
            }
            KeyWire::PinMatrix { row, .. } => {
                let pin = line_of(key, wire)?;
                if cols.len() >= 32 {
                    return Err(refuse(key, String::from("is past the 32 keys a pin column holds")));
                }
                cols.push((pin, row));
                KeyLine::PinColumn {
                    k: (cols.len() - 1) as u8,
                }
            }
            KeyWire::Pin { bank: 1, line } if u32::from(line) < gpio::LINES => KeyLine::Genio { line },
            KeyWire::Pin { .. } => {
                let pin = line_of(key, wire)?;
                if pin >= GPIO_IRQ_LINES && pin != GPIO_LOW_ONLY {
                    return Err(refuse(
                        key,
                        format!("is on GPIO {pin}, a line without interrupt sources"),
                    ));
                }
                KeyLine::Pin { line: pin }
            }
            KeyWire::Pmic(PmicInput::Pwronx) => KeyLine::Power,
            KeyWire::Pmic(PmicInput::Charger) => KeyLine::Plug(Plug::Charger),
            KeyWire::Pmic(PmicInput::Headset) => KeyLine::Plug(Plug::Headset),
            KeyWire::Pmic(PmicInput::Hook) => KeyLine::Plug(Plug::Hook),
            KeyWire::Pmic(PmicInput::SimOut) => KeyLine::Plug(Plug::SimOut),
            KeyWire::UsbCable => KeyLine::UsbCable,
            KeyWire::Controller { number } => {
                return Err(refuse(
                    key,
                    format!(
                        "is number {number} of a keyboard with a controller of its own, which the WD2 node does not have"
                    ),
                ));
            }
            KeyWire::Line { port, bit } => {
                return Err(refuse(
                    key,
                    format!("grounds line {bit} of port {port}, which the WD2 node does not drive"),
                ));
            }
        };
        let key = u16::try_from(key).map_err(|_| refuse(key, String::from("is past the 65,536th of its set")))?;
        out.push((key, line));
    }
    Ok(BoardKeys { keys: out, cols })
}

/// Whether line `n` of the UIF's port `p` is an output driven low.
fn uif_low(uif: &Uif, p: usize, n: u8) -> bool {
    uif.port
        .get(p)
        .is_some_and(|q| (q.ddr >> n) & 1 != 0 && (q.dr >> n) & 1 == 0)
}

/// The pin columns' keys joined both ways, then the direct keys' lines' interrupt sources at their levels: a row is
/// grounded while one of its held keys has its GPIO line an output driven low; a GPIO line reads low while one of its
/// held keys has its row an output driven low, and high through the board's pull-up otherwise. Runs after every write
/// to the GPIO or the UIF, and after a press or a release, inside the access where there is one.
pub(crate) fn join(cols: &PinColumns, pins: &[u8], gpio: &mut Gpio, uif: &mut Uif, fx: &mut Effects) {
    if !cols.keys.is_empty() {
        let (mut ground, mut low) = (0u8, 0u32);
        for (k, &(line, row)) in cols.keys.iter().enumerate() {
            if (cols.held >> k) & 1 == 0 {
                continue;
            }
            if gpio.driven(u32::from(line)) == Some(false) {
                ground |= 1 << row;
            }
            if uif_low(uif, 1, row) {
                low |= 1 << line;
            }
        }
        for &(line, row) in &cols.keys {
            let grounded = uif.lines().is_some_and(|l| (l.held[1] >> row) & 1 != 0);
            if grounded != ((ground >> row) & 1 != 0) {
                uif.ground(fx, 1, u32::from(row), !grounded);
            }
            gpio.drive(u32::from(line), Some((low >> line) & 1 == 0));
        }
    }
    for &line in pins {
        let high = gpio.level(u32::from(line));
        if line == GPIO_LOW_ONLY {
            let low = crate::wiring::source(gpio_source(line, false));
            if high {
                fx.lower(low);
            } else {
                fx.raise(low);
            }
            continue;
        }
        let (on, off) = (gpio_source(line, high), gpio_source(line, !high));
        fx.raise(crate::wiring::source(on));
        fx.lower(crate::wiring::source(off));
    }
}

/// A released rocker leaves each GenIO pad high. Set the initial level without creating an interrupt.
fn release_genio(keys: &[(u16, KeyLine)], pup: &mut Pup) {
    for &(_, key) in keys {
        if let KeyLine::Genio { line } = key {
            pup.wire_lines(crate::wiring::GENIO_LINES);
            pup.set_input(u32::from(line), true, true);
        }
    }
}

impl Wd2Node {
    /// Drives key `line`, pressed when `down`.
    pub(crate) fn press(&mut self, line: KeyLine, down: bool) {
        let f = &mut *self.fab;
        match line {
            KeyLine::Power => f.d.uem.power_key(&mut f.cx, down),
            KeyLine::Plug(plug) => {
                let d = &mut *f.d;
                let mut peers = crate::battery::power_peers!(d);
                plug.set(&mut d.uem, &mut peers, &mut f.cx, down);
            }
            KeyLine::Matrix { col, row } => f.d.uif.key(&mut f.cx.fx, u32::from(col), u32::from(row), down),
            KeyLine::PinColumn { k } => {
                let c = &mut f.d.cols;
                let was = c.held;
                c.held = if down { was | 1 << k } else { was & !(1 << k) };
                if c.held != was {
                    c.n_events = c.n_events.wrapping_add(1);
                }
            }
            KeyLine::Pin { line } => f.d.gpio.drive(u32::from(line), Some(!down)),
            KeyLine::Genio { line } => f.d.pup.drive(u32::from(line), !down, &mut f.cx.fx),
            KeyLine::UsbCable => {
                let d = &mut *f.d;
                if let Some(u) = d.usb.as_deref_mut() {
                    u.cable(down, f.cx.now, &mut d.pup, &mut f.cx.fx);
                }
            }
        }
        let d = &mut *f.d;
        join(&d.cols, &d.pins, &mut d.gpio, &mut d.uif, &mut f.cx.fx);
        f.drain();
    }

    /// Releases every key: the direct keys' lines high through their pull-ups (the current gauge's interrupt line
    /// stays at its level), the pin columns joined, the UIF's held lines attached where a pin column grounds a row
    /// (section `uif.lines`).
    pub(crate) fn release_keys(&mut self) {
        let f = &mut *self.fab;
        release_genio(&self.keys, &mut f.d.pup);
        if !f.d.cols.keys.is_empty() {
            f.d.uif.attach_lines();
        }
        let gauge = f.d.gauge_irq.as_ref().map(|g| g.line);
        for i in 0..f.d.pins.len() {
            if let Some(&line) = f.d.pins.get(i)
                && Some(line) != gauge
            {
                f.d.gpio.drive(u32::from(line), Some(true));
            }
        }
        let d = &mut *f.d;
        join(&d.cols, &d.pins, &mut d.gpio, &mut d.uif, &mut f.cx.fx);
        f.drain();
    }

    /// Moves key `id` of the board's set on each of its wires here; unsupported where it has none.
    pub(crate) fn key_input(&mut self, id: u16, down: bool) -> Applied {
        let mut line = None;
        let steps = self.fab.cx.steps;
        for i in 0..self.keys.len() {
            let Some(&(k, l)) = self.keys.get(i) else { break };
            if k != id {
                continue;
            }
            self.press(l, down);
            let cols = &self.fab.d.cols.keys;
            line.get_or_insert_with(|| edge_line(l, cols, down, steps));
        }
        match line {
            Some(l) => Applied::Done { line: Some(l) },
            None => Applied::Unsupported,
        }
    }
}

/// The runner's line for a key's edge.
fn edge_line(line: KeyLine, cols: &[(u8, u8)], down: bool, steps: u64) -> String {
    let how = if down { "down" } else { "up" };
    match line {
        KeyLine::Power => format!("KEY       step {steps} power {how}"),
        KeyLine::Plug(plug) => plug.line(down, steps),
        KeyLine::Matrix { col, row } => format!("KEY       step {steps} ({col},{row}) {how}"),
        KeyLine::PinColumn { k } => match cols.get(usize::from(k)) {
            Some((pin, row)) => format!("KEY       step {steps} (GPIO{pin},{row}) {how}"),
            None => format!("KEY       step {steps} pin column {k} {how}"),
        },
        KeyLine::Pin { line } => format!("KEY       step {steps} GPIO{line} {how}"),
        KeyLine::Genio { line } => format!("KEY       step {steps} GenIO{line} {how}"),
        KeyLine::UsbCable => crate::plugs::usb_line(down, steps),
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;
    use alloc::vec;
    use alloc::vec::Vec;

    use ngfxe_desc::companion::uem::{ChargerLevels, HeadsetLevels, StatusBits, UemSetup};
    use ngfxe_desc::{
        Board, ClockGraph, Companion, CompanionSetup, Ev, Fact, Key, KeyWire, Keypad, Node, PmicInput, ResolvedNode,
    };
    use ngfxe_emu_core::{BusChange, Ctx, EffectSink, NetId};
    use ngfxe_ip_upp::uif::Uif;
    use ngfxe_ip_wd2::gpio::Gpio;
    use ngfxe_parts::{uem, wd2};

    use super::*;

    /// What a test's board leaves unread.
    const UNREAD: &str = "a test's board";

    static SETUP: UemSetup = UemSetup {
        adc: &[],
        charger: ChargerLevels {
            vchar_in: Fact::Unknown(UNREAD),
            vchar_out: Fact::Unknown(UNREAD),
            ichar_on: Fact::Unknown(UNREAD),
            ichar_off: Fact::Unknown(UNREAD),
        },
        headset: HeadsetLevels {
            detect_in: Fact::Unknown(UNREAD),
            detect_out: Fact::Unknown(UNREAD),
            hook_open: Fact::Unknown(UNREAD),
            hook_up: Fact::Unknown(UNREAD),
            hook_down: Fact::Unknown(UNREAD),
        },
        backup: Fact::s(
            StatusBits {
                set: 0x0800,
                clear: 0x0020,
            },
            "ngfxe:a test's cell",
        ),
        lights: Fact::Unknown(UNREAD),
        thermometer: None,
        buzzer: None,
        fm_input: None,
        mic_gain: None,
        earpiece_below_db: None,
        volume: &[],
        scale: None,
        radio: &[],
    };

    /// A key of a test's set on the node.
    fn key(name: &'static str, wire: KeyWire) -> Key {
        Key {
            name,
            functions: &[],
            wires: Box::leak(Box::new([(crate::NODE, wire)])),
            ev: Ev::s("a test"),
        }
    }

    /// The die and the 7610's UEME on one node, its board's keys `keys`.
    fn node(keys: Vec<Key>) -> ResolvedNode {
        let node: &'static Node = Box::leak(Box::new(Node {
            id: crate::NODE,
            silicon: &wd2::UPP_WD2_V3_2E,
            companions: Box::leak(Box::new([Companion {
                part: &uem::UEME_4376347,
                setup: CompanionSetup::Uem(&SETUP),
            }])),
            parts: &[],
            links: &[],
            lights: &[],
        }));
        static CLOCKS: ClockGraph = ClockGraph {
            master_hz: Fact::Unknown(UNREAD),
            clocks: &[],
        };
        let board: &'static Board = Box::leak(Box::new(Board {
            id: "a-test-board",
            title: "a test's board",
            hwid: Fact::Unknown(UNREAD),
            nodes: Box::leak(Box::new([node])),
            links: &[],
            clocks: &CLOCKS,
            bands: Fact::Unknown(UNREAD),
            step_node: node,
            ui_node: node,
            keys: Box::leak(Box::new(Keypad {
                keys: Box::leak(keys.into_boxed_slice()),
                ..Keypad::NONE
            })),
            battery: None,
            draw_ma: Fact::Unknown(UNREAD),
            legality: &[],
            bulletins: &[],
            connectors: &[],
            poses: &[],
        }));
        ResolvedNode::of(board, crate::NODE).expect("its node")
    }

    /// The lines a drain applies.
    #[derive(Default)]
    struct Lines(Vec<(u16, bool)>);

    impl EffectSink for Lines {
        fn raise(&mut self, net: NetId) {
            self.0.push((net.0, true));
        }
        fn lower(&mut self, net: NetId) {
            self.0.push((net.0, false));
        }
        fn bus_change(&mut self, _: BusChange) {}
    }

    /// A UIF as the node builds it: six rows, its held lines attached.
    fn uif() -> Uif {
        let mut u = Uif::new(&crate::wiring::uif(crate::TIME_BASE.step_hz())).expect("a bit period");
        u.set_kbd_rows(KBD_ROWS);
        u.attach_lines();
        u
    }

    /// Each wire becomes the node's: a matrix key, a key on a GPIO column (its line and row kept), a direct key, the
    /// power key, the power chip's four other inputs; the kernel's sources of `IrqGPIO<n>Low` and `High` are `29 + 2n`
    /// and `30 + 2n`.
    #[test]
    fn the_board_s_wires_become_the_node_s() {
        let n = node(vec![
            key("5", KeyWire::Matrix { col: 3, row: 4 }),
            key(
                "end",
                KeyWire::PinMatrix {
                    bank: 0,
                    line: 18,
                    row: 5,
                },
            ),
            key("up", KeyWire::Pin { bank: 0, line: 3 }),
            key("power", KeyWire::Pmic(PmicInput::Pwronx)),
            key("charger", KeyWire::Pmic(PmicInput::Charger)),
            key("headset", KeyWire::Pmic(PmicInput::Headset)),
            key("hook", KeyWire::Pmic(PmicInput::Hook)),
            key("simout", KeyWire::Pmic(PmicInput::SimOut)),
            key("usb", KeyWire::UsbCable),
        ]);
        let BoardKeys { keys, cols } = keys(&n).expect("the wires");
        assert_eq!(
            keys,
            [
                (0, KeyLine::Matrix { col: 3, row: 4 }),
                (1, KeyLine::PinColumn { k: 0 }),
                (2, KeyLine::Pin { line: 3 }),
                (3, KeyLine::Power),
                (4, KeyLine::Plug(Plug::Charger)),
                (5, KeyLine::Plug(Plug::Headset)),
                (6, KeyLine::Plug(Plug::Hook)),
                (7, KeyLine::Plug(Plug::SimOut)),
                (8, KeyLine::UsbCable),
            ]
        );
        assert_eq!(cols, [(18, 5)]);
        assert_eq!(
            (gpio_source(0, false), gpio_source(3, false), gpio_source(3, true)),
            (29, 35, 36)
        );
        assert_eq!(gpio_source(18, false), 65);
    }

    /// A wire the node does not drive refuses the board in words.
    #[test]
    fn a_wire_the_node_does_not_drive_is_refused() {
        let refused = |w: KeyWire| keys(&node(vec![key("k", w)])).map(|_| ()).unwrap_err().0;
        assert!(refused(KeyWire::Matrix { col: 5, row: 0 }).contains("past the UIF's matrix"));
        assert!(refused(KeyWire::Matrix { col: 0, row: 6 }).contains("past the UIF's matrix"));
        assert!(
            refused(KeyWire::PinMatrix {
                bank: 0,
                line: 18,
                row: 6
            })
            .contains("past the UIF's matrix")
        );
        assert!(
            refused(KeyWire::PinMatrix {
                bank: 1,
                line: 0,
                row: 0
            })
            .contains("one bank of 32 lines")
        );
        assert!(refused(KeyWire::Pin { bank: 0, line: 22 }).contains("without interrupt sources"));
        assert!(refused(KeyWire::Pin { bank: 0, line: 24 }).contains("without interrupt sources"));
        assert!(refused(KeyWire::Pin { bank: 1, line: 32 }).contains("one bank of 32 lines"));
        assert!(refused(KeyWire::Pin { bank: 2, line: 0 }).contains("one bank of 32 lines"));
        assert!(refused(KeyWire::Line { port: 1, bit: 5 }).contains("does not drive"));
    }

    /// A key on a GPIO column joins its line and its row both ways, as the driver's scan turns them about: at rest
    /// (the line an output driven low, the row an input) its row is grounded while it is held; in the reverse scan
    /// (the row an output driven low, the line an input) its line reads low while it is held, and high through its
    /// pull-up otherwise.
    #[test]
    fn a_key_on_a_gpio_column_joins_its_line_and_its_row() {
        let mut cols = PinColumns {
            keys: vec![(18, 4)],
            ..PinColumns::default()
        };
        let (mut gpio, mut u, mut cx) = (Gpio::new(0), uif(), Ctx::new("t"));
        // at rest: GPIO 18 an output driven low, the row an input
        gpio.dir &= !(1 << 18);
        gpio.out &= !(1 << 18);
        join(&cols, &[], &mut gpio, &mut u, &mut cx.fx);
        assert_eq!(u.lines().map(|l| l.held[1]), Some(0), "released: no row grounded");
        cols.held = 1;
        join(&cols, &[], &mut gpio, &mut u, &mut cx.fx);
        assert_eq!(u.lines().map(|l| l.held[1]), Some(1 << 4), "held: its row grounded");
        cols.held = 0;
        join(&cols, &[], &mut gpio, &mut u, &mut cx.fx);
        assert_eq!(u.lines().map(|l| l.held[1]), Some(0));
        // the reverse scan: the row an output driven low, GPIO 18 an input
        u.port[1].ddr |= 1 << 4;
        u.port[1].dr &= !(1 << 4);
        gpio.dir |= 1 << 18;
        join(&cols, &[], &mut gpio, &mut u, &mut cx.fx);
        assert!(gpio.level(18), "released: high through its pull-up");
        cols.held = 1;
        join(&cols, &[], &mut gpio, &mut u, &mut cx.fx);
        assert!(!gpio.level(18), "held: low");
        assert_eq!(
            u.lines().map(|l| l.held[1]),
            Some(0),
            "the line an input grounds no row"
        );
    }

    /// A direct key's line raises its interrupt sources at its level: `IrqGPIO3High` while released (high through its
    /// pull-up), `IrqGPIO3Low` while pressed.
    #[test]
    fn a_direct_key_s_line_raises_its_sources_at_its_level() {
        let cols = PinColumns::default();
        let (mut gpio, mut u, mut cx) = (Gpio::new(0), uif(), Ctx::new("t"));
        let src = |n: u16| crate::wiring::source(n).0;
        gpio.drive(3, Some(true));
        join(&cols, &[3], &mut gpio, &mut u, &mut cx.fx);
        let mut lines = Lines::default();
        cx.drain(&mut lines);
        assert_eq!(lines.0, [(src(36), true), (src(35), false)]);
        gpio.drive(3, Some(false));
        join(&cols, &[3], &mut gpio, &mut u, &mut cx.fx);
        let mut lines = Lines::default();
        cx.drain(&mut lines);
        assert_eq!(lines.0, [(src(35), true), (src(36), false)]);
    }

    /// One key drives both its PUP level and its low-only interrupt. A programmed selector sees the level's two
    /// edges, and the low-only source never drives its neighbour.
    #[test]
    fn a_rocker_can_drive_both_a_genio_pin_and_a_gpio_interrupt() {
        use ngfxe_ip_upp::pup::{ESR, MODE_EDGES, PISR1};
        static WIRES: [(&str, KeyWire); 2] = [
            (crate::NODE, KeyWire::Pin { bank: 1, line: 10 }),
            (crate::NODE, KeyWire::Pin { bank: 0, line: 23 }),
        ];
        let n = node(vec![Key {
            name: "down",
            functions: &[],
            wires: &WIRES,
            ev: Ev::s("a test"),
        }]);
        let k = keys(&n).unwrap();
        assert_eq!(
            k.keys,
            [(0, KeyLine::Genio { line: 10 }), (0, KeyLine::Pin { line: 23 })]
        );
        let (mut p, mut gpio, mut u, mut cx) = (Pup::new(), Gpio::new(0), uif(), Ctx::new("t"));
        release_genio(&k.keys, &mut p);
        assert_eq!(p.status(0), 1 << 10);
        // Route line 2 to GenIO 10 (slot 2) and choose both edges.
        p.reg[(PISR1 / 2) as usize] = 2 << 8;
        p.reg[(ESR / 2) as usize] = MODE_EDGES;
        assert_eq!(p.line_pin(2), Some(10));
        for down in [true, false] {
            p.drive(10, !down, &mut cx.fx);
            gpio.drive(23, Some(!down));
            join(&PinColumns::default(), &[23], &mut gpio, &mut u, &mut cx.fx);
            assert_eq!(p.level(10), !down);
            let mut lines = Lines::default();
            cx.drain(&mut lines);
            assert_eq!(lines.0, [(0x416, true), (crate::wiring::source(75).0, down)]);
        }
    }

    /// The section keeps the held keys; a held key past the keys is refused on load.
    #[test]
    fn the_section_keeps_the_held_keys() {
        let mut c = PinColumns {
            keys: vec![(18, 2), (18, 3)],
            held: 0b10,
            n_events: 3,
        };
        let bytes = ngfxe_emu_state::save(SECTION.name, &mut c).unwrap();
        let mut twin = PinColumns {
            keys: vec![(18, 2), (18, 3)],
            ..PinColumns::default()
        };
        ngfxe_emu_state::load(SECTION.name, &mut twin, &bytes).unwrap();
        assert_eq!((twin.held, twin.n_events), (0b10, 3));
        let mut bad = PinColumns {
            keys: vec![(18, 2), (18, 3)],
            held: 0b100,
            n_events: 0,
        };
        let bytes = ngfxe_emu_state::save(SECTION.name, &mut bad).unwrap();
        assert!(ngfxe_emu_state::load(SECTION.name, &mut twin, &bytes).is_err());
    }
}
