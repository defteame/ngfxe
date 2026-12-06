// SPDX-License-Identifier: MPL-2.0

//! Records: the payload of `A2` and `B2` files, a stream from `5 + L` to exactly the end of the file. Every layout
//! below is measured. An unknown type is an error with its offset and the walk stops there, never a byte scan for the
//! next `0x14` (which desynchronises `decr.c` and `dct4.js`, and made retro-phone-tools allocate 215 MB on a TIKU
//! `0x2E` file).
//!
//! | type | layout | sums |
//! |---|---|---|
//! | `0x14` | `14 · u32be address · dchk · u24be len · hchk · payload` | `hchk = ones(+1..+8)`, `dchk = twos(payload)`; 1,272,192 records |
//! | `0x2E` | `2E · u8 device · u24be sector · dchk · u24be len · hchk · payload` (TriX's *writer* layout) | as `0x14`; 297,476 records |
//! | `0x25` | `25 · u8 n · text[n − 1] · hchk`, a Bluetooth version string | `hchk = ones(n, text)` |
//! | `0x26` | `26 · u32be bt_len · u32be bt_xor · hchk`, a Bluetooth image descriptor | `ones(+1..+8)`; the group's length and LE32 XOR |
//! | `0x21` | `21 · u32be bt_len · hchk`: 6 bytes, no payload (TriX and the prior parser read 16 and fail on 6650/6651/7600 `_bt`) | `ones(+1..+4)`; the group's length |
//! | `0x20` | `20 · u32be len · hchk · payload`, a Bluetooth chunk (unmapped) | `ones(+1..+4)` |
//! | `0x28` | `28 · u32 0 · dchk · u8 partition · u8 op · u32be len · 3 × 00 · hchk · payload` (zero-token Symbian disks; the length is `u32` at `+8`) | `hchk = ones(+1..+14)`, `dchk = twos(payload)` (ops 2 and 4 open) |
//! | `0x54` (`B2`) | `54 · 01 · block · hl − 5 · asic · device · index · u16be dchk · middle · u32be len @ hl − 9 · u32be address @ hl − 5 · hchk` | `hchk = ones(+1..hl − 2)`, `dchk = xor16_be(payload)` |
//! | `0x5D` (`B2`) | `5D · 01 · block · hl − 5` then a certificate: 20-byte field, 12-byte name, `asic · device · index @ +0x24`, `dchk @ +0x27`, `len @ +0x29`, `address @ +0x2D` (fixed offsets, or PAPUBKEYS desynchronises the file) | as `0x54`; the certificate itself is `Unverifiable` |
//!
//! A BB5 record's header fields are read here once ([`Body::Bb5Block`], [`Body::Bb5Cert`]): [`crate::bb5`] builds its
//! block headers from them, and reads only what no field holds, a certificate's key digest and name.

use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_bytes::endian::{be_u16, be_u24, be_u32};

use crate::bb5::Dev;
use crate::header::Kind;
use crate::sum::{ones, twos, xor16_be};

/// What a record says, by type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Body {
    /// `0x14`: flash data at an absolute CPU address.
    Flash {
        /// The address of the first payload byte.
        address: u32,
    },
    /// `0x2E`: a mass-memory sector image run.
    MassMemory {
        /// The device (0 or 1 measured).
        device: u8,
        /// The first sector (512-byte units).
        sector: u32,
    },
    /// `0x25`: a Bluetooth version string (the payload).
    BtVersion,
    /// `0x26`: a Bluetooth image's length and LE32 XOR.
    BtImage {
        /// The image length.
        bt_len: u32,
        /// The XOR of the image read as little-endian words.
        bt_xor: u32,
    },
    /// `0x21`: a Bluetooth image's length.
    BtAnnounce {
        /// The image length.
        bt_len: u32,
    },
    /// `0x20`: a Bluetooth chunk.
    BtChunk,
    /// `0x28`: a disk-partition record.
    Disk {
        /// The partition id.
        partition: u8,
        /// The operation (1 program; 2, 4 erase).
        op: u8,
    },
    /// `0x54`: a BB5 data block.
    Bb5Block {
        /// The block type (`0x17`, `0x2E`, `0x30`).
        block: u8,
        /// Where: the ASIC, the device and its index.
        dev: Dev,
        /// The file range of the body between the data sum and the length: `01` for a data block, an area's name or
        /// number for a block at an offset of one.
        middle: Range<u64>,
        /// The address.
        address: u32,
    },
    /// `0x5D`: a BB5 certificate record.
    Bb5Cert {
        /// The block type (`0x27` a partition's, `0x28` PAPUBKEYS).
        block: u8,
        /// Where: the ASIC, the device and its index.
        dev: Dev,
        /// The address (`FFFFFFFF` for PAPUBKEYS: not a flash address).
        address: u32,
    },
}

