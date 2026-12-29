// SPDX-License-Identifier: MPL-2.0

//! The OMAP1 line ([`SocKind::Omap1`](crate::silicon::SocKind::Omap1)), TI's application processors Nokia calls HELEN:
//! the revision facts and attachment points the application engines of two-node boards use. `ngfxe-node-omap1` models
//! the OMAP1510; no node crate models the OMAP1710, so the catalogue refuses a board that fits that.
//!
//! Two dies are described. The **OMAP1510** ("HELEN1"), the DCT-4 Communicators' application engine (APE): a TI925T
//! ("ARM925T") and a LEAD3 ph3 DSP, SDRAM on EMIFF, a DiskOnChip ("a boot device and mass memory") on EMIFS, displays
//! on the LCD controller and the uWire; it reaches the modem node (the CMT) over XBUS, XABUS and a delayed reset. The
//! **OMAP1710** ("HELEN3", "OMAP3.3"), the application engine of the first two-node BB5 phones beside a RAP3G or RAP3GS
//! modem: an ARM926EJ-S and a TMS320C55x, DDR on EMIFF, NAND on its NAND flash controller, a card on its second
//! MMC/SDIO host (all 24 of the product catalog's `rap + omap1` folders are HELEN3). The links between the nodes are
//! board links; these points are where the application engine's own parts attach.

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_record};
use crate::fact::Fact;
use crate::part::{FlashBase, LcdView, PenPace, Role, TouchFilm};

/// An OMAP1 revision's facts.
#[derive(Clone, Copy, Debug)]
pub struct Omap1RevFacts {
    /// The on-chip boot ROM, in bytes: the size of the seam a node crate models.
    pub boot_rom_bytes: Fact<u32>,
}

