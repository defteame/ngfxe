// SPDX-License-Identifier: MPL-2.0

//! What the node reads of its board ([`board_facts`]): its own parts, and the links to the board's other node.

use alloc::format;
use alloc::string::{String, ToString};

use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::{Attach, Endpoint, Fact, LinkKind, NetRole, Part, PartRef, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_ip_omap::omap1::latches::gpio_pull;
use ngfxe_part_audio::{aic23b, lm4855};
use ngfxe_part_camera::{tcm8100, tsb_mx};
use ngfxe_part_display::LcdView;
use ngfxe_part_input::{cop8, tsc2046};
use ngfxe_part_mem::docg3::MODEL_KEY;
use ngfxe_part_wireless::{bc213143a, bluecore2, tnetw};

use crate::keys::RESET_PIN;
use crate::links::LINE_INPUTS;
use crate::screens::ScreenFacts;

/// One floor of a DiskOnChip, data bytes.
const FLOOR: u64 = 64 << 20;

/// A board's facts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BoardFacts {
    /// The board's id.
    pub board_id: &'static str,
    /// The SDRAM's size in bytes, at [`crate::SDRAM_BASE`].
    pub sdram_bytes: u32,
    /// The DiskOnChip on chip select 0; `None` when the board has none.
    pub doc: Option<DocFacts>,
    /// The I²C address of the audio codec; `None` when the board has none.
    pub codec: Option<u8>,
    /// The McBSP that sets the amplifier behind the codec, 0 to 2 for McBSP1 to 3; `None` when the board has none.
    pub amplifier: Option<u8>,
    /// The keyboard's own controller on the I²C; `None` when the board has none.
    pub keyboard: Option<KeyboardFacts>,
    /// The camera module on the camera interface; `None` when the board has none.
    pub camera: Option<CameraFacts>,
    /// The GPIO line that switches the memory card's supply on; `None` when the board has no slot.
    pub card_supply: Option<u8>,
    /// The MPUIO line of the switch at the battery's door; `None` when the board has none.
    pub door: Option<u8>,
    /// The GPIO lines a resistor pulls up, a bit each.
    pub pulled_up: u16,
    /// The display on the LCD controller; `None` when the board has none.
    pub scanned: Option<ScreenFacts>,
    /// The display on the MicroWire alone; `None` when the board has none.
    pub serial: Option<ScreenFacts>,
    /// The touch screen's controller over the scanned display; `None` when the board has none.
    pub touch: Option<TouchFacts>,
    /// The Bluetooth chip on UART1; `None` when the board has none.
    pub bluetooth: Option<BluetoothFacts>,
    /// Whether an infrared transceiver is on UART3.
    pub infrared: bool,
    /// The GPIO line on the enable input of the USB pins' supply; `None` when the board has no USB connector.
    pub usb_supply: Option<u8>,
    /// The wireless network's controller on chip select 2; `None` when the board has none.
    pub wlan: Option<WlanFacts>,
    /// The links to the board's other node, where the board has one.
    pub links: Option<LinkPins>,
}

/// The chip's pins on the links to the board's other node ([`crate::links`]). The UART's own are UART2's.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LinkPins {
    /// The GPIO pin that wakes the far end.
    pub wake_out: u8,
    /// The MPUIO pin the far end wakes the node by.
    pub wake_in: u8,
    /// The far end holds this chip's reset.
    pub purx: bool,
    /// The voice bus is on MCSI2.
    pub voice: bool,
    /// An output of the far end's is on one of the codec's line inputs.
    pub line: bool,
}

/// The controller of a board's keyboard.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct KeyboardFacts {
    /// Its I²C address.
    pub address: u8,
    /// The MPUIO line its interrupt output is on.
    pub irq_mpuio: u8,
    /// The GPIO line its reset input is on.
    pub reset_gpio: u8,
}

