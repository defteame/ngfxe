// SPDX-License-Identifier: MPL-2.0

//! Levels L5 and L6: companion parts, the other parts a board fits, and [`Part`], one part fitted on a board.
//!
//! A part literal names parts, never products (`ngfxe-parts`). A part names its model by a [`ModelKey`], which the node
//! crate resolves when it attaches the part; the catalogue never links a model (the descriptor rule).

mod audio;
mod camera;
mod companion;
mod display;
mod eeprom;
mod mem;
mod nand;
mod peripheral;
mod power;
mod rf;
mod role;

pub use audio::{AmplifierPart, BuzzerPart, BuzzerPoint, CodecPart};
pub use camera::{CameraHwaPart, CameraModulePart};
pub use companion::{CompanionFacts, CompanionLineage, CompanionPart};
pub use display::{CellSize, GlassColours, GlassDetail, GlassGrain, GlassLook, GlassShadow, LcdView, PanelPart};
pub use eeprom::EepromPart;
pub use mem::{JedecId, MemPackage, NorDie, NorGeometry, NorRegion, NorTiming, RamDie, RamKind};
pub use nand::{NandKind, NandPart};
pub use peripheral::{
    BluetoothPart, CompassPart, FmPart, HallSwitchPart, IrPart, KeyControllerPart, PenPace, ResistorPart,
    TouchControllerPart, TouchFilm, UsbControllerPart, UsbSupplyPart, UsbTransceiverPart, WlanPart,
};
pub use power::{BatteryPack, ChargerPart, CurrentGaugePart, MmcInterfacePart};
pub use rf::RfPart;
pub use role::Role;

use crate::digest::{DigestRecord, DigestWriter, Key as DigestKey, MachineDigest, digest_record};
use crate::fact::{Ev, Fact, FactValue};
use crate::silicon::SiliconRev;
use crate::soc::mad::MadPoint;
use crate::soc::omap1::Omap1Point;
use crate::soc::rap::RapPoint;
use crate::soc::tiku::TikuPoint;
use crate::soc::upp::UppPoint;
use crate::soc::wd2::Wd2Point;

/// A part's model, by its model crate's catalogue name (`"uemk-edge"`, `"lds172"`).
///
/// A key, not a type, as the catalogue cannot see model crates; `ngfxe_catalogue::Catalogue::model_keys` lists the keys
/// a catalogue uses.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ModelKey(pub &'static str);

impl FactValue for ModelKey {}

