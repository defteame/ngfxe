// SPDX-License-Identifier: MPL-2.0

//! The ISA tap: every PhoNet frame between a Symbian OS and the cellular software beside it, captured where it crosses
//! at the two entries the image's own tables name ([`IsaTap`]).
//!
//! The entries are two landmarks ([`DOWN`], [`UP`]), resolved by the tools from the ROM's directory and its image
//! headers, never by address: down, Symbian to the cellular software, is called with the frame as an EKA1 8-bit
//! descriptor in `r1` ([`descriptor`]); up, the cellular software to Symbian, with the raw frame in `r0`. A frame is
//! PhoNet's: media, receiver and sender devices, resource, its length little-endian at `+4` counting from `+6`, receiver
//! and sender objects, transaction, message, data \[C:fw: the 7610's cellular software reads the length so, its senders
//! from 30 sites\].
//!
//! The capture is the panic interception's way ([`crate::panic`]): before the instruction at either entry the node hands
//! the registers over, and the frame is read through peeks ([`GuestPeek`], here through the core's tables: no device,
//! no counter, no trace), so the tap cannot perturb what it logs. Each frame's line ([`Frame::line`]) is the node's to
//! print (stdout, not under `--quiet`); the counts and the first [`LOG_LEN`] frames are the run's, not state.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

use crate::landmarks::Landmarks;
use crate::panic::GuestPeek;

/// The landmark naming the down entry.
pub const DOWN: &str = "isa_down";
/// The landmark naming the up entry.
pub const UP: &str = "isa_up";
/// The most bytes of a frame read and printed.
pub const FRAME_MAX: usize = 256;
/// How many frames the tap keeps.
pub const LOG_LEN: usize = 256;

/// A crossing's direction.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Way {
    /// Symbian to the cellular software.
    Down,
    /// The cellular software to Symbian.
    Up,
}

impl Way {
    /// Its word in a line.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Way::Down => "down",
            Way::Up => "up",
        }
    }
}

/// One frame captured.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Frame {
    /// Its direction.
    pub way: Way,
    /// The node's tick.
    pub tick: u64,
    /// Its bytes, at most [`FRAME_MAX`], as many as its length gives; empty when it could not be read.
    pub bytes: Vec<u8>,
    /// Why it was not read whole, when it was not.
    pub short: Option<&'static str>,
}

impl Frame {
    /// The frame's line: `ISA  down @tick res 0x15 len 14 dev 0x00<-0x00 obj 0x00<-0x20 tid 0x01 msg 0xC0: 00 …` (its
    /// header's fields, then its bytes), a short frame's reason last in brackets.
    #[must_use]
    pub fn line(&self) -> String {
        let b = &self.bytes;
        let at = |k: usize| b.get(k).copied().unwrap_or(0);
        let mut s = format!("ISA  {:<4} @{}", self.way.word(), self.tick);
        if b.len() >= 10 {
            let _ = write!(
                s,
                " res 0x{:02X} len {} dev 0x{:02X}<-0x{:02X} obj 0x{:02X}<-0x{:02X} tid 0x{:02X} msg 0x{:02X}:",
                at(3),
                u16::from_le_bytes([at(4), at(5)]),
                at(1),
                at(2),
                at(6),
                at(7),
                at(8),
                at(9)
            );
        }
        for x in b {
            let _ = write!(s, " {x:02X}");
        }
        if let Some(why) = self.short {
            let _ = write!(s, " [{why}]");
        }
        s
    }
}

/// The word at `va`, little-endian, through `peek`.
fn peek32(peek: &dyn GuestPeek, va: u32) -> Option<u32> {
    let mut w = [0u8; 4];
    for (k, b) in (0u32..).zip(w.iter_mut()) {
        *b = peek.peek8(va.checked_add(k)?)?;
    }
    Some(u32::from_le_bytes(w))
}

/// `len` bytes at `va` through `peek`; `None` at the first one nothing maps.
fn peek_bytes(peek: &dyn GuestPeek, va: u32, len: usize) -> Option<Vec<u8>> {
    (0..len)
        .map(|k| peek.peek8(va.checked_add(u32::try_from(k).ok()?)?))
        .collect()
}