/// The controller of a board's touch screen.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct TouchFacts {
    /// Its chip select on the MicroWire.
    pub cs: u8,
    /// The MPUIO line its pen output is on.
    pub pen_mpuio: u8,
    /// The display under the film and its place on it.
    pub config: tsc2046::Config,
}

/// A board's camera module.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CameraFacts {
    /// Its sensor.
    pub sensor: CameraSensor,
    /// The GPIO lines that switch its supplies on, high; `None` where they are always on.
    pub supplies: Option<[u8; 2]>,
}

/// The sensors a camera module on the camera interface may have.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum CameraSensor {
    /// The VGA one, its pictures sent on eight lines.
    Vga {
        /// What its identity register reads, where a unit's was read whole.
        identity: Option<u8>,
    },
    /// The one with a JPEG coder of its own, behind a converter from its serial line to the eight.
    Mx,
}

/// A board's Bluetooth chip and its lines beside its UART's.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BluetoothFacts {
    /// What the chip is.
    pub config: bluecore2::Config,
    /// The GPIO line on its reset input, low in reset.
    pub reset_gpio: u8,
    /// The GPIO line that wakes it, high.
    pub wake_gpio: u8,
    /// The MPUIO line it wakes the host by, high while it is awake.
    pub host_wake_mpuio: u8,
}

/// The lines of a board's wireless network controller.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct WlanFacts {
    /// The MPUIO line its interrupt output is on, low while it asks.
    pub irq_mpuio: u8,
    /// The GPIO line that switches its supply on, high.
    pub power_gpio: u8,
    /// The GPIO line its reset input is on, low in reset.
    pub reset_gpio: u8,
}

/// A board's DiskOnChip.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DocFacts {
    /// Its parts-list name.
    pub part: &'static str,
    /// Its floors of 64 MB.
    pub floors: u8,
    /// The GPIO line its interrupt output is on; `None` where the board leaves it open.
    pub irq_gpio: Option<u8>,
}