/// A stored sum and the sum computed over the bytes it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sum<T> {
    /// As stored.
    pub stored: T,
    /// As computed.
    pub computed: T,
}

impl<T: PartialEq> Sum<T> {
    /// Whether they agree.
    pub fn ok(&self) -> bool {
        self.stored == self.computed
    }
}

/// A record's data sum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataSum {
    /// None (Bluetooth records: the group's length and XOR check them).
    None,
    /// A two's-complement byte sum (`0x14`, `0x2E`, `0x28`).
    Twos(Sum<u8>),
    /// A BE16 XOR (`0x54`, `0x5D`).
    Xor16(Sum<u16>),
}

impl DataSum {
    /// `Some(ok)` when there is a sum.
    #[must_use]
    pub fn ok(&self) -> Option<bool> {
        match self {
            DataSum::None => None,
            DataSum::Twos(s) => Some(s.ok()),
            DataSum::Xor16(s) => Some(s.ok()),
        }
    }
}

/// One record.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Record {
    /// The type byte.
    pub ty: u8,
    /// The file offset of the type byte.
    pub at: u64,
    /// The header length (the whole record for `0x21`, `0x26`, `0x25`).
    pub header: u32,
    /// The payload's file range (empty for records without one).
    pub payload: Range<u64>,
    /// What it says.
    pub body: Body,
    /// The header sum.
    pub hsum: Sum<u8>,
    /// The data sum.
    pub dsum: DataSum,
}

impl Record {
    /// The payload length.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.payload.end.saturating_sub(self.payload.start)
    }

    /// Whether the payload is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The file offset just past the record.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.payload.end.max(self.at.saturating_add(u64::from(self.header)))
    }
}

/// Why a walk stopped before the end of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    /// An unknown record type for this container kind.
    Unknown {
        /// Where.
        at: u64,
        /// The type byte.
        ty: u8,
    },
    /// The record needs more bytes than the file has.
    Truncated {
        /// Where the record starts.
        at: u64,
        /// Bytes missing.
        needed: u64,
    },
    /// A header field holds an impossible value (a `0x25` length of 0, a BB5 header too short for its fields).
    Malformed {
        /// Where.
        at: u64,
    },
    /// More records than the limit allows.
    Limit {
        /// Where the walk stopped.
        at: u64,
    },
}

impl Stop {
    /// Where the walk stopped.
    #[must_use]
    pub const fn at(&self) -> u64 {
        match *self {
            Stop::Unknown { at, .. } | Stop::Truncated { at, .. } | Stop::Malformed { at } | Stop::Limit { at } => at,
        }
    }
}

/// A walk over the record stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    /// The records, in file order.
    pub records: Vec<Record>,
    /// Where the walk ended (the file length when it reached the end).
    pub end: u64,
    /// Why it stopped early, if it did.
    pub stop: Option<Stop>,
}

/// The record types a container kind carries.
#[must_use]
pub fn known(kind: Kind, ty: u8) -> bool {
    match kind {
        Kind::A2 => matches!(ty, 0x14 | 0x2E | 0x20 | 0x21 | 0x25 | 0x26 | 0x28),
        Kind::B2 => matches!(ty, 0x54 | 0x5D),
        _ => false,
    }
}

fn byte(data: &[u8], at: usize) -> Option<u8> {
    data.get(at).copied()
}

fn range_sum(data: &[u8], a: usize, b: usize) -> Option<u8> {
    data.get(a..b).map(ones)
}

/// What one record parse yields: the record, or why the walk stops.
enum Parsed {
    Ok(Record),
    Stop(Stop),
}

/// Offsets as `u64` from `usize` arithmetic that cannot overflow for in-memory data.
fn off(i: usize, add: usize) -> u64 {
    (i as u64).saturating_add(add as u64)
}

fn need(data: &[u8], i: usize, n: usize) -> Result<(), Stop> {
    let have = data.len().saturating_sub(i);
    if have >= n {
        Ok(())
    } else {
        Err(Stop::Truncated {
            at: i as u64,
            needed: (n.saturating_sub(have)) as u64,
        })
    }
}