/// An attachment point of an OMAP1 node: where a board part meets the die.
#[derive(Clone, Copy, Debug)]
pub enum Omap1Point {
    /// EMIFF, the SDRAM interface (SDRAM on the OMAP1510, DDR on HELEN3).
    Emiff,
    /// EMIFS, the flash and asynchronous interface: a chip select.
    Emifs {
        /// Which chip select.
        cs: Fact<u8>,
    },
    /// A DiskOnChip on EMIFS, a flash with its controller: the die the node starts from.
    DiskOnChip {
        /// Which chip select.
        cs: Fact<u8>,
        /// The GPIO line on its interrupt output; `None`: the board joins the output to nothing.
        irq_gpio: Option<Fact<u8>>,
    },
    /// The LCD controller: a panel (an RGB panel the controller scans out of system memory, with a port for its commands
    /// on the uWire, or a module with its own RAM on the interface's parallel bus, which carries the commands too).
    Lcd {
        /// What the glass shows: of the picture the controller sends, or of the module's own RAM.
        view: Fact<LcdView>,
        /// The uWire chip select of the panel's command port.
        cs: Fact<u8>,
        /// The GPIO line on the panel's reset input.
        reset_gpio: Fact<u8>,
    },
    /// A display on a chip select of the uWire, TI's serial interface: a 9-bit serial panel with its own RAM (the
    /// Communicators' cover display, written through one-way level shifters).
    UwireLcd {
        /// The uWire chip select.
        cs: Fact<u8>,
        /// The GPIO line on the display's reset input.
        reset_gpio: Fact<u8>,
        /// The controller cells the glass shows.
        view: Fact<LcdView>,
    },
    /// An audio codec: its registers on the I²C controller, its samples on McBSP1.
    Codec {
        /// Its seven-bit I²C address.
        address: Fact<u8>,
    },
    /// The amplifier of a loudspeaker and a headset behind the codec, set by a McBSP's words. The port only sends, so
    /// nothing the machine reads tells it the part is there.
    Amplifier {
        /// Which port, `1` to `3`.
        port: Fact<u8>,
    },
    /// A keyboard's own controller, on the I²C controller.
    KeyController {
        /// Its seven-bit I²C address.
        address: Fact<u8>,
        /// The MPUIO line on its interrupt output.
        irq_mpuio: Fact<u8>,
        /// The GPIO line on its reset input.
        reset_gpio: Fact<u8>,
    },
    /// A touch screen's controller, on a chip select of the uWire.
    Touch {
        /// The uWire chip select.
        cs: Fact<u8>,
        /// The MPUIO line on its pen output, low while the screen is touched.
        irq_mpuio: Fact<u8>,
        /// Where the edges of the display on the LCD controller lie on the film.
        film: Fact<TouchFilm>,
        /// How the phone's software reads it.
        pace: Fact<PenPace>,
    },
    /// A camera module on the parallel camera interface: its registers on the I²C controller, its reset and its clock
    /// the interface's own pins.
    Camera {
        /// Its seven-bit I²C address.
        address: Fact<u8>,
        /// What its identity register reads, whole; `None` where no unit's was read: what its drivers ask for.
        identity: Option<Fact<u8>>,
        /// The GPIO lines that switch its two supplies on, high; `None` where the board has them on with its own.
        supplies: Option<Fact<[u8; 2]>>,
    },
    /// A Bluetooth chip on a UART with its RTS and CTS. Its voice link and the switch of its clock are not here.
    Bluetooth {
        /// Which UART, `1` to `3`.
        uart: Fact<u8>,
        /// The GPIO line on its reset input, low in reset.
        reset_gpio: Fact<u8>,
        /// The GPIO line that wakes it, high.
        wake_gpio: Fact<u8>,
        /// The MPUIO line it wakes the processor by, high while it is awake.
        host_wake_mpuio: Fact<u8>,
    },
    /// An infrared transceiver on a UART's two pins, its shutdown on the output that UART has for it.
    Infrared {
        /// Which UART, `1` to `3`.
        uart: Fact<u8>,
    },
    /// A wireless network's controller on EMIFS.
    Wlan {
        /// Which chip select.
        cs: Fact<u8>,
        /// The MPUIO line on its interrupt output, low while it asks.
        irq_mpuio: Fact<u8>,
        /// The GPIO line that switches its supply on, high.
        power_gpio: Fact<u8>,
        /// The GPIO line on its reset input, low in reset.
        reset_gpio: Fact<u8>,
    },
    /// The NAND flash controller: a NAND die on its chip enables (HELEN3's 8-bit controller).
    Nand,
    /// An MMC/SDIO host's card socket.
    Mmc {
        /// Which host: `1` or `2` (HELEN3's card is on MMC/SDIO2).
        host: Fact<u8>,
    },
    /// The regulator of a memory card's supply, on while its enable input is high.
    CardSupply {
        /// The GPIO line on its enable input.
        gpio: Fact<u8>,
    },
    /// The regulator of the supply of the chip's own USB pins, which a cable's voltage feeds, on while its enable input
    /// is high. The board's connector has its data lines on those pins.
    UsbSupply {
        /// The GPIO line on its enable input.
        gpio: Fact<u8>,
    },
    /// The switch at the battery's door: its output is high while the door is closed.
    DoorSwitch {
        /// The MPUIO line on its output.
        mpuio: Fact<u8>,
    },
    /// A resistor from a line to the supply: the line is high while nothing drives it and the chip's own pull on it is
    /// off.
    PullUp {
        /// The GPIO line.
        gpio: Fact<u8>,
    },
}