pub(crate) fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// The facts of node `n`'s board. Its other parts have no model yet and are passed over.
///
/// # Errors
///
/// [`NodeRefusal`]: a part at another line's point, no SDRAM or two, a size not known or past what the chip decodes,
/// a DiskOnChip of another kind or place.
pub fn board_facts(n: &ResolvedNode) -> Result<BoardFacts, NodeRefusal> {
    let mut sdram = None;
    let mut doc = None;
    let mut codec = None;
    let mut amplifier = None;
    let mut keyboard = None;
    let mut camera = None;
    let mut card_supply = None;
    let mut door = None;
    let mut pulled_up = 0;
    let mut scanned = None;
    let mut serial = None;
    let mut film = None;
    let mut bluetooth = None;
    let mut infrared = false;
    let mut usb_supply = None;
    let mut wlan = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Omap1(point) = a else {
                return Err(err(format!(
                    "{}: it attaches at another SoC line's point, and the OMAP1 node reads its own",
                    part.refdes.value().unwrap_or("a part")
                )));
            };
            match point {
                Omap1Point::Emiff => {}
                Omap1Point::DiskOnChip { cs, irq_gpio } => {
                    if doc.replace(disk_on_chip(part, cs, irq_gpio.as_ref())?).is_some() {
                        return Err(err("two DiskOnChips on the board"));
                    }
                    continue;
                }
                Omap1Point::Codec { address } => {
                    if codec.replace(audio_codec(part, address)?).is_some() {
                        return Err(err("two audio codecs on the board"));
                    }
                    continue;
                }
                Omap1Point::Amplifier { port } => {
                    if amplifier.replace(amplifier_port(part, port)?).is_some() {
                        return Err(err("two amplifiers on the board"));
                    }
                    continue;
                }
                Omap1Point::KeyController {
                    address,
                    irq_mpuio,
                    reset_gpio,
                } => {
                    if keyboard
                        .replace(key_controller(part, address, irq_mpuio, reset_gpio)?)
                        .is_some()
                    {
                        return Err(err("two keyboard controllers on the board"));
                    }
                    continue;
                }
                Omap1Point::Camera {
                    address,
                    identity,
                    supplies,
                } => {
                    if camera
                        .replace(camera_module(part, address, identity.as_ref(), supplies.as_ref())?)
                        .is_some()
                    {
                        return Err(err("two cameras on the board"));
                    }
                    continue;
                }
                Omap1Point::CardSupply { gpio } => {
                    if card_supply.replace(card_line(part, gpio)?).is_some() {
                        return Err(err("two memory card supplies on the board"));
                    }
                    continue;
                }
                Omap1Point::DoorSwitch { mpuio } => {
                    if door.replace(door_line(part, mpuio)?).is_some() {
                        return Err(err("two switches at the battery's door"));
                    }
                    continue;
                }
                Omap1Point::Bluetooth {
                    uart,
                    reset_gpio,
                    wake_gpio,
                    host_wake_mpuio,
                } => {
                    let lines = [reset_gpio, wake_gpio, host_wake_mpuio];
                    if bluetooth.replace(bluetooth_chip(part, uart, lines)?).is_some() {
                        return Err(err("two Bluetooth chips on the board"));
                    }
                    continue;
                }
                Omap1Point::Infrared { uart } => {
                    transceiver(part, uart)?;
                    if core::mem::replace(&mut infrared, true) {
                        return Err(err("two infrared transceivers on the board"));
                    }
                    continue;
                }
                Omap1Point::UsbSupply { gpio } => {
                    if usb_supply.replace(usb_pins(part, gpio)?).is_some() {
                        return Err(err("two supplies of the USB pins on the board"));
                    }
                    continue;
                }
                Omap1Point::Wlan {
                    cs,
                    irq_mpuio,
                    power_gpio,
                    reset_gpio,
                } => {
                    let lines = [irq_mpuio, power_gpio, reset_gpio];
                    if wlan.replace(network_controller(part, cs, lines)?).is_some() {
                        return Err(err("two wireless network controllers on the board"));
                    }
                    continue;
                }
                Omap1Point::PullUp { gpio } => {
                    pulled_up |= 1 << pull_up(part, gpio)?;
                    continue;
                }
                Omap1Point::Touch { .. } => {
                    if film.replace((part, point)).is_some() {
                        return Err(err("two touch controllers on the board"));
                    }
                    continue;
                }
                Omap1Point::Lcd { view, cs, reset_gpio } => {
                    if scanned.replace(screen(part, cs, reset_gpio, view)?).is_some() {
                        return Err(err("two displays on the LCD controller"));
                    }
                    continue;
                }
                Omap1Point::UwireLcd { cs, reset_gpio, view } => {
                    if serial.replace(screen(part, cs, reset_gpio, view)?).is_some() {
                        return Err(err("two displays on the MicroWire alone"));
                    }
                    continue;
                }
                _ => continue,
            }
            let Some(PartRef::Mem(pkg)) = part.fit.default_part() else {
                return Err(err("the part on the SDRAM interface is no memory package"));
            };
            let ram = pkg
                .ram
                .ok_or_else(|| err("the package on the SDRAM interface carries no RAM die"))?;
            let bytes = ram.bytes.require("the SDRAM's size").map_err(|m| err(m.to_string()))?;
            if sdram.replace(bytes).is_some() {
                return Err(err("two parts attach at the SDRAM interface"));
            }
        }
    }
    let sdram_bytes = sdram.ok_or_else(|| err("no SDRAM attaches at the SDRAM interface"))?;
    if !sdram_bytes.is_power_of_two() || sdram_bytes > crate::SDRAM_MOST {
        return Err(err(format!(
            "an SDRAM of {sdram_bytes} bytes, which the chip does not decode"
        )));
    }
    let links = link_pins(n)?;
    if links.is_some_and(|l| l.line) && codec.is_none() {
        return Err(err(
            "the other node is wired to the line inputs of a codec the board does not have",
        ));
    }
    Ok(BoardFacts {
        board_id: n.board.id,
        sdram_bytes,
        doc,
        codec,
        amplifier,
        keyboard,
        camera,
        card_supply,
        door,
        pulled_up,
        scanned,
        serial,
        touch: film.map(|(p, at)| touch(p, at, scanned, serial)).transpose()?,
        bluetooth,
        infrared,
        usb_supply,
        wlan,
        links,
    })
}