/// A typed reference to a part literal, one variant per part kind.
#[derive(Clone, Copy, Debug)]
pub enum PartRef {
    /// A memory package (NOR and RAM dies).
    Mem(&'static MemPackage),
    /// A display module.
    Panel(&'static PanelPart),
    /// A camera hardware accelerator.
    CameraHwa(&'static CameraHwaPart),
    /// A camera module (sensor and optics).
    CameraModule(&'static CameraModulePart),
    /// An IrDA transceiver.
    Ir(&'static IrPart),
    /// An FM receiver.
    Fm(&'static FmPart),
    /// A compass (sensor and converter).
    Compass(&'static CompassPart),
    /// A NAND-class medium.
    Nand(&'static NandPart),
    /// An RF transceiver die.
    Rf(&'static RfPart),
    /// A serial EEPROM holding a unit's records.
    Eeprom(&'static EepromPart),
    /// A codec chip (DCT-3's COBBA).
    Codec(&'static CodecPart),
    /// A charging switch beside the power companion (DCT-3's CHAPS).
    Charger(&'static ChargerPart),
    /// A Bluetooth chip.
    Bluetooth(&'static BluetoothPart),
    /// A wireless network's controller.
    Wlan(&'static WlanPart),
    /// A current gauge.
    CurrentGauge(&'static CurrentGaugePart),
    /// A memory card's supply and level shifter.
    MmcInterface(&'static MmcInterfacePart),
    /// A USB transceiver.
    UsbTransceiver(&'static UsbTransceiverPart),
    /// A USB device controller.
    UsbController(&'static UsbControllerPart),
    /// The supply of a processor's own USB pins.
    UsbSupply(&'static UsbSupplyPart),
    /// A loudspeaker amplifier.
    Amplifier(&'static AmplifierPart),
    /// A keyboard's own controller.
    KeyController(&'static KeyControllerPart),
    /// A touch screen's controller.
    TouchController(&'static TouchControllerPart),
    /// A Hall switch.
    HallSwitch(&'static HallSwitchPart),
    /// A resistor.
    Resistor(&'static ResistorPart),
}

/// What is fitted at a position. Which alternative a handset carries is per-handset state (L10); the descriptor lists
/// the possible ones and the one a machine assumes.
#[derive(Clone, Copy, Debug)]
pub enum Fitment {
    /// One part.
    One(PartRef),
    /// Interchangeable parts; a unit of this board carries any one of them.
    Alternatives {
        /// The parts.
        parts: &'static [PartRef],
        /// The index in `parts` a machine fits unless told otherwise.
        default: usize,
        /// Why these are interchangeable and why that default.
        ev: Ev,
    },
    /// The position is empty (a die not fitted in a package, a part left off).
    NotFitted,
}

impl Fitment {
    /// The part a machine fits by default; `None` when nothing is fitted or `default` is out of range (a node refuses
    /// that position).
    pub const fn default_part(&self) -> Option<PartRef> {
        match self {
            Fitment::One(p) => Some(*p),
            Fitment::Alternatives { parts, default, .. } => {
                if *default < parts.len() {
                    Some(parts[*default])
                } else {
                    None
                }
            }
            Fitment::NotFitted => None,
        }
    }

    /// Every part that may be fitted, in listed order.
    pub fn parts(&self) -> &[PartRef] {
        match self {
            Fitment::One(p) => core::slice::from_ref(p),
            Fitment::Alternatives { parts, .. } => parts,
            Fitment::NotFitted => &[],
        }
    }
}

/// Where a part attaches on its node, one enum per SoC line (the chip-names rule). Code outside a family asks
/// [`Attach::role`] and [`Attach::flash_base`] instead of matching a line's points.
#[derive(Clone, Copy, Debug)]
pub enum Attach {
    /// A point of a UPP node.
    Upp(UppPoint),
    /// A point of a UPP_WD2 node.
    Wd2(Wd2Point),
    /// A point of a TIKU node.
    Tiku(TikuPoint),
    /// A point of an OMAP1 node.
    Omap1(Omap1Point),
    /// A point of a MAD2 node.
    Mad(MadPoint),
    /// A point of a RAP node.
    Rap(RapPoint),
}

impl Attach {
    /// What the point does on its node.
    pub const fn role(&self) -> Role {
        match self {
            Attach::Upp(p) => p.role(),
            Attach::Wd2(p) => p.role(),
            Attach::Tiku(p) => p.role(),
            Attach::Omap1(p) => p.role(),
            Attach::Mad(p) => p.role(),
            Attach::Rap(p) => p.role(),
        }
    }

    /// Where the point decodes a flash die on a node of `silicon`.
    pub fn flash_base(&self, silicon: &SiliconRev) -> FlashBase {
        match self {
            Attach::Upp(p) => p.flash_base(silicon.upp()),
            Attach::Wd2(p) => p.flash_base(),
            Attach::Tiku(p) => p.flash_base(),
            Attach::Omap1(p) => p.flash_base(),
            Attach::Mad(p) => p.flash_base(),
            Attach::Rap(p) => p.flash_base(),
        }
    }
}

/// Where a point decodes a flash die on its node ([`Attach::flash_base`]).
#[derive(Clone, Copy, Debug)]
pub enum FlashBase {
    /// Not a flash point.
    NotFlash,
    /// A flash point decoding at `base`.
    At {
        /// The base address.
        base: Fact<u32>,
        /// The place's name for refusals (`"chip select 0"`, `"a flash bank"`).
        name: &'static str,
    },
    /// A flash point whose base the descriptors do not give.
    NotDescribed {
        /// What is missing, for refusals (`"an EMIFS chip select's base"`).
        name: &'static str,
    },
}

/// One part as a board fits it.
///
/// Parts are scoped to a node ([`Node::parts`](crate::node::Node::parts)): on a two-node board a display hangs off one
/// node. A package with several dies attaches at several points (a NOR + RAM combo: chip select 0 and the RAM chip
/// select). Keys are not parts: the key set is the board's ([`Board::keys`](crate::board::Board::keys)).
#[derive(Clone, Copy, Debug)]
pub struct Part {
    /// The position's reference designator on the parts list (`"D450"`).
    pub refdes: Fact<&'static str>,
    /// What is fitted there.
    pub fit: Fitment,
    /// Where it attaches, one point per die or pin group.
    pub attach: &'static [Attach],
    /// Why this part is on this board at these points.
    pub ev: Ev,
}

impl Part {
    /// Whether the part attaches at a point for which `pred` holds.
    pub fn attaches(&self, pred: impl Fn(&Attach) -> bool) -> bool {
        self.attach.iter().any(pred)
    }

    /// Whether nothing the machine reads tells it the part is there: the part only takes what the phone sends, as a
    /// headset's amplifier does ([`UppPoint::HeadsetAmp`], [`Omap1Point::Amplifier`]). It is not in the machine digest,
    /// so describing one moves no board's snapshots or dies; it comes after the node's other parts, whose places the
    /// digest writes.
    pub fn unseen(&self) -> bool {
        self.attaches(|a| {
            matches!(
                a,
                Attach::Upp(UppPoint::HeadsetAmp { .. }) | Attach::Omap1(Omap1Point::Amplifier { .. })
            )
        })
    }

    /// Every role the part's points have, in point order ([`Attach::role`]).
    pub fn roles(&self) -> impl Iterator<Item = Role> + '_ {
        self.attach.iter().map(Attach::role)
    }
}

// The machine digest's entries (`crate::digest`).

/// The key's catalogue name, as text.
impl MachineDigest for ModelKey {
    fn digest(&self, key: DigestKey, w: &mut DigestWriter<'_>) {
        let ModelKey(name) = self;
        w.text(key, name);
    }
}

/// The part kind's key and the part's entries.
impl DigestRecord for PartRef {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            PartRef::Mem(p) => {
                w.variant("mem");
                p.entries(w);
            }
            PartRef::Panel(p) => {
                w.variant("panel");
                p.entries(w);
            }
            PartRef::CameraHwa(p) => {
                w.variant("camera-hwa");
                p.entries(w);
            }
            PartRef::CameraModule(p) => {
                w.variant("camera-module");
                p.entries(w);
            }
            PartRef::Ir(p) => {
                w.variant("ir");
                p.entries(w);
            }
            PartRef::Fm(p) => {
                w.variant("fm");
                p.entries(w);
            }
            PartRef::Compass(p) => {
                w.variant("compass");
                p.entries(w);
            }
            PartRef::Nand(p) => {
                w.variant("nand");
                p.entries(w);
            }
            PartRef::Rf(p) => {
                w.variant("rf");
                p.entries(w);
            }
            PartRef::Eeprom(p) => {
                w.variant("eeprom");
                p.entries(w);
            }
            PartRef::Codec(p) => {
                w.variant("codec");
                p.entries(w);
            }
            PartRef::Charger(p) => {
                w.variant("charger");
                p.entries(w);
            }
            PartRef::Bluetooth(p) => {
                w.variant("bluetooth");
                p.entries(w);
            }
            PartRef::Wlan(p) => {
                w.variant("wlan");
                p.entries(w);
            }
            PartRef::CurrentGauge(p) => {
                w.variant("current-gauge");
                p.entries(w);
            }
            PartRef::MmcInterface(p) => {
                w.variant("mmc-interface");
                p.entries(w);
            }
            PartRef::UsbTransceiver(p) => {
                w.variant("usb-transceiver");
                p.entries(w);
            }
            PartRef::UsbController(p) => {
                w.variant("usb-controller");
                p.entries(w);
            }
            PartRef::UsbSupply(p) => {
                w.variant("usb-supply");
                p.entries(w);
            }
            PartRef::Amplifier(p) => {
                w.variant("amplifier");
                p.entries(w);
            }
            PartRef::KeyController(p) => {
                w.variant("key-controller");
                p.entries(w);
            }
            PartRef::TouchController(p) => {
                w.variant("touch-controller");
                p.entries(w);
            }
            PartRef::HallSwitch(p) => {
                w.variant("hall-switch");
                p.entries(w);
            }
            PartRef::Resistor(p) => {
                w.variant("resistor");
                p.entries(w);
            }
        }
    }
}

/// The variant's key, then one part's entries, or the alternatives and their default (not their evidence).
impl DigestRecord for Fitment {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            Fitment::One(part) => {
                w.variant("one");
                part.entries(w);
            }
            Fitment::Alternatives { parts, default, ev: _ } => {
                w.variant("alternatives");
                w.field("parts", parts);
                w.field("default", default);
            }
            Fitment::NotFitted => w.variant("not-fitted"),
        }
    }
}

/// The SoC line's key (`"wd2"`, `"mad"`, as `SocKind` names them) and the point's entries.
impl DigestRecord for Attach {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            Attach::Upp(p) => {
                w.variant("upp");
                p.entries(w);
            }
            Attach::Wd2(p) => {
                w.variant("wd2");
                p.entries(w);
            }
            Attach::Tiku(p) => {
                w.variant("tiku");
                p.entries(w);
            }
            Attach::Omap1(p) => {
                w.variant("omap1");
                p.entries(w);
            }
            Attach::Mad(p) => {
                w.variant("mad");
                p.entries(w);
            }
            Attach::Rap(p) => {
                w.variant("rap");
                p.entries(w);
            }
        }
    }
}

/// A part the machine reads nothing of writes nothing ([`Part::unseen`]). The position on the parts list (`refdes`)
/// and the evidence only document the part.
impl DigestRecord for Part {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let Part {
            refdes: _,
            fit,
            attach,
            ev: _,
        } = self;
        if self.unseen() {
            return;
        }
        w.field("fit", fit);
        w.field("attach", attach);
    }
}

digest_record!(Part, PartRef, Fitment, Attach);
