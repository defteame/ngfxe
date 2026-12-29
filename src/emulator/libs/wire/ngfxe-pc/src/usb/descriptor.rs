// SPDX-License-Identifier: MPL-2.0

//! What a phone says of itself on the bus \[C:doc: USB 2.0, 9.6\], and which of its interfaces make one function
//! \[C:doc: CDC 1.1, 5.2.3.8\]. A field a phone cuts short makes the descriptor none.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_usb::bus::TO_HOST;

/// Descriptor types.
pub mod kind {
    /// The device's.
    pub const DEVICE: u8 = 1;
    /// A configuration's, its interfaces and endpoints behind it.
    pub const CONFIGURATION: u8 = 2;
    /// A text.
    pub const STRING: u8 = 3;
    /// An interface's.
    pub const INTERFACE: u8 = 4;
    /// An endpoint's.
    pub const ENDPOINT: u8 = 5;
    /// A class's own, of an interface.
    pub const FUNCTIONAL: u8 = 0x24;
}

/// The class of an interface that controls a communications function.
pub const COMMUNICATIONS: u8 = 0x02;
/// The class of an interface that carries its data.
pub const DATA: u8 = 0x0A;
/// The subclass of a modem's control interface (the abstract control model).
pub const MODEM: u8 = 0x02;
/// The subclass of Nokia's own function, whose data is Phonet messages (`crate::fbus::packets`) \[C: a 6230\].
pub const PHONET: u8 = 0xFE;
/// The subclass of OBEX's.
pub const OBEX: u8 = 0x0B;
/// The functional descriptor that names a function's interfaces.
const UNION: u8 = 0x06;

/// The device.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device {
    /// Its class.
    pub class: u8,
    /// Endpoint 0's packet size.
    pub packet: u8,
    /// Its maker's number.
    pub vendor: u16,
    /// Its own.
    pub product: u16,
    /// Its version, in BCD.
    pub version: u16,
    /// The numbers of its maker's, its own and its serial number's texts; 0 for none.
    pub texts: [u8; 3],
}

impl Device {
    /// The length of its descriptor.
    pub const LEN: u16 = 18;

    /// The device `b` describes.
    #[must_use]
    pub fn read(b: &[u8]) -> Option<Device> {
        let b: &[u8; Device::LEN as usize] = b.first_chunk()?;
        let word = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        (b[1] == kind::DEVICE).then(|| Device {
            class: b[4],
            packet: b[7],
            vendor: word(8),
            product: word(10),
            version: word(12),
            texts: [b[14], b[15], b[16]],
        })
    }
}

/// An endpoint.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Endpoint {
    /// Its address, [`TO_HOST`] in it for one to the PC.
    pub address: u8,
    /// Its transfers: 1 isochronous, 2 bulk, 3 interrupt.
    pub transfers: u8,
    /// Its packet size.
    pub packet: u16,
    /// The frames between two tries at an interrupt endpoint.
    pub interval: u8,
}

/// Bulk transfers.
pub const BULK: u8 = 2;
/// Interrupt transfers.
pub const INTERRUPT: u8 = 3;

/// An interface in one of its settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Interface {
    /// Its number.
    pub number: u8,
    /// The setting's.
    pub setting: u8,
    /// Its class.
    pub class: u8,
    /// Its subclass.
    pub subclass: u8,
    /// Its protocol.
    pub protocol: u8,
    /// The number of the text that names it; 0 for none.
    pub name: u8,
    /// The interfaces a union descriptor of its names: the controlling one, then the others.
    pub union: Vec<u8>,
    /// Its endpoints.
    pub endpoints: Vec<Endpoint>,
}

impl Interface {
    /// Its first endpoint of the kind `transfers`, to the PC or to the phone.
    #[must_use]
    pub fn endpoint(&self, transfers: u8, to_host: bool) -> Option<Endpoint> {
        self.endpoints
            .iter()
            .copied()
            .find(|e| e.transfers == transfers && (e.address & TO_HOST != 0) == to_host)
    }
}