/// The pins of the links between node `n` and the board's other node; `None` where no inter-processor UART joins them.
///
/// # Errors
///
/// The UART or a line on a pin the node does not join, a line missing, or one wired twice.
fn link_pins(n: &ResolvedNode) -> Result<Option<LinkPins>, NodeRefusal> {
    const UART: &str = "UART2";
    const VOICE: &str = "MCSI_2";
    let ours = |e: &Endpoint| matches!(e, Endpoint::Node(x, _) if x.id == n.node.id);
    let (mut uart, mut rts, mut cts, mut wake_out, mut wake_in, mut purx) = (None, None, None, None, None, None);
    let (mut voice, mut left, mut right) = (None, None, None);
    for l in n.board.links {
        let out = ours(&l.a);
        if !out && !ours(&l.b) {
            continue;
        }
        let (slot, what) = match (l.kind, out) {
            (LinkKind::Xbus { .. }, _) => (&mut uart, "the inter-processor UART"),
            (LinkKind::Rts, true) => (&mut rts, "its request to send"),
            (LinkKind::Rts, false) => (&mut cts, "its clear to send"),
            (LinkKind::Wake, true) => (&mut wake_out, "the wake line out"),
            (LinkKind::Wake, false) => (&mut wake_in, "the wake line in"),
            (LinkKind::NetDelay { .. }, false) => (&mut purx, "the chip's reset"),
            (LinkKind::Xabus, _) => (&mut voice, "the voice bus"),
            (LinkKind::Net(NetRole::Signal), false) if l.b.pin() == LINE_INPUTS[0] => {
                (&mut left, "the codec's left line input")
            }
            (LinkKind::Net(NetRole::Signal), false) if l.b.pin() == LINE_INPUTS[1] => {
                (&mut right, "the codec's right line input")
            }
            _ => continue,
        };
        let pin = if out { l.a.pin() } else { l.b.pin() };
        if slot.replace(pin).is_some() {
            return Err(err(format!("two links carry {what} at node '{}'", n.node.id)));
        }
    }
    let Some(uart) = uart else { return Ok(None) };
    for (pin, joins, what) in [
        (Some(uart), UART, "the inter-processor UART"),
        (rts, "UART2.RTS", "its request to send"),
        (cts, "UART2.CTS", "its clear to send"),
    ] {
        match pin {
            Some(p) if p == joins => {}
            Some(p) => {
                return Err(err(format!(
                    "{what} is wired to '{p}', and the node joins only '{joins}'"
                )));
            }
            None => return Err(err(format!("the board does not wire {what}"))),
        }
    }
    if let Some(p) = voice
        && p != VOICE
    {
        return Err(err(format!(
            "the voice bus is wired to '{p}', and the node joins only '{VOICE}'"
        )));
    }
    let line = |pin: Option<&str>, block: &str, what: &str| {
        let pin = pin.ok_or_else(|| err(format!("the board does not wire {what}")))?;
        let line = pin
            .strip_prefix(block)
            .and_then(|x| x.parse::<u8>().ok())
            .filter(|x| *x < 16);
        line.ok_or_else(|| err(format!("{what} is on '{pin}', not one of {block}0 to {block}15")))
    };
    Ok(Some(LinkPins {
        wake_out: line(wake_out, "GPIO", "the wake line out")?,
        wake_in: line(wake_in, "MPUIO", "the wake line in")?,
        purx: purx.is_some(),
        voice: voice.is_some(),
        line: left.is_some() || right.is_some(),
    }))
}