impl Omap1Point {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): an EMIFS chip
    /// select, whose base is not described; else none (the NAND controller's die and a DiskOnChip are media, not
    /// memory the CPU decodes in place).
    pub const fn flash_base(&self) -> FlashBase {
        match self {
            Omap1Point::Emifs { .. } => FlashBase::NotDescribed {
                name: "an EMIFS chip select's base",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)).
    pub const fn role(&self) -> Role {
        match self {
            Omap1Point::Emiff => Role::Ram,
            Omap1Point::Emifs { .. } => Role::Flash,
            Omap1Point::Lcd { view, .. } | Omap1Point::UwireLcd { view, .. } => Role::Display { view: Some(*view) },
            Omap1Point::Nand | Omap1Point::DiskOnChip { .. } => Role::Nand,
            Omap1Point::Codec { .. } => Role::Codec,
            Omap1Point::Amplifier { .. } => Role::Amplifier,
            Omap1Point::KeyController { .. } => Role::KeyController,
            Omap1Point::Touch { pace, .. } => Role::Touch { pace: *pace },
            Omap1Point::Camera { .. } => Role::CameraSensor,
            Omap1Point::Bluetooth { .. } => Role::Bluetooth,
            Omap1Point::Infrared { .. } => Role::Ir,
            Omap1Point::Wlan { .. } => Role::Wlan,
            Omap1Point::Mmc { .. } => Role::Card,
            Omap1Point::CardSupply { .. } => Role::MmcInterface,
            Omap1Point::UsbSupply { .. } => Role::UsbDevice,
            Omap1Point::DoorSwitch { .. } => Role::Switch,
            Omap1Point::PullUp { .. } => Role::Pull,
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_fields!(Omap1RevFacts { boot_rom_bytes => "boot-rom-bytes" });

impl DigestRecord for Omap1Point {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            Omap1Point::Emiff => w.variant("emiff"),
            Omap1Point::Emifs { cs } => {
                w.variant("emifs");
                w.field("cs", cs);
            }
            Omap1Point::DiskOnChip { cs, irq_gpio } => {
                w.variant("disk-on-chip");
                w.field("cs", cs);
                w.field("irq-gpio", irq_gpio);
            }
            Omap1Point::Lcd { view, cs, reset_gpio } => {
                w.variant("lcd");
                w.field("view", view);
                w.field("cs", cs);
                w.field("reset-gpio", reset_gpio);
            }
            Omap1Point::UwireLcd { cs, reset_gpio, view } => {
                w.variant("uwire-lcd");
                w.field("cs", cs);
                w.field("reset-gpio", reset_gpio);
                w.field("view", view);
            }
            Omap1Point::Codec { address } => {
                w.variant("codec");
                w.field("address", address);
            }
            Omap1Point::Amplifier { port } => {
                w.variant("amplifier");
                w.field("port", port);
            }
            Omap1Point::KeyController {
                address,
                irq_mpuio,
                reset_gpio,
            } => {
                w.variant("key-controller");
                w.field("address", address);
                w.field("irq-mpuio", irq_mpuio);
                w.field("reset-gpio", reset_gpio);
            }
            Omap1Point::Camera {
                address,
                identity,
                supplies,
            } => {
                w.variant("camera");
                w.field("address", address);
                if let Some(identity) = identity {
                    w.field("identity", identity);
                }
                if let Some(supplies) = supplies {
                    w.field("supplies", supplies);
                }
            }
            Omap1Point::Bluetooth {
                uart,
                reset_gpio,
                wake_gpio,
                host_wake_mpuio,
            } => {
                w.variant("bluetooth");
                w.field("uart", uart);
                w.field("reset-gpio", reset_gpio);
                w.field("wake-gpio", wake_gpio);
                w.field("host-wake-mpuio", host_wake_mpuio);
            }
            Omap1Point::Infrared { uart } => {
                w.variant("infrared");
                w.field("uart", uart);
            }
            Omap1Point::Wlan {
                cs,
                irq_mpuio,
                power_gpio,
                reset_gpio,
            } => {
                w.variant("wlan");
                w.field("cs", cs);
                w.field("irq-mpuio", irq_mpuio);
                w.field("power-gpio", power_gpio);
                w.field("reset-gpio", reset_gpio);
            }
            Omap1Point::Nand => w.variant("nand"),
            Omap1Point::Mmc { host } => {
                w.variant("mmc");
                w.field("host", host);
            }
            Omap1Point::CardSupply { gpio } => {
                w.variant("card-supply");
                w.field("gpio", gpio);
            }
            Omap1Point::UsbSupply { gpio } => {
                w.variant("usb-supply");
                w.field("gpio", gpio);
            }
            Omap1Point::Touch {
                cs,
                irq_mpuio,
                film,
                pace: _,
            } => {
                w.variant("touch");
                w.field("cs", cs);
                w.field("irq-mpuio", irq_mpuio);
                w.field("film", film);
            }
            Omap1Point::DoorSwitch { mpuio } => {
                w.variant("door-switch");
                w.field("mpuio", mpuio);
            }
            Omap1Point::PullUp { gpio } => {
                w.variant("pull-up");
                w.field("gpio", gpio);
            }
        }
    }
}

digest_record!(Omap1Point);