/// Where an EKA1 8-bit descriptor's data lies and how long it is: its first word's top nibble is its type, its low 28
/// bits its length; types 0 to 4 keep the data at `+4`, at the pointer at `+4`, at the pointer at `+8`, at `+8`, and at
/// `+4` of the buffer the pointer at `+8` names (`TBufC8`, `TPtrC8`, `TPtr8`, `TBuf8`, a `TPtr8` over a `TBufC8`) \[C:fw:
/// the 7610's EUser decodes them so, its accessor at `0x5038A60C` on 4.0421.4; R: the SDK's descriptor types\]. `None`
/// for another type or a word nothing maps.
#[must_use]
pub fn descriptor(peek: &dyn GuestPeek, at: u32) -> Option<(u32, u32)> {
    let head = peek32(peek, at)?;
    let len = head & 0x0FFF_FFFF;
    let data = match head >> 28 {
        0 => at.checked_add(4)?,
        1 => peek32(peek, at.checked_add(4)?)?,
        2 => peek32(peek, at.checked_add(8)?)?,
        3 => at.checked_add(8)?,
        4 => peek32(peek, at.checked_add(8)?)?.checked_add(4)?,
        _ => return None,
    };
    Some((data, len))
}

/// The tap: its two entries, the frames counted and the first [`LOG_LEN`] kept.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct IsaTap {
    /// The down entry.
    pub down: u32,
    /// The up entry.
    pub up: u32,
    /// Frames down, then up.
    pub frames: [u64; 2],
    /// The first frames.
    pub log: Vec<Frame>,
}

impl IsaTap {
    /// The tap at the entries `l` names ([`DOWN`], [`UP`]), each even (a Thumb entry's bit 0 dropped); `None` unless
    /// both resolved.
    #[must_use]
    pub fn of(l: &Landmarks) -> Option<IsaTap> {
        Some(IsaTap {
            down: l.value(DOWN)? & !1,
            up: l.value(UP)? & !1,
            frames: [0; 2],
            log: Vec::new(),
        })
    }

    /// The direction whose entry is at `pc`, if either is.
    #[must_use]
    pub const fn at(&self, pc: u32) -> Option<Way> {
        if pc == self.down {
            Some(Way::Down)
        } else if pc == self.up {
            Some(Way::Up)
        } else {
            None
        }
    }

    /// The frame crossing at `pc`, before its instruction, `regs` the core's `r0` to `r15` there, read through `peek`:
    /// counted, kept while the log has room, and its line returned; `None` off the two entries.
    pub fn capture(&mut self, pc: u32, regs: &[u32; 16], tick: u64, peek: &dyn GuestPeek) -> Option<String> {
        let way = self.at(pc)?;
        let located = match way {
            Way::Down => descriptor(peek, regs[1]).ok_or("its descriptor unread"),
            Way::Up => peek_bytes(peek, regs[0], 6)
                .and_then(|h| Some((regs[0], u32::from(u16::from_le_bytes([*h.get(4)?, *h.get(5)?])) + 6)))
                .ok_or("its header unread"),
        };
        let (bytes, short) = match located {
            Err(why) => (Vec::new(), Some(why)),
            Ok((data, len)) => {
                let want = usize::try_from(len).unwrap_or(usize::MAX).min(FRAME_MAX);
                match peek_bytes(peek, data, want) {
                    Some(b) if (want as u64) < u64::from(len) => (b, Some("cut")),
                    Some(b) => (b, None),
                    None => (Vec::new(), Some("its bytes unread")),
                }
            }
        };
        let f = Frame {
            way,
            tick,
            bytes,
            short,
        };
        let k = usize::from(way == Way::Up);
        if let Some(n) = self.frames.get_mut(k) {
            *n = n.wrapping_add(1);
        }
        let line = f.line();
        if self.log.len() < LOG_LEN {
            self.log.push(f);
        }
        Some(line)
    }