/// The display `part` at chip select `cs` of the MicroWire, its reset on `reset_gpio`, showing `view`.
fn screen(
    part: &Part,
    cs: &Fact<u8>,
    reset_gpio: &Fact<u8>,
    view: &Fact<ngfxe_desc::LcdView>,
) -> Result<ScreenFacts, NodeRefusal> {
    let Some(PartRef::Panel(panel)) = part.fit.default_part() else {
        return Err(err("the part at a display's point is no display module"));
    };
    let at = |e: String| err(format!("{}: {e}", panel.title));
    let model = panel.model.require("its model").map_err(|m| at(m.to_string()))?;
    let cs = cs.require("its chip select").map_err(|m| at(m.to_string()))?;
    let reset_gpio = reset_gpio.require("its reset line").map_err(|m| at(m.to_string()))?;
    let v = view.require("its view").map_err(|m| at(m.to_string()))?;
    if !matches!(cs, 0 | 3) {
        return Err(at(format!("no chip select {cs} on the MicroWire")));
    }
    if reset_gpio >= 16 {
        return Err(at(format!("no line GPIO{reset_gpio} on the chip")));
    }
    Ok(ScreenFacts {
        model: model.0,
        cs,
        reset_gpio,
        view: LcdView {
            org_row: v.org_row,
            org_col: v.org_col,
            rows: v.rows,
            cols: v.cols,
        },
    })
}

/// The touch controller `part` at `point`, over the display `scanned`; `serial` is the MicroWire's other device.
fn touch(
    part: &Part,
    point: &Omap1Point,
    scanned: Option<ScreenFacts>,
    serial: Option<ScreenFacts>,
) -> Result<TouchFacts, NodeRefusal> {
    let (
        Some(PartRef::TouchController(chip)),
        Omap1Point::Touch {
            cs,
            irq_mpuio,
            film,
            pace: _,
        },
    ) = (part.fit.default_part(), point)
    else {
        return Err(err("the part at the touch controller's point is no touch controller"));
    };
    let at = |e: String| err(format!("{}: {e}", chip.name));
    if chip.model.value().map(|k| k.0) != Some(tsc2046::MODEL_KEY) {
        return Err(at(String::from("no model for its key in this build")));
    }
    let need = |f: &Fact<u8>, what| f.require(what).map_err(|m| at(m.to_string()));
    let (cs, pen_mpuio) = (need(cs, "its chip select")?, need(irq_mpuio, "its pen output's line")?);
    let film = film
        .require("the display's place on its film")
        .map_err(|m| at(m.to_string()))?;
    let Some(display) = scanned else {
        return Err(at(String::from("no display on the LCD controller under its film")));
    };
    if !matches!(cs, 0 | 3) || [Some(display), serial].into_iter().flatten().any(|s| s.cs == cs) {
        return Err(at(format!("no chip select {cs} on the MicroWire for it")));
    }
    if pen_mpuio >= 16 {
        return Err(at(format!("no line MPUIO{pen_mpuio} on the chip")));
    }
    Ok(TouchFacts {
        cs,
        pen_mpuio,
        config: tsc2046::Config {
            cols: display.view.cols,
            rows: display.view.rows,
            film: tsc2046::Film {
                left: film.left,
                right: film.right,
                top: film.top,
                bottom: film.bottom,
            },
        },
    })
}

/// The GPIO line that switches the memory card's supply `part` on, at `gpio`.
fn card_line(part: &Part, gpio: &Fact<u8>) -> Result<u8, NodeRefusal> {
    let Some(PartRef::MmcInterface(chip)) = part.fit.default_part() else {
        return Err(err("the part at the memory card's supply is none"));
    };
    let line = gpio
        .require("the line of the memory card's supply")
        .map_err(|m| err(m.to_string()))?;
    if line >= 16 {
        return Err(err(format!("{}: no line GPIO{line} on the chip", chip.name)));
    }
    Ok(line)
}

