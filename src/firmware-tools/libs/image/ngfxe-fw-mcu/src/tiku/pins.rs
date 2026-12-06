// SPDX-License-Identifier: MPL-2.0

//! The pin table of a decrypted TIKU image: for every line the software drives by number (the GenIO lines of PUP, the
//! lines of UIF's two ports, the two GPIO banks'), the port whose registers drive it and its bit.
//!
//! Its shape \[C:fw: the 6230's 03.14, 04.28, 04.44 and 05.50; the boot block's pin accessor\]: one row of two words a
//! pin, indexed by the pin's number: a pointer to its port's register set, then four bytes (the line's number in its
//! port, its bit in the port's registers, and a halfword of attributes the accessor tests: its bits 4–7 the line's
//! active level, its bits 8–11 the uses the line allows \[D: by how the accessor compares them\]). A port's register
//! set is [`PORT_REGISTERS`] words, each a device address or zero. The accessor bounds the pin number at one more than
//! the rows found: its last row names a port of no registers, and is not a line.
//!
//! Found as the longest run of at least [`MIN_PINS`] rows whose pointer lies in the image and leads to a device
//! address, whose line and bit are under 32. On the four builds read: 110 rows, 7 ports (16, 16 and 2 GenIO lines, 6
//! and 6 of UIF, 32 and 32 GPIO lines) \[C:fw\].

use alloc::vec::Vec;

use super::chip::is_device;
use super::{Le, longest_run};

/// The fewest rows a pin table needs.
pub const MIN_PINS: usize = 32;
/// The words of a port's register set.
pub const PORT_REGISTERS: usize = 6;

/// A port: the register set its pins' rows point to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Port {
    /// The image offset of its register set.
    pub at: u32,
    /// Its registers, in the set's order (zero where it has none).
    pub registers: [u32; PORT_REGISTERS],
}

/// A pin: its port and its place there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pin {
    /// Its port's index in [`PinTable::ports`].
    pub port: u8,
    /// Its line's number in its port.
    pub line: u8,
    /// Its bit in the port's registers.
    pub bit: u8,
    /// The attributes the accessor tests.
    pub flags: u16,
}

/// The pin table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinTable {
    /// The image offset of its first row.
    pub at: u32,
    /// Its ports, in the order the rows first name them.
    pub ports: Vec<Port>,
    /// Its rows, by pin number.
    pub pins: Vec<Pin>,
}

/// The register set at image offset `p`, when its first word is a device address and every other a device address
/// or zero.
fn port_at(le: &Le<'_>, p: u32) -> Option<[u32; PORT_REGISTERS]> {
    let mut regs = [0u32; PORT_REGISTERS];
    for (k, r) in regs.iter_mut().enumerate() {
        *r = le.u32((p as usize).checked_add(k.checked_mul(4)?)?)?;
    }
    let first = regs.first().copied().unwrap_or(0);
    (p & 3 == 0 && is_device(first) && regs.iter().all(|r| *r == 0 || is_device(*r))).then_some(regs)
}

/// The pin table.
#[must_use]
pub fn pins(image: &[u8]) -> Option<PinTable> {
    let le = Le(image);
    let n = le.words();
    let row = |i: usize| -> Option<(u32, [u8; 4])> {
        let (p, w) = (le.w(i)?, le.w(i.checked_add(1)?)?);
        let b = w.to_le_bytes();
        let (line, bit) = (b.first().copied()?, b.get(1).copied()?);
        (line < 32 && bit < 32 && port_at(&le, p).is_some()).then_some((p, b))
    };
    let (first, rows) = longest_run(n, 2, 1, MIN_PINS, |i| row(i).is_some(), |_| true)?;
    let mut ports: Vec<Port> = Vec::new();
    let mut pins = Vec::new();
    for k in 0..rows {
        let (p, b) = row(first.saturating_add(k.saturating_mul(2)))?;
        let port = match ports.iter().position(|x| x.at == p) {
            Some(x) => x,
            None => {
                ports.push(Port {
                    at: p,
                    registers: port_at(&le, p)?,
                });
                ports.len().saturating_sub(1)
            }
        };
        let [line, bit, f0, f1] = b;
        pins.push(Pin {
            port: u8::try_from(port).ok()?,
            line,
            bit,
            flags: u16::from_le_bytes([f0, f1]),
        });
    }
    Some(PinTable {
        at: u32::try_from(first.saturating_mul(4)).ok()?,
        ports,
        pins,
    })
}
