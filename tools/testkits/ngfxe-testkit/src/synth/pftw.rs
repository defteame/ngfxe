// SPDX-License-Identifier: MPL-2.0

//! Family-A launcher overlays (PackageForTheWeb): `u32le L`, an `L`-byte obfuscated settings blob that decodes to
//! `SCG\x01` + `u32le cbCabinet` + …, then the MS-CAB. The obfuscation is the documented
//! `plain[i] = (~swap_nibbles(blob[i]) & 0xFF) ^ alphabet[i % 26]` (an algorithm constant). Validated by: 1,194/1,194
//! launchers classify by the structural rule "a valid CFHEADER at `overlay + 4 + L`", and all their blobs decode to
//! `SCG\x01` with the following cabinet's size at `+4`.

const KEY: &[u8; 26] = b"abcdefghijklmnopqrstuvwxyz";

fn swap_nibbles(b: u8) -> u8 {
    b.rotate_left(4)
}

/// Obfuscates a plain settings blob.
#[must_use]
pub fn obfuscate(plain: &[u8]) -> Vec<u8> {
    plain
        .iter()
        .enumerate()
        .map(|(i, &p)| swap_nibbles(!(p ^ KEY[i % KEY.len()])))
        .collect()
}

/// Recovers a plain settings blob.
#[must_use]
pub fn deobfuscate(blob: &[u8]) -> Vec<u8> {
    blob.iter()
        .enumerate()
        .map(|(i, &b)| !swap_nibbles(b) ^ KEY[i % KEY.len()])
        .collect()
}

/// A synthetic plain settings blob for a cabinet of `cb_cabinet` bytes: `SCG\x01`, the size, 12 unknown bytes
/// (zero), a UI string table, and the TLV tail with synthetic company, product and version strings.
#[must_use]
pub fn settings(cb_cabinet: u32) -> Vec<u8> {
    let mut p = b"SCG\x01".to_vec();
    p.extend_from_slice(&cb_cabinet.to_le_bytes());
    p.extend_from_slice(&[0u8; 12]);
    p.extend_from_slice(b"[Dialog1000]\r\n100=Welcome to the synthetic installer\r\n");
    let mut tlv = |tag: u8, value: &[u8]| {
        p.push(tag);
        p.extend_from_slice(&(value.len() as u16).to_le_bytes());
        p.extend_from_slice(value);
    };
    tlv(0x03, b"Synthetic Company");
    tlv(0x04, b"Synthetic Data Package");
    tlv(0x05, b"1.00");
    tlv(0x07, b"Disk1\\Setup.exe");
    p.push(0x94); // a one-byte option (tag >= 0x80: u8 tag, u8 value)
    p.push(0x01);
    p
}

/// The overlay: `u32le L` + the obfuscated settings blob + `cab`.
#[must_use]
pub fn overlay(cab: &[u8]) -> Vec<u8> {
    let blob = obfuscate(&settings(cab.len() as u32));
    let mut out = (blob.len() as u32).to_le_bytes().to_vec();
    out.extend(blob);
    out.extend_from_slice(cab);
    out
}

#[cfg(test)]
mod tests {
    use super::{deobfuscate, obfuscate, overlay, settings};

    #[test]
    fn the_blob_round_trips_and_names_the_cabinet_size() {
        let plain = settings(40_000);
        assert_eq!(deobfuscate(&obfuscate(&plain)), plain);
        let ov = overlay(&[0x4D; 100]);
        let l = u32::from_le_bytes(ov[..4].try_into().unwrap()) as usize;
        let plain = deobfuscate(&ov[4..4 + l]);
        assert_eq!(&plain[..4], b"SCG\x01");
        assert_eq!(u32::from_le_bytes(plain[4..8].try_into().unwrap()), 100);
        assert_eq!(ov.len(), 4 + l + 100);
    }
}