/// The MPUIO line of the battery door's switch `part`, at `mpuio`.
fn door_line(part: &Part, mpuio: &Fact<u8>) -> Result<u8, NodeRefusal> {
    let Some(PartRef::HallSwitch(chip)) = part.fit.default_part() else {
        return Err(err("the part at the battery's door is no switch"));
    };
    let line = mpuio
        .require("the line of the battery door's switch")
        .map_err(|m| err(m.to_string()))?;
    if line >= 16 {
        return Err(err(format!("{}: no line MPUIO{line} on the chip", chip.name)));
    }
    Ok(line)
}

/// The GPIO line the resistor `part` pulls up, at `gpio`.
fn pull_up(part: &Part, gpio: &Fact<u8>) -> Result<u8, NodeRefusal> {
    let Some(PartRef::Resistor(r)) = part.fit.default_part() else {
        return Err(err("the part that pulls a line up is no resistor"));
    };
    let line = gpio.require("the line of a pull-up").map_err(|m| err(m.to_string()))?;
    if gpio_pull(line).is_none() {
        return Err(err(format!(
            "{}: the pull the chip has on GPIO{line} has no model",
            r.name
        )));
    }
    Ok(line)
}

/// The I²C address of the codec `part`, at `address`.
fn audio_codec(part: &Part, address: &Fact<u8>) -> Result<u8, NodeRefusal> {
    let Some(PartRef::Codec(chip)) = part.fit.default_part() else {
        return Err(err("the part at the codec's point is no codec"));
    };
    if chip.model.value().map(|k| k.0) != Some(aic23b::MODEL_KEY) {
        return Err(err(format!("{}: no model for its key in this build", chip.name)));
    }
    let address = address.require("the codec's address").map_err(|m| err(m.to_string()))?;
    if address & !1 != aic23b::ADDRESS {
        return Err(err(format!("{}: no address 0x{address:02X} of its", chip.name)));
    }
    Ok(address)
}

/// The serial port that sets the amplifier `part`, by its number on the board's drawing, `port`.
fn amplifier_port(part: &Part, port: &Fact<u8>) -> Result<u8, NodeRefusal> {
    let Some(PartRef::Amplifier(chip)) = part.fit.default_part() else {
        return Err(err("the part at the amplifier's point is no amplifier"));
    };
    if chip.model.value().map(|k| k.0) != Some(lm4855::MODEL_KEY) {
        return Err(err(format!("{}: no model for its key in this build", chip.name)));
    }
    let port = port.require("the amplifier's port").map_err(|m| err(m.to_string()))?;
    // McBSP1 has the codec's samples
    if !matches!(port, 2 | 3) {
        return Err(err(format!("{}: no McBSP{port} to set it by", chip.name)));
    }
    Ok(port - 1)
}

/// The keyboard's controller `part`, at `address`, its lines on `irq_mpuio` and `reset_gpio`.
fn key_controller(
    part: &Part,
    address: &Fact<u8>,
    irq_mpuio: &Fact<u8>,
    reset_gpio: &Fact<u8>,
) -> Result<KeyboardFacts, NodeRefusal> {
    let need = |f: &Fact<u8>, what| f.require(what).map_err(|m| err(m.to_string()));
    let Some(PartRef::KeyController(chip)) = part.fit.default_part() else {
        return Err(err(
            "the part at the keyboard controller's point is no keyboard controller",
        ));
    };
    if chip.model.value().map(|k| k.0) != Some(cop8::MODEL_KEY) {
        return Err(err(format!("{}: no model for its key in this build", chip.name)));
    }
    let facts = KeyboardFacts {
        address: need(address, "the keyboard controller's address")?,
        irq_mpuio: need(irq_mpuio, "the keyboard controller's interrupt line")?,
        reset_gpio: need(reset_gpio, "the keyboard controller's reset line")?,
    };
    if facts.irq_mpuio >= 16 {
        return Err(err(format!(
            "{}: no line MPUIO{} on the chip",
            chip.name, facts.irq_mpuio
        )));
    }
    if facts.reset_gpio != RESET_PIN {
        return Err(err(format!(
            "{}: its reset is on GPIO{}, and the node knows the chip's pull on GPIO{RESET_PIN} alone",
            chip.name, facts.reset_gpio
        )));
    }
    Ok(facts)
}