    /// The tap's report line: its entries and its counts.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "isa       down 0x{:08X}, up 0x{:08X}: {} frames down, {} up",
            self.down, self.up, self.frames[0], self.frames[1]
        )
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::landmarks::Landmark;

    /// Guest memory of bytes at addresses.
    struct Mem(Vec<(u32, Vec<u8>)>);

    impl GuestPeek for Mem {
        fn peek8(&self, addr: u32) -> Option<u8> {
            self.0.iter().find_map(|(base, b)| {
                let off = usize::try_from(addr.checked_sub(*base)?).ok()?;
                b.get(off).copied()
            })
        }
    }

    fn word(v: u32) -> Vec<u8> {
        v.to_le_bytes().to_vec()
    }

    /// A PhoNet frame of `n` data bytes: its length `6 + 4 + n - 6`.
    fn frame(n: usize) -> Vec<u8> {
        let len = (4 + n) as u16;
        let mut f = vec![0x1B, 0x00, 0x00, 0x15];
        f.extend(len.to_le_bytes());
        f.extend([0x00, 0x20, 0x01, 0xC0]);
        f.extend((0..n).map(|k| k as u8));
        f
    }

    fn tap() -> IsaTap {
        let l = Landmarks {
            entries: vec![
                Landmark {
                    name: DOWN.into(),
                    value: Some(0x5289_8FDC),
                },
                Landmark {
                    name: UP.into(),
                    value: Some(0x5042_6E75),
                },
            ],
        };
        IsaTap::of(&l).expect("both resolved")
    }

    /// Each of the five descriptor types places its data as EUser's accessor does; another type is refused.
    #[test]
    fn the_five_descriptor_types_place_their_data() {
        let len = |t: u32| (t << 28) | 14;
        let mem = Mem(vec![
            (0x1000, [word(len(0)), vec![0xAA; 4]].concat()),
            (0x1100, [word(len(1)), word(0x4000)].concat()),
            (0x1200, [word(len(2)), word(32), word(0x4000)].concat()),
            (0x1300, [word(len(3)), word(32), vec![0xBB; 4]].concat()),
            (0x1400, [word(len(4)), word(32), word(0x5000)].concat()),
            (0x1500, word(len(5))),
        ]);
        assert_eq!(descriptor(&mem, 0x1000), Some((0x1004, 14)));
        assert_eq!(descriptor(&mem, 0x1100), Some((0x4000, 14)));
        assert_eq!(descriptor(&mem, 0x1200), Some((0x4000, 14)));
        assert_eq!(descriptor(&mem, 0x1300), Some((0x1308, 14)));
        assert_eq!(descriptor(&mem, 0x1400), Some((0x5004, 14)));
        assert_eq!(descriptor(&mem, 0x1500), None, "type 5");
        assert_eq!(descriptor(&mem, 0x9000), None, "nothing mapped");
    }

    /// A frame down through its descriptor and a frame up by its own length, each counted, kept and printed with its
    /// header's fields; off the two entries nothing; the landmarks' Thumb bit dropped.
    #[test]
    fn frames_down_and_up_are_captured_by_peeks() {
        let mut t = tap();
        assert_eq!((t.down, t.up), (0x5289_8FDC, 0x5042_6E74));
        let down = frame(4);
        let up = frame(2);
        let mem = Mem(vec![
            (0x2000, [word((1 << 28) | down.len() as u32), word(0x3000)].concat()),
            (0x3000, down.clone()),
            (0x6000, up.clone()),
        ]);
        let mut regs = [0u32; 16];
        regs[1] = 0x2000;
        assert_eq!(t.capture(0x1234, &regs, 1, &mem), None);
        let line = t.capture(0x5289_8FDC, &regs, 7, &mem).expect("down");
        assert_eq!(
            line,
            "ISA  down @7 res 0x15 len 8 dev 0x00<-0x00 obj 0x00<-0x20 tid 0x01 msg 0xC0: 1B 00 00 15 08 00 00 20 01 C0 \
             00 01 02 03"
        );
        regs[0] = 0x6000;
        let line = t.capture(0x5042_6E74, &regs, 9, &mem).expect("up");
        assert!(line.starts_with("ISA  up   @9 res 0x15 len 6 "), "{line}");
        assert_eq!(t.log[1].bytes, up);
        assert_eq!(t.frames, [1, 1]);
        assert_eq!(
            t.line(),
            "isa       down 0x52898FDC, up 0x50426E74: 1 frames down, 1 up"
        );
    }

    /// A frame whose bytes nothing maps, or longer than the tap reads, is kept short with its reason; a tap needs both
    /// landmarks.
    #[test]
    fn a_short_frame_says_why() {
        let mut t = tap();
        let mem = Mem(vec![(0x2000, [word(0x0000_1000), vec![0; 4]].concat())]);
        let mut regs = [0u32; 16];
        regs[1] = 0x2000;
        let line = t.capture(t.down, &regs, 0, &mem).expect("down");
        assert!(line.ends_with("[its bytes unread]"), "{line}");
        let big = Mem(vec![(0x2000, [word(0x0000_0400), vec![0x11; 0x400]].concat())]);
        let line = t.capture(t.down, &regs, 0, &big).expect("down");
        assert!(line.ends_with("[cut]") && t.log[1].bytes.len() == FRAME_MAX, "{line}");
        regs[0] = 0x9000;
        assert!(
            t.capture(t.up, &regs, 0, &big)
                .unwrap()
                .ends_with("[its header unread]")
        );
        let one = Landmarks {
            entries: vec![Landmark {
                name: DOWN.into(),
                value: Some(4),
            }],
        };
        assert_eq!(IsaTap::of(&one), None);
    }
}