fn payload(data: &[u8], i: usize, header: usize, len: u64) -> Result<Range<usize>, Stop> {
    let start = i.saturating_add(header);
    let len = usize::try_from(len).map_err(|_| Stop::Truncated {
        at: i as u64,
        needed: len,
    })?;
    let end = start.checked_add(len).ok_or(Stop::Truncated {
        at: i as u64,
        needed: len as u64,
    })?;
    if end > data.len() {
        return Err(Stop::Truncated {
            at: i as u64,
            needed: (end.saturating_sub(data.len())) as u64,
        });
    }
    Ok(start..end)
}

fn parse_one(data: &[u8], i: usize, kind: Kind) -> Parsed {
    let Some(ty) = byte(data, i) else {
        return Parsed::Stop(Stop::Truncated {
            at: i as u64,
            needed: 1,
        });
    };
    if !known(kind, ty) {
        return Parsed::Stop(Stop::Unknown { at: i as u64, ty });
    }
    match parse_known(data, i, ty) {
        Ok(r) => Parsed::Ok(r),
        Err(s) => Parsed::Stop(s),
    }
}

// One arm per measured layout, kept side by side with the table above.
fn parse_known(data: &[u8], i: usize, ty: u8) -> Result<Record, Stop> {
    let bad = Stop::Malformed { at: i as u64 };
    let at = i as u64;
    let rel = |k: usize| i.saturating_add(k);
    match ty {
        0x14 | 0x2E => {
            need(data, i, 10)?;
            let len = be_u24(data, rel(6)).ok_or(bad)?;
            let p = payload(data, i, 10, u64::from(len))?;
            let body = if ty == 0x14 {
                Body::Flash {
                    address: be_u32(data, rel(1)).ok_or(bad)?,
                }
            } else {
                Body::MassMemory {
                    device: byte(data, rel(1)).ok_or(bad)?,
                    sector: be_u24(data, rel(2)).ok_or(bad)?,
                }
            };
            Ok(Record {
                ty,
                at,
                header: 10,
                body,
                hsum: Sum {
                    stored: byte(data, rel(9)).ok_or(bad)?,
                    computed: range_sum(data, rel(1), rel(9)).ok_or(bad)?,
                },
                dsum: DataSum::Twos(Sum {
                    stored: byte(data, rel(5)).ok_or(bad)?,
                    computed: data.get(p.clone()).map(twos).ok_or(bad)?,
                }),
                payload: p.start as u64..p.end as u64,
            })
        }
        0x25 => {
            need(data, i, 2)?;
            let n = usize::from(byte(data, rel(1)).ok_or(bad)?);
            if n == 0 {
                return Err(bad);
            }
            let total = n.saturating_add(2);
            need(data, i, total)?;
            Ok(Record {
                ty,
                at,
                header: u32::try_from(total).map_err(|_| bad)?,
                payload: off(i, 2)..off(i, n.saturating_add(1)),
                body: Body::BtVersion,
                hsum: Sum {
                    stored: byte(data, rel(n.saturating_add(1))).ok_or(bad)?,
                    computed: range_sum(data, rel(1), rel(n.saturating_add(1))).ok_or(bad)?,
                },
                dsum: DataSum::None,
            })
        }
        0x26 => {
            need(data, i, 10)?;
            Ok(Record {
                ty,
                at,
                header: 10,
                payload: off(i, 10)..off(i, 10),
                body: Body::BtImage {
                    bt_len: be_u32(data, rel(1)).ok_or(bad)?,
                    bt_xor: be_u32(data, rel(5)).ok_or(bad)?,
                },
                hsum: Sum {
                    stored: byte(data, rel(9)).ok_or(bad)?,
                    computed: range_sum(data, rel(1), rel(9)).ok_or(bad)?,
                },
                dsum: DataSum::None,
            })
        }
        0x21 | 0x20 => {
            need(data, i, 6)?;
            let v = be_u32(data, rel(1)).ok_or(bad)?;
            let (p, body) = if ty == 0x21 {
                (i.saturating_add(6)..i.saturating_add(6), Body::BtAnnounce { bt_len: v })
            } else {
                (payload(data, i, 6, u64::from(v))?, Body::BtChunk)
            };
            Ok(Record {
                ty,
                at,
                header: 6,
                payload: p.start as u64..p.end as u64,
                body,
                hsum: Sum {
                    stored: byte(data, rel(5)).ok_or(bad)?,
                    computed: range_sum(data, rel(1), rel(5)).ok_or(bad)?,
                },
                dsum: DataSum::None,
            })
        }
        0x28 => {
            need(data, i, 16)?;
            let len = be_u32(data, rel(8)).ok_or(bad)?;
            let p = payload(data, i, 16, u64::from(len))?;
            Ok(Record {
                ty,
                at,
                header: 16,
                body: Body::Disk {
                    partition: byte(data, rel(6)).ok_or(bad)?,
                    op: byte(data, rel(7)).ok_or(bad)?,
                },
                hsum: Sum {
                    stored: byte(data, rel(15)).ok_or(bad)?,
                    computed: range_sum(data, rel(1), rel(15)).ok_or(bad)?,
                },
                dsum: DataSum::Twos(Sum {
                    stored: byte(data, rel(5)).ok_or(bad)?,
                    computed: data.get(p.clone()).map(twos).ok_or(bad)?,
                }),
                payload: p.start as u64..p.end as u64,
            })
        }
        0x54 | 0x5D => {
            need(data, i, 4)?;
            let hl = usize::from(byte(data, rel(3)).ok_or(bad)?).saturating_add(5);
            let min = if ty == 0x54 { 18 } else { 0x32 };
            if hl < min {
                return Err(bad);
            }
            need(data, i, hl)?;
            let block = byte(data, rel(2)).ok_or(bad)?;
            let dev = |k: usize| data.get(rel(k)..).and_then(Dev::of).ok_or(bad);
            let (len, body, dchk) = if ty == 0x54 {
                (
                    be_u32(data, rel(hl.saturating_sub(9))).ok_or(bad)?,
                    Body::Bb5Block {
                        block,
                        dev: dev(4)?,
                        middle: off(i, 9)..off(i, hl.saturating_sub(9)),
                        address: be_u32(data, rel(hl.saturating_sub(5))).ok_or(bad)?,
                    },
                    be_u16(data, rel(7)).ok_or(bad)?,
                )
            } else {
                (
                    be_u32(data, rel(0x29)).ok_or(bad)?,
                    Body::Bb5Cert {
                        block,
                        dev: dev(0x24)?,
                        address: be_u32(data, rel(0x2D)).ok_or(bad)?,
                    },
                    be_u16(data, rel(0x27)).ok_or(bad)?,
                )
            };
            let p = payload(data, i, hl, u64::from(len))?;
            Ok(Record {
                ty,
                at,
                header: u32::try_from(hl).map_err(|_| bad)?,
                body,
                hsum: Sum {
                    stored: byte(data, rel(hl.saturating_sub(1))).ok_or(bad)?,
                    computed: range_sum(data, rel(1), rel(hl.saturating_sub(1))).ok_or(bad)?,
                },
                dsum: DataSum::Xor16(Sum {
                    stored: dchk,
                    computed: data.get(p.clone()).map(xor16_be).ok_or(bad)?,
                }),
                payload: p.start as u64..p.end as u64,
            })
        }
        _ => Err(Stop::Unknown { at, ty }),
    }
}