/// The Bluetooth chip `part` on UART `uart`, its lines the reset's, its wake-up line and the host's.
fn bluetooth_chip(part: &Part, uart: &Fact<u8>, lines: [&Fact<u8>; 3]) -> Result<BluetoothFacts, NodeRefusal> {
    let Some(PartRef::Bluetooth(chip)) = part.fit.default_part() else {
        return Err(err("the part at the Bluetooth chip's point is none"));
    };
    let model = chip.model.value().map(|k| k.0);
    let Some(config) = model.and_then(|k| bc213143a::uart_config(k, crate::TIME_BASE.step_hz())) else {
        return Err(err(format!("{}: no model for its key in this build", chip.name)));
    };
    let need = |f: &Fact<u8>, what| f.require(what).map_err(|m| err(m.to_string()));
    if need(uart, "the Bluetooth chip's UART")? != 1 {
        return Err(err(format!("{}: not on UART1, where the node joins one", chip.name)));
    }
    let facts = BluetoothFacts {
        config,
        reset_gpio: need(lines[0], "the Bluetooth chip's reset line")?,
        wake_gpio: need(lines[1], "the Bluetooth chip's wake-up line")?,
        host_wake_mpuio: need(lines[2], "the line the Bluetooth chip wakes its host by")?,
    };
    if let Some(line) = [facts.reset_gpio, facts.wake_gpio, facts.host_wake_mpuio]
        .into_iter()
        .find(|l| *l >= 16)
    {
        return Err(err(format!("{}: no line {line} on the chip", chip.name)));
    }
    Ok(facts)
}

/// The infrared transceiver `part` on UART `uart`.
fn transceiver(part: &Part, uart: &Fact<u8>) -> Result<(), NodeRefusal> {
    let Some(PartRef::Ir(ir)) = part.fit.default_part() else {
        return Err(err("the part at the infrared transceiver's point is none"));
    };
    let uart = uart
        .require("the infrared transceiver's UART")
        .map_err(|m| err(m.to_string()))?;
    if uart != 3 {
        return Err(err(format!(
            "{}: not on UART3, the one with the infrared's mode",
            ir.name
        )));
    }
    Ok(())
}

/// The supply `part` of the USB pins; the GPIO line on its enable input.
fn usb_pins(part: &Part, gpio: &Fact<u8>) -> Result<u8, NodeRefusal> {
    let Some(PartRef::UsbSupply(supply)) = part.fit.default_part() else {
        return Err(err("the part at the USB pins' supply is none"));
    };
    let line = gpio
        .require("the line of the USB pins' supply")
        .map_err(|m| err(m.to_string()))?;
    if line >= 16 {
        return Err(err(format!("{}: no line GPIO{line} on the chip", supply.name)));
    }
    Ok(line)
}

/// The wireless network's controller `part` at chip select `cs`, its lines the interrupt's, the supply's and the
/// reset's.
fn network_controller(part: &Part, cs: &Fact<u8>, lines: [&Fact<u8>; 3]) -> Result<WlanFacts, NodeRefusal> {
    let Some(PartRef::Wlan(chip)) = part.fit.default_part() else {
        return Err(err(
            "the part at the network controller's point is no wireless network's controller",
        ));
    };
    if chip.model.value().map(|k| k.0) != Some(tnetw::MODEL_KEY) {
        return Err(err(format!("{}: no model for its key in this build", chip.name)));
    }
    let need = |f: &Fact<u8>, what| f.require(what).map_err(|m| err(m.to_string()));
    if need(cs, "the network controller's chip select")? != 2 {
        return Err(err(format!(
            "{}: not on chip select 2, where the node joins one",
            chip.name
        )));
    }
    let facts = WlanFacts {
        irq_mpuio: need(lines[0], "the network controller's interrupt line")?,
        power_gpio: need(lines[1], "the network controller's supply line")?,
        reset_gpio: need(lines[2], "the network controller's reset line")?,
    };
    if let Some(line) = [facts.irq_mpuio, facts.power_gpio, facts.reset_gpio]
        .into_iter()
        .find(|l| *l >= 16)
    {
        return Err(err(format!("{}: no line {line} on the chip", chip.name)));
    }
    Ok(facts)
}

