// SPDX-License-Identifier: MPL-2.0

//! The SN-UNITDATA PDU header of SNDCP's unacknowledged mode (3GPP TS 44.065 §7.2, figure 19), read and written.
//! Written from the specification.
//!
//! ```text
//! octet 1   X F T M NSAPI(4)          X spare, F first segment, T 1 = SN-UNITDATA, M more segments
//! octet 2   DCOMP(4) PCOMP(4)         only when F = 1
//! octet 3   segment(4) N-PDU(11..8)   N-PDU number, unacknowledged mode: 12 bits
//! octet 4   N-PDU(7..0)
//! ```
//!
//! The handsets send no SNDCP XID and compress nothing (\[C\]): DCOMP and PCOMP are 0 in every PDU, both ways.

/// The header of an SN-UNITDATA PDU, and where its data starts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct UnitHeader {
    /// First segment of its N-PDU.
    pub first: bool,
    /// More segments follow.
    pub more: bool,
    /// The NSAPI.
    pub nsapi: u8,
    /// DCOMP, data compression (first segment only, else 0).
    pub dcomp: u8,
    /// PCOMP, protocol control information compression (first segment only, else 0).
    pub pcomp: u8,
    /// The segment number, 0..15.
    pub segment: u8,
    /// The N-PDU number, 0..4095.
    pub npdu: u16,
    /// The data's offset in the PDU.
    pub data_at: usize,
}

/// Reads an SN-UNITDATA PDU header; `None` for an SN-DATA PDU (T = 0, acknowledged mode) or a PDU cut short.
#[must_use]
pub fn parse_unitdata(p: &[u8]) -> Option<UnitHeader> {
    let &o1 = p.first()?;
    if o1 & 0x20 == 0 {
        return None;
    }
    let first = o1 & 0x40 != 0;
    let mut h = UnitHeader {
        first,
        more: o1 & 0x10 != 0,
        nsapi: o1 & 0x0F,
        ..UnitHeader::default()
    };
    let mut k = 1usize;
    if first {
        let o2 = *p.get(1)?;
        h.dcomp = o2 >> 4;
        h.pcomp = o2 & 0x0F;
        k = 2;
    }
    let (o3, o4) = (*p.get(k)?, *p.get(k + 1)?);
    h.segment = o3 >> 4;
    h.npdu = u16::from(o3 & 0x0F) << 8 | u16::from(o4);
    h.data_at = k + 2;
    Some(h)
}

/// Writes the SN-UNITDATA PDU header for `h` (ignoring `data_at`) into `out`; returns its length, 3 or 4.
pub fn write_unitdata(h: &UnitHeader, out: &mut [u8]) -> usize {
    let mut k = 0usize;
    out[k] = 0x20 | if h.first { 0x40 } else { 0 } | if h.more { 0x10 } else { 0 } | (h.nsapi & 0x0F);
    k += 1;
    if h.first {
        out[k] = (h.dcomp & 0x0F) << 4 | (h.pcomp & 0x0F);
        k += 1;
    }
    out[k] = (h.segment & 0x0F) << 4 | ((h.npdu >> 8) & 0x0F) as u8;
    out[k + 1] = h.npdu as u8;
    k + 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handsets_first_pdu_reads() {
        // RH-20 04.08's first N-PDU: one segment, NSAPI 5, no compression, N-PDU 0, IPv4
        let p = [0x65, 0x00, 0x00, 0x00, 0x45, 0x00];
        let h = parse_unitdata(&p).unwrap();
        assert!(h.first && !h.more);
        assert_eq!(
            (h.nsapi, h.dcomp, h.pcomp, h.segment, h.npdu, h.data_at),
            (5, 0, 0, 0, 0, 4)
        );
        let mut out = [0u8; 4];
        assert_eq!(write_unitdata(&h, &mut out), 4);
        assert_eq!(out, p[..4]);
    }

    #[test]
    fn a_later_segment_has_no_compression_octet() {
        let h = UnitHeader {
            first: false,
            more: true,
            nsapi: 7,
            segment: 2,
            npdu: 0xABC,
            ..UnitHeader::default()
        };
        let mut out = [0u8; 4];
        assert_eq!(write_unitdata(&h, &mut out), 3);
        assert_eq!(&out[..3], &[0x37, 0x2A, 0xBC]);
        let r = parse_unitdata(&out[..3]).unwrap();
        assert_eq!(r, UnitHeader { data_at: 3, ..h });
        assert!(parse_unitdata(&[0x45, 0, 0]).is_none(), "SN-DATA");
        assert!(parse_unitdata(&[0x65, 0, 0]).is_none(), "cut short");
    }
}