/// A configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Configuration {
    /// Its number.
    pub number: u8,
    /// Its interfaces, each of their settings one.
    pub interfaces: Vec<Interface>,
}

/// A function of the phone's: a control interface and the interface its data goes through.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Function {
    /// The control interface.
    pub control: u8,
    /// Its interrupt endpoint, where it has one.
    pub notices: Option<Endpoint>,
    /// The data interface.
    pub data: u8,
    /// The setting of that with the two endpoints.
    pub setting: u8,
    /// The setting without them, where there is one: the function at rest.
    pub rest: Option<u8>,
    /// The endpoint to the PC.
    pub from_phone: Endpoint,
    /// The endpoint to the phone.
    pub to_phone: Endpoint,
    /// The number of the text that names it, its control interface's; 0 for none.
    pub name: u8,
}

impl Configuration {
    /// The length of its descriptor alone, which says how long the whole is.
    pub const HEAD: u16 = 9;

    /// The whole length a configuration's first [`Configuration::HEAD`] bytes give.
    #[must_use]
    pub fn whole(b: &[u8]) -> Option<u16> {
        let b: &[u8; Configuration::HEAD as usize] = b.first_chunk()?;
        (b[1] == kind::CONFIGURATION).then(|| u16::from_le_bytes([b[2], b[3]]))
    }

    /// The configuration `b` describes, with what stands behind it.
    #[must_use]
    pub fn read(b: &[u8]) -> Option<Configuration> {
        Configuration::whole(b)?;
        let mut c = Configuration {
            number: *b.get(5)?,
            interfaces: Vec::new(),
        };
        let mut rest = b;
        while let Some(&len) = rest.first() {
            let (d, after) = rest.split_at_checked(usize::from(len)).filter(|_| len >= 2)?;
            rest = after;
            match *d {
                [
                    _,
                    kind::INTERFACE,
                    number,
                    setting,
                    _,
                    class,
                    subclass,
                    protocol,
                    name,
                    ..,
                ] => {
                    c.interfaces.push(Interface {
                        number,
                        setting,
                        class,
                        subclass,
                        protocol,
                        name,
                        ..Interface::default()
                    });
                }
                [_, kind::ENDPOINT, address, transfers, low, high, interval, ..] => {
                    c.interfaces.last_mut()?.endpoints.push(Endpoint {
                        address,
                        transfers: transfers & 3,
                        packet: u16::from_le_bytes([low, high]) & 0x7FF,
                        interval,
                    });
                }
                [_, kind::FUNCTIONAL, UNION, ref of @ ..] => c.interfaces.last_mut()?.union = of.to_vec(),
                _ => {}
            }
        }
        Some(c)
    }

    /// The functions whose control interface is of the communications class and `subclass`, in the phone's order. One
    /// whose data interface isn't there, or has no pair of bulk endpoints, is left out.
    pub fn functions(&self, subclass: u8) -> impl Iterator<Item = Function> + '_ {
        self.interfaces
            .iter()
            .filter(move |i| i.class == COMMUNICATIONS && i.subclass == subclass && i.setting == 0)
            .filter_map(|control| {
                let data = *control.union.get(1)?;
                let mut settings = self.interfaces.iter().filter(|i| i.number == data);
                let rest = settings.clone().find(|i| i.endpoints.is_empty()).map(|i| i.setting);
                settings.find_map(|i| {
                    Some(Function {
                        control: control.number,
                        notices: control.endpoint(INTERRUPT, true),
                        data,
                        setting: i.setting,
                        rest,
                        from_phone: i.endpoint(BULK, true)?,
                        to_phone: i.endpoint(BULK, false)?,
                        name: control.name,
                    })
                })
            })
    }
}

/// The text a string descriptor holds.
#[must_use]
pub fn text(b: &[u8]) -> Option<String> {
    let (&[len, kind::STRING], _) = b.split_first_chunk()? else {
        return None;
    };
    let units = b.get(2..usize::from(len))?.chunks_exact(2);
    Some(
        char::decode_utf16(units.map(|u| u16::from_le_bytes([u[0], u[1]])))
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
    )
}