/// The camera module `part`, at `address`, its identity register reading `identity`, its supplies on the lines of
/// `supplies` where the board switches them.
fn camera_module(
    part: &Part,
    address: &Fact<u8>,
    identity: Option<&Fact<u8>>,
    supplies: Option<&Fact<[u8; 2]>>,
) -> Result<CameraFacts, NodeRefusal> {
    let Some(PartRef::CameraModule(module)) = part.fit.default_part() else {
        return Err(err("the part on the camera interface is no camera module"));
    };
    let need = |m: ngfxe_desc::Missing| err(m.to_string());
    let identity = identity
        .map(|f| f.require("the camera module's identity"))
        .transpose()
        .map_err(need)?;
    let (sensor, its) = match module.sensor.value() {
        Some(tcm8100::NAME) => (CameraSensor::Vga { identity }, tcm8100::ADDRESS),
        Some(tsb_mx::NAME) if identity.is_none() => (CameraSensor::Mx, tsb_mx::ADDRESS),
        Some(tsb_mx::NAME) => {
            return Err(err(format!("{}: its model's identity is its own", module.title)));
        }
        _ => {
            return Err(err(format!(
                "{}: no model for its sensor on this interface",
                module.title
            )));
        }
    };
    let address = address.require("the camera module's address").map_err(need)?;
    if address != its {
        return Err(err(format!("{}: no address 0x{address:02X} of its", module.title)));
    }
    let supplies = supplies
        .map(|f| f.require("the lines of the camera module's supplies"))
        .transpose()
        .map_err(need)?;
    if let Some(line) = supplies.iter().flatten().find(|l| **l >= 16) {
        return Err(err(format!("{}: no line GPIO{line} on the chip", module.title)));
    }
    Ok(CameraFacts { sensor, supplies })
}

/// The DiskOnChip `part` at chip select `cs`, its interrupt on `irq_gpio` where the board wires it.
fn disk_on_chip(part: &Part, cs: &Fact<u8>, irq_gpio: Option<&Fact<u8>>) -> Result<DocFacts, NodeRefusal> {
    let need = |f: &Fact<u8>, what| f.require(what).map_err(|m| err(m.to_string()));
    if need(cs, "the DiskOnChip's chip select")? != 0 {
        return Err(err(
            "the DiskOnChip is not on chip select 0, the one the MPU starts from",
        ));
    }
    let Some(PartRef::Nand(chip)) = part.fit.default_part() else {
        return Err(err("the part at the DiskOnChip's point is no flash with a controller"));
    };
    if chip.model.value().map(|k| k.0) != Some(MODEL_KEY) {
        return Err(err(format!("{}: no model for its key in this build", chip.title)));
    }
    let bytes = chip
        .bytes
        .require("the DiskOnChip's size")
        .map_err(|m| err(m.to_string()))?;
    let floors = bytes / FLOOR;
    if bytes % FLOOR != 0 || !(1..=4).contains(&floors) {
        return Err(err(format!(
            "a DiskOnChip of {bytes} bytes, which is not 1 to 4 floors of 64 MB"
        )));
    }
    Ok(DocFacts {
        part: chip.title,
        floors: floors as u8,
        irq_gpio: irq_gpio
            .map(|f| need(f, "the DiskOnChip's interrupt line"))
            .transpose()?,
    })
}
