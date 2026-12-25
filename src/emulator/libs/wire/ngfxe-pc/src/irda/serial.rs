// SPDX-License-Identifier: MPL-2.0

//! A serial line over infrared (IrCOMM 1.0, the cooked 9-wire service): how a computer reaches the phone's modem.
//!
//! The service runs on Tiny TP. Each packet starts with the length of its control parameters, one octet, then come the
//! parameters and the line's bytes. A parameter is its identifier, its length and its value, the highest octet first.

use alloc::vec;
use alloc::vec::Vec;

/// The class a phone's IAS names the service by.
pub const CLASS: &str = "IrDA:IrCOMM";

/// The service type: here the nine-wire line, cooked.
const SERVICE_TYPE: u8 = 0x00;
/// [`SERVICE_TYPE`]'s nine wires.
const NINE_WIRE: u8 = 0x04;
/// The line's speed, in bit/s.
const DATA_RATE: u8 = 0x10;
/// The bits of a character.
const DATA_FORMAT: u8 = 0x11;
/// [`DATA_FORMAT`]'s eight data bits, no parity, one stop bit.
const EIGHT_N_ONE: u8 = 0x03;
/// Which flow control the line uses: here none, Tiny TP's credit does it.
const FLOW_CONTROL: u8 = 0x12;
/// The computer's own wires and which of them changed.
const DTE_LINES: u8 = 0x20;
/// [`DTE_LINES`]: DTR and RTS on, both changed.
const DTR_RTS_ON: u8 = 0x0F;

/// The first packet a computer sends: what line it wants, and that it is ready.
#[must_use]
pub fn opening() -> Vec<u8> {
    let mut v = vec![0, SERVICE_TYPE, 1, NINE_WIRE, DATA_RATE, 4];
    v.extend_from_slice(&115_200u32.to_be_bytes());
    v.extend_from_slice(&[DATA_FORMAT, 1, EIGHT_N_ONE, FLOW_CONTROL, 1, 0]);
    v.extend_from_slice(&[DTE_LINES, 1, DTR_RTS_ON]);
    v[0] = (v.len() - 1) as u8;
    v
}

/// The line's bytes `data` as a packet without parameters.
#[must_use]
pub fn packet(data: &[u8]) -> Vec<u8> {
    let mut v = vec![0];
    v.extend_from_slice(data);
    v
}

/// The line's bytes in `packet`, behind its parameters; none when the parameters reach past its end.
#[must_use]
pub fn data(packet: &[u8]) -> &[u8] {
    packet
        .split_first()
        .and_then(|(&n, rest)| rest.get(usize::from(n)..))
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opening_packet_is_all_parameters() {
        let p = opening();
        assert_eq!(
            p,
            [
                0x12, 0x00, 1, 0x04, 0x10, 4, 0x00, 0x01, 0xC2, 0x00, 0x11, 1, 0x03, 0x12, 1, 0x00, 0x20, 1, 0x0F
            ]
        );
        assert_eq!(data(&p), b"");
    }

    #[test]
    fn the_lines_bytes_lie_behind_the_parameters() {
        assert_eq!(packet(b"AT\r"), b"\x00AT\r");
        assert_eq!(data(b"\x00OK\r\n"), b"OK\r\n");
        // the phone's wires (0x21), then its answer
        assert_eq!(data(b"\x03\x21\x01\xB0\r\nOK\r\n"), b"\r\nOK\r\n");
        assert_eq!(data(b"\x05\x21\x01"), b"", "the parameters are cut short");
        assert_eq!(data(b""), b"");
    }
}
