// SPDX-License-Identifier: MPL-2.0

//! The canonical MDI transcript: the records that cross the mailbox on the DSP's side — each m2d record as the DSP
//! takes it, each d2m record as the DSP posts it — with the tick it happened at, whatever implementation is behind the
//! MDI.
//!
//! An [`Entry`] borrows its record's bytes, so writing a transcript allocates nothing per record unless its sink keeps
//! them ([`Transcript`] does). Its [`Display`](core::fmt::Display) is the line the HLE prints
//! under `--dsp-log`, byte for byte:
//!
//! ```text
//! DSP m2d @10842955 F2/03 len=6 obj=01<-31: 00 00
//! ```
//!
//! The direction, `@` and the tick, the resource and message id, the header's length field, the receiving and sending
//! objects, then every byte from the tenth on. A record shorter than ten bytes displays as the empty string.
//!
//! **Beside the records**, a transcript written in LLE mode carries the DSP's own writes of the registers the MCU sees
//! (the CTSI's, RET, DSPGPTR and SSSR/SSCR among them, and DSPMIF's) and the MDI interrupts `MdiIrq` raised from what
//! the DSP did ([`TranscriptSink::reg_write`], [`TranscriptSink::irq`]), each with its tick, so they can be applied
//! again through the DSP-master register path. Its file is [`crate::mdit`].

use alloc::vec::Vec;
use core::fmt;

use crate::isi;

/// Which way a record crossed.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Dir {
    /// MCU → DSP: taken by the DSP.
    M2d,
    /// DSP → MCU: posted by the DSP.
    D2m,
}

impl Dir {
    /// Its word in the log line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Dir::M2d => "m2d",
            Dir::D2m => "d2m",
        }
    }
}

/// One record crossing the mailbox.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Entry<'a> {
    /// Which way.
    pub dir: Dir,
    /// The machine tick (the machine's `now` when the DSP took or posted it).
    pub at: u64,
    /// The record as it crossed.
    pub bytes: &'a [u8],
}

impl Entry<'_> {
    /// The byte at `i`, or 0 past the end.
    fn b(&self, i: usize) -> u8 {
        self.bytes.get(i).copied().unwrap_or(0)
    }

    /// The resource.
    #[must_use]
    pub fn resource(&self) -> u8 {
        self.b(isi::OFF_RESOURCE)
    }

    /// The message id.
    #[must_use]
    pub fn msg_id(&self) -> u8 {
        self.b(isi::OFF_MSG_ID)
    }

    /// The receiving object.
    #[must_use]
    pub fn recv_obj(&self) -> u8 {
        self.b(isi::OFF_RECV_OBJ)
    }

    /// The sending object.
    #[must_use]
    pub fn send_obj(&self) -> u8 {
        self.b(isi::OFF_SEND_OBJ)
    }

    /// The header's length field.
    #[must_use]
    pub fn len_field(&self) -> u16 {
        u16::from_be_bytes([self.b(isi::OFF_LEN_HI), self.b(isi::OFF_LEN_LO)])
    }
}

impl fmt::Display for Entry<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.bytes.len() < 10 {
            return Ok(());
        }
        write!(
            f,
            "DSP {} @{} {:02X}/{:02X} len={} obj={:02X}<-{:02X}:",
            self.dir.name(),
            self.at,
            self.resource(),
            self.msg_id(),
            self.len_field(),
            self.recv_obj(),
            self.send_obj()
        )?;
        for b in &self.bytes[10..] {
            write!(f, " {b:02X}")?;
        }
        Ok(())
    }
}

/// Where a transcript goes: an instrument, a comparator, a file writer in a host crate.
pub trait TranscriptSink {
    /// A record crossed.
    fn entry(&mut self, e: &Entry<'_>);
    /// The MCU moved a cursor the DSP owns (its ring reset, `hw_mdi_reset`), at `at`: whatever the DSP had not yet
    /// taken is gone, and the tap resynchronised.
    fn wipe(&mut self, dir: Dir, at: u64) {
        let _ = (dir, at);
    }
    /// A DSP-side cursor moved by other than a whole number of records: the tap could not decode it and
    /// resynchronised.
    fn desync(&mut self, dir: Dir, at: u64, from: u16, to: u16) {
        let _ = (dir, at, from, to);
    }
    /// The DSP wrote `value` to the register the MCU sees at byte `addr` (its own address in the MCU's map: on the
    /// RHEA bus, `o = 2p`), at `at`.
    fn reg_write(&mut self, at: u64, addr: u32, value: u16) {
        let _ = (at, addr, value);
    }
    /// The MDI's interrupt logic raised the MCU's source `net` from what the DSP did, at `at`.
    fn irq(&mut self, at: u64, net: u16) {
        let _ = (at, net);
    }
}

/// One owned transcript entry.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Record {
    /// Which way.
    pub dir: Dir,
    /// The machine tick.
    pub at: u64,
    /// The record's bytes.
    pub bytes: Vec<u8>,
}