/// Walks the records of a container of `kind` in `data` (the whole file) from `start` to the end, keeping at most
/// `max_records`.
#[must_use]
pub fn walk(data: &[u8], start: u64, kind: Kind, max_records: u64) -> Walk {
    let mut w = Walk::default();
    let Ok(mut i) = usize::try_from(start) else {
        w.end = start;
        return w;
    };
    while i < data.len() {
        if w.records.len() as u64 >= max_records {
            w.stop = Some(Stop::Limit { at: i as u64 });
            break;
        }
        match parse_one(data, i, kind) {
            Parsed::Ok(r) => {
                let next = usize::try_from(r.end()).unwrap_or(usize::MAX);
                if next <= i {
                    w.stop = Some(Stop::Malformed { at: i as u64 });
                    break;
                }
                w.records.push(r);
                i = next;
            }
            Parsed::Stop(s) => {
                w.stop = Some(s);
                break;
            }
        }
    }
    w.end = i as u64;
    w
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Body, DataSum, Stop, walk};
    use crate::bb5::Dev;
    use crate::header::Kind;
    use crate::sum::{ones, twos, xor16_be};

    fn r14(addr: u32, p: &[u8]) -> Vec<u8> {
        let mut h = alloc::vec![0x14];
        h.extend_from_slice(&addr.to_be_bytes());
        h.push(twos(p));
        h.extend_from_slice(&(p.len() as u32).to_be_bytes()[1..]);
        let c = ones(&h[1..9]);
        h.push(c);
        h.extend_from_slice(p);
        h
    }

    #[test]
    fn a_0x14_stream_walks_to_the_end_with_both_sums() {
        let mut d = r14(0x0100_0000, &[1, 2, 3]);
        d.extend(r14(0x0100_0003, &[]));
        let w = walk(&d, 0, Kind::A2, 100);
        assert_eq!((w.records.len(), w.end, w.stop), (2, d.len() as u64, None));
        let r = &w.records[0];
        assert_eq!(r.body, Body::Flash { address: 0x0100_0000 });
        assert!(r.hsum.ok() && r.dsum.ok() == Some(true));
        assert_eq!(r.payload, 10..13);
        d[12] ^= 1;
        assert_eq!(walk(&d, 0, Kind::A2, 100).records[0].dsum.ok(), Some(false));
    }

    #[test]
    fn bluetooth_disk_and_bb5_layouts() {
        let mut d = Vec::new();
        // 0x25 "22": n = 3 (two text bytes + the sum)
        d.extend_from_slice(&[0x25, 3, b'2', b'2', ones(&[3, b'2', b'2'])]);
        // 0x21 announces 4 bytes, 0x20 carries them
        let mut a = alloc::vec![0x21, 0, 0, 0, 4];
        a.push(ones(&a[1..5]));
        d.extend(a);
        let mut c = alloc::vec![0x20, 0, 0, 0, 4];
        c.push(ones(&c[1..5]));
        c.extend_from_slice(&[9, 8, 7, 6]);
        d.extend(c);
        // 0x28 with a u32 length at +8
        let p = [5u8, 5, 5];
        let mut r = alloc::vec![0x28, 0, 0, 0, 0, twos(&p), 0xF1, 1, 0, 0, 0, 3, 0, 0, 0];
        r.push(ones(&r[1..15]));
        r.extend_from_slice(&p);
        d.extend(r);
        let w = walk(&d, 0, Kind::A2, 100);
        assert_eq!(w.stop, None, "{w:?}");
        let tys: Vec<u8> = w.records.iter().map(|r| r.ty).collect();
        assert_eq!(tys, [0x25, 0x21, 0x20, 0x28]);
        assert!(w.records.iter().all(|r| r.hsum.ok()));
        assert_eq!(w.records[1].len(), 0, "0x21 has no payload");
        assert_eq!(w.records[3].body, Body::Disk { partition: 0xF1, op: 1 });
        // a BB5 0x54 with hl = 19: ASIC 1, device 2, index 3, the middle `01` at +9
        let pay = [0x12u8, 0x34, 0x56, 0x78];
        let mut b = alloc::vec![0x54, 0x01, 0x17, 14, 1, 2, 3];
        b.extend_from_slice(&xor16_be(&pay).to_be_bytes());
        b.extend_from_slice(&[1, 0, 0, 0, 4]);
        b.extend_from_slice(&0x1000_0000u32.to_be_bytes());
        b.push(ones(&b[1..18]));
        b.extend_from_slice(&pay);
        let w = walk(&b, 0, Kind::B2, 10);
        assert_eq!(w.stop, None, "{w:?}");
        assert!(matches!(w.records[0].dsum, DataSum::Xor16(s) if s.ok()));
        assert_eq!(
            w.records[0].body,
            Body::Bb5Block {
                block: 0x17,
                dev: Dev {
                    asic: 1,
                    device: 2,
                    index: 3
                },
                middle: 9..10,
                address: 0x1000_0000
            }
        );
        assert_eq!(w.records[0].len(), 4);
    }

    #[test]
    fn unknown_types_stop_at_their_offset_and_truncation_is_reported() {
        let mut d = r14(0x0100_0000, &[1, 2]);
        d.extend_from_slice(&[0x6B, 1, 2, 3]);
        let w = walk(&d, 0, Kind::A2, 100);
        assert_eq!(w.stop, Some(Stop::Unknown { at: 12, ty: 0x6B }));
        assert_eq!(w.records.len(), 1);
        let t = r14(0x0100_0000, &[1, 2, 3, 4]);
        let w = walk(&t[..11], 0, Kind::A2, 100);
        assert!(matches!(w.stop, Some(Stop::Truncated { at: 0, needed: 3 })));
        assert_eq!(walk(&t, 0, Kind::B2, 100).stop, Some(Stop::Unknown { at: 0, ty: 0x14 }));
        let w = walk(&[0x25, 0], 0, Kind::A2, 100);
        assert_eq!(w.stop, Some(Stop::Malformed { at: 0 }));
        let many: Vec<u8> = (0..5).flat_map(|_| r14(0, &[])).collect();
        assert_eq!(walk(&many, 0, Kind::A2, 3).stop, Some(Stop::Limit { at: 30 }));
    }
}