impl Record {
    /// Borrowed as an [`Entry`].
    #[must_use]
    pub fn as_entry(&self) -> Entry<'_> {
        Entry {
            dir: self.dir,
            at: self.at,
            bytes: &self.bytes,
        }
    }
}

/// What a [`Transcript`] holds, in order.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Item {
    /// A record.
    Record(Record),
    /// A ring reset ([`TranscriptSink::wipe`]).
    Wipe {
        /// The ring.
        dir: Dir,
        /// When.
        at: u64,
    },
    /// A resynchronisation ([`TranscriptSink::desync`]).
    Desync {
        /// The ring.
        dir: Dir,
        /// When.
        at: u64,
        /// The cursor the tap stood at.
        from: u16,
        /// The cursor it found.
        to: u16,
    },
    /// The DSP's write of a register the MCU sees ([`TranscriptSink::reg_write`]).
    RegWrite {
        /// When.
        at: u64,
        /// The register's MCU byte.
        addr: u32,
        /// The value.
        value: u16,
    },
    /// An MDI interrupt raised from what the DSP did ([`TranscriptSink::irq`]).
    Irq {
        /// When.
        at: u64,
        /// The MCU's source.
        net: u16,
    },
}

/// A transcript in memory: the sink an instrument or a test keeps.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Transcript {
    /// Everything, in order.
    pub items: Vec<Item>,
}

impl Transcript {
    /// Empty.
    #[must_use]
    pub const fn new() -> Transcript {
        Transcript { items: Vec::new() }
    }

    /// The records alone, in order.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.items.iter().filter_map(|i| match i {
            Item::Record(r) => Some(r),
            _ => None,
        })
    }
}

impl TranscriptSink for Transcript {
    fn entry(&mut self, e: &Entry<'_>) {
        self.items.push(Item::Record(Record {
            dir: e.dir,
            at: e.at,
            bytes: e.bytes.to_vec(),
        }));
    }
    fn wipe(&mut self, dir: Dir, at: u64) {
        self.items.push(Item::Wipe { dir, at });
    }
    fn desync(&mut self, dir: Dir, at: u64, from: u16, to: u16) {
        self.items.push(Item::Desync { dir, at, from, to });
    }
    fn reg_write(&mut self, at: u64, addr: u32, value: u16) {
        self.items.push(Item::RegWrite { at, addr, value });
    }
    fn irq(&mut self, at: u64, net: u16) {
        self.items.push(Item::Irq { at, net });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::ToString;

    #[test]
    fn the_line_is_the_log_line() {
        // measured: a `--dsp-log` run on the 04.08 die, the first record the DSP takes
        let rec = [0x12, 0x7C, 0x00, 0xF2, 0x00, 0x06, 0x01, 0x31, 0x00, 0x03, 0x00, 0x00];
        let e = Entry {
            dir: Dir::M2d,
            at: 10_842_955,
            bytes: &rec,
        };
        assert_eq!(format!("{e}"), "DSP m2d @10842955 F2/03 len=6 obj=01<-31: 00 00");
        // the announcement: no payload, the colon ends the line
        let hello = [0x12, 0x00, 0x7C, 0xDA, 0x00, 0x04, 0x00, 0x00, 0x00, 0x01];
        let e = Entry {
            dir: Dir::D2m,
            at: 10_475_455,
            bytes: &hello,
        };
        assert_eq!(e.to_string(), "DSP d2m @10475455 DA/01 len=4 obj=00<-00:");
        // shorter than a header: nothing is printed
        let e = Entry {
            dir: Dir::D2m,
            at: 1,
            bytes: &hello[..9],
        };
        assert_eq!(e.to_string(), "");
    }
}
