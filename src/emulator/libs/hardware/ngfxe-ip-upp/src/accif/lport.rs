// SPDX-License-Identifier: MPL-2.0

//! The third port ("L"): a UART behind two rings of sixteen bytes, the Bluetooth chip's on the boards that fit one
//! there. The block's own cells stay storage; a node with a chip on the port keeps an [`LPort`] beside the block, hands
//! it the ring registers' accesses and moves its bytes. A board that wires the port to another node has it in the block
//! itself ([`super::wired`]).
//!
//! The 7610's driver, a byte an access \[C:fw: 7.0642.0's `BC02_UART1.pdd`\]: it sets `LSSR` bits 0 and 1, and each
//! byte is the high half of its access, as the F-UART's is with `FSSR`'s same bits. It writes up to sixteen bytes to
//! `LRBTXR` once `LSSR` bit 7 says nothing waits (`0x503ECD50`), and up to sixteen more at each transmit interrupt
//! (`0x503EBF64`), whose handler asks no room. It keeps count of the bytes to the next interrupt: after a last run of
//! `n` it holds `16 - n`, and a packet begun later writes so many before it waits for one. So the interrupt comes by
//! count, after each sixteen bytes out, and none comes after a last short run: what lets the driver send again then is
//! an edge of the chip's CTS (`0x503EC374`). At a receive interrupt (`0x503EBD04`) it reads `LRBRXCR`, the write pointer
//! in the high nibble and the read pointer in the low one, until two reads agree, rounds both to even and takes the
//! bytes between them from `LRBRXR`. It asks for the interrupts with `LRBRXICWR` 1 and `LRBTXICWR` 15: a count less one
//! \[D: fifteen for its sixteen bytes, one for its pairs\].
//!
//! With the bits clear an access is a half-word, the low byte first on the line \[C:fw: the 6230's 05.50, which writes
//! `LRBTXICWR` with its half-words less one\].
//!
//! The model \[D\]: a byte-time a byte. The transmit interrupt comes after each `LRBTXICWR` + 1 accesses' worth out,
//! counted from the last or from a flush of that ring: one that came with the ring empty would let its handler send the
//! bytes behind one the driver has just taken to write itself. The receive interrupt is counted the same way, after each
//! `LRBRXICWR` + 1 accesses' worth in: the two registers are a pair, and the driver's own count shows what the transmit
//! one's number means. How many bytes wait unread doesn't matter, so a late handler isn't called twice for a pair.
//! Fifteen bytes fill the receive ring, for its pointers show sixteen as none; the chip's next byte waits on the line.

use super::*;

/// A ring's bytes \[C:fw: the drivers' pointers are four bits\].
pub const LPORT_BYTES: usize = 16;
/// The bytes the receive ring holds: its pointers show sixteen as none \[D\].
pub const LPORT_ROOM: usize = LPORT_BYTES - 1;
/// `LSSR` bit 0: a byte a read of `LRBRXR`, in its high half.
pub const LS_RX8: u16 = 0x0001;
/// `LSSR` bit 1: a byte a write of `LRBTXR`, its high half.
pub const LS_TX8: u16 = 0x0002;
/// `LRBCSR` bit 3: flush the transmit ring.
pub const LRB_TXFLUSH: u16 = 0x0008;
/// `LRBCSR` bit 4: flush the receive ring.
pub const LRB_RXFLUSH: u16 = 0x0010;

/// The section's version.
pub const LPORT_STATE_VERSION: u32 = 1;
/// The port's section leaf (`wd2.lport` on the WD2 node).
pub const LPORT_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lport", LPORT_STATE_VERSION);

/// One of the port's rings.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Ring {
    /// Its bytes.
    b: [u8; LPORT_BYTES],
    /// The read pointer.
    rp: u8,
    /// The bytes waiting.
    pub(super) n: u8,
}

/// The bytes whole, the two counts, and a refusal of one out of range.
impl Visit for Ring {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("b");
        v.bytes(&mut self.b);
        v.field("rp");
        v.u8(&mut self.rp);
        v.field("n");
        v.u8(&mut self.n);
        if v.loading() && v.ok() && (usize::from(self.rp) >= LPORT_BYTES || usize::from(self.n) > LPORT_BYTES) {
            v.fail(
                ResultCode::ErrFormat,
                "a third port ring's index is out of range".into(),
            );
        }
    }
}

impl Ring {
    pub(super) const EMPTY: Ring = Ring {
        b: [0; LPORT_BYTES],
        rp: 0,
        n: 0,
    };

    /// The write pointer.
    const fn wp(&self) -> u8 {
        (self.rp + self.n) % LPORT_BYTES as u8
    }

    pub(super) const fn put(&mut self, b: u8) {
        self.b[self.wp() as usize] = b;
        self.n += 1;
    }

    pub(super) const fn get(&mut self) -> u8 {
        let b = self.b[self.rp as usize % LPORT_BYTES];
        self.rp = (self.rp + 1) % LPORT_BYTES as u8;
        self.n -= 1;
        b
    }

    pub(super) const fn flush(&mut self) {
        self.rp = self.wp();
        self.n = 0;
    }

    /// The pointers' register, the write pointer in the high nibble.
    pub(super) const fn pointers(&self) -> u16 {
        (self.wp() as u16) << 4 | self.rp as u16
    }
}

/// The port's rings and the times of their bytes.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LPort {
    /// The phone's bytes.
    #[state]
    tx: Ring,
    /// The chip's.
    #[state]
    rx: Ring,
    /// When the oldest of the phone's bytes is out; 0 with none, or until the next device phase starts it.
    #[state]
    tx_at: u64,
    /// The phone's bytes out since the last transmit interrupt.
    #[state]
    tx_out: u16,
    /// When the chip's next byte is in; 0 while it sends none.
    #[state]
    rx_at: u64,
    /// The chip's bytes in since the last receive interrupt.
    #[state]
    rx_in: u16,
    /// Bytes sent.
    #[state]
    pub n_tx: u64,
    /// Bytes written to a full ring, dropped.
    #[state]
    pub n_tx_dropped: u64,
    /// Bytes received.
    #[state]
    pub n_rx: u64,
}

impl Default for LPort {
    fn default() -> LPort {
        LPort::new()
    }
}

impl LPort {
    /// The rings empty.
    #[must_use]
    pub const fn new() -> LPort {
        LPort {
            tx: Ring::EMPTY,
            rx: Ring::EMPTY,
            tx_at: 0,
            tx_out: 0,
            rx_at: 0,
            rx_in: 0,
            n_tx: 0,
            n_tx_dropped: 0,
            n_rx: 0,
        }
    }

    /// The machine's reset: the rings empty, the counts kept.
    pub const fn reset_state(&mut self) {
        let (t, d, r) = (self.n_tx, self.n_tx_dropped, self.n_rx);
        *self = LPort::new();
        self.n_tx = t;
        self.n_tx_dropped = d;
        self.n_rx = r;
    }

    /// Nothing waits to be sent: `LSSR` bit 7.
    #[must_use]
    pub const fn idle(&self) -> bool {
        self.tx.n == 0
    }

    /// What a read of `off` gives with `lssr` in `LSSR`, taking nothing; `None` for a register the rings don't answer.
    #[must_use]
    pub const fn peek(&self, off: u32, lssr: u16) -> Option<u16> {
        match off {
            LRBRXR => {
                let mut r = self.rx;
                Some(Self::word(&mut r, lssr))
            }
            LRBTXCR => Some(self.tx.pointers()),
            LRBRXCR => Some(self.rx.pointers()),
            _ => None,
        }
    }

    /// A read of `off`: `LRBRXR` takes what it gives.
    pub const fn read(&mut self, off: u32, lssr: u16) -> Option<u16> {
        if off == LRBRXR {
            return Some(Self::word(&mut self.rx, lssr));
        }
        self.peek(off, lssr)
    }

    /// An access's worth off the receive ring, 0 when less than that waits.
    const fn word(rx: &mut Ring, lssr: u16) -> u16 {
        if lssr & LS_RX8 != 0 {
            if rx.n == 0 { 0 } else { (rx.get() as u16) << 8 }
        } else if rx.n < 2 {
            0
        } else {
            let lo = rx.get() as u16;
            lo | (rx.get() as u16) << 8
        }
    }

    /// A write of `v` to `off` with `lssr` in `LSSR`: `LRBTXR` puts its bytes in the ring, `LRBCSR` flushes. Whether the
    /// port has something new to do.
    pub const fn write(&mut self, off: u32, v: u16, lssr: u16) -> bool {
        match off {
            LRBTXR => {
                let [lo, hi] = v.to_le_bytes();
                if lssr & LS_TX8 != 0 {
                    self.put(hi);
                } else {
                    self.put(lo);
                    self.put(hi);
                }
                true
            }
            LRBCSR => {
                if v & LRB_TXFLUSH != 0 {
                    self.tx.flush();
                    (self.tx_at, self.tx_out) = (0, 0);
                }
                if v & LRB_RXFLUSH != 0 {
                    self.rx.flush();
                    self.rx_in = 0;
                }
                v & (LRB_TXFLUSH | LRB_RXFLUSH) != 0
            }
            _ => false,
        }
    }

    const fn put(&mut self, b: u8) {
        if self.tx.n as usize == LPORT_BYTES {
            self.n_tx_dropped += 1;
        } else {
            self.tx.put(b);
        }
    }

    /// The phone's next byte that is out by `now`, with the step it was, at `byte` steps a byte.
    pub const fn sent(&mut self, now: u64, byte: u64) -> Option<(u8, u64)> {
        if self.tx.n == 0 {
            return None;
        }
        if self.tx_at == 0 {
            self.tx_at = now + byte;
        }
        let at = self.tx_at;
        if now < at {
            return None;
        }
        let b = self.tx.get();
        self.n_tx += 1;
        self.tx_out = self.tx_out.saturating_add(1);
        self.tx_at = if self.tx.n == 0 { 0 } else { at + byte };
        Some((b, at))
    }

    /// Whether the transmit interrupt comes with the byte just out, with `lssr` in `LSSR` and `count` in `LRBTXICWR`.
    pub const fn sent_interrupt(&mut self, lssr: u16, count: u16) -> bool {
        Self::counted(&mut self.tx_out, lssr & LS_TX8 != 0, count)
    }

    /// Whether the `moved` bytes since a ring's last interrupt make more accesses than `count`, each a byte or a
    /// half-word; they are counted afresh then.
    const fn counted(moved: &mut u16, bytes: bool, count: u16) -> bool {
        let accesses = if bytes { *moved } else { *moved / 2 };
        let comes = accesses > count;
        if comes {
            *moved = 0;
        }
        comes
    }

    /// The step the chip's next byte is in, a byte-time from `from` for the first of a run; `None` while the ring has no
    /// room.
    pub const fn receives_at(&mut self, from: u64, byte: u64) -> Option<u64> {
        if self.rx.n as usize >= LPORT_ROOM {
            return None;
        }
        if self.rx_at == 0 {
            self.rx_at = from + byte;
        }
        Some(self.rx_at)
    }

    /// The chip's byte `b` in, the next one a byte-time on; whether the receive interrupt comes, with `lssr` in `LSSR`
    /// and `count` in `LRBRXICWR`.
    pub const fn receive(&mut self, b: u8, byte: u64, lssr: u16, count: u16) -> bool {
        self.rx.put(b);
        self.n_rx += 1;
        self.rx_at += byte;
        self.rx_in = self.rx_in.saturating_add(1);
        Self::counted(&mut self.rx_in, lssr & LS_RX8 != 0, count)
    }

    /// The chip has no more to send: its next byte starts afresh.
    pub const fn quiet(&mut self) {
        self.rx_at = 0;
    }

    /// The phone has taken all that came in.
    #[must_use]
    pub const fn taken(&self) -> bool {
        self.rx.n == 0
    }

    /// The next step the port has work at: a byte out, or, with a chip that `sends` from a step on, one in; 0 for now,
    /// `u64::MAX` for none.
    #[must_use]
    pub fn due(&self, sends: Option<u64>) -> u64 {
        let out = if self.tx.n == 0 { u64::MAX } else { self.tx_at };
        match sends {
            Some(from) if usize::from(self.rx.n) < LPORT_ROOM => out.min(self.rx_at.max(from)),
            _ => out,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BYTES: u16 = LS_RX8 | LS_TX8;

    /// A byte an access: the high half, the pointers in bytes, the interrupt at a pair.
    #[test]
    fn a_byte_an_access() {
        let mut p = LPort::new();
        assert!(p.idle());
        for b in 0..=16u16 {
            assert!(p.write(LRBTXR, (b << 8) | 0xEE, BYTES));
        }
        assert_eq!((p.idle(), p.n_tx_dropped), (false, 1));
        assert_eq!(p.sent(100, 10), None);
        assert_eq!(p.due(None), 110);
        for b in 0..16u8 {
            assert_eq!(p.sent(1000, 10), Some((b, 110 + 10 * u64::from(b))));
            assert_eq!(p.sent_interrupt(BYTES, 15), b == 15);
        }
        assert!(p.idle());
        assert_eq!(p.sent(1000, 10), None);

        assert_eq!(p.receives_at(50, 10), Some(60));
        assert!(!p.receive(0x12, 10, BYTES, 1));
        assert_eq!(p.receives_at(999, 10), Some(70));
        assert!(p.receive(0x34, 10, BYTES, 1));
        assert_eq!(p.peek(LRBRXCR, BYTES), Some(0x20));
        assert_eq!(p.peek(LRBRXR, BYTES), Some(0x1200));
        assert_eq!(p.read(LRBRXR, BYTES), Some(0x1200));
        assert_eq!(p.read(LRBRXR, BYTES), Some(0x3400));
        assert_eq!(p.read(LRBRXR, BYTES), Some(0));
        assert_eq!(p.read(LRBRXCR, BYTES), Some(0x22));
    }

    /// A half-word an access, the low byte first.
    #[test]
    fn a_half_word_an_access() {
        let mut p = LPort::new();
        p.write(LRBTXR, 0x2211, 0);
        assert_eq!(p.peek(LRBTXCR, 0), Some(0x20));
        assert_eq!((p.sent(0, 10), p.sent(20, 10)), (None, Some((0x11, 10))));
        assert!(!p.sent_interrupt(0, 0));
        assert_eq!(p.sent(20, 10), Some((0x22, 20)));
        assert!(p.sent_interrupt(0, 0));
        assert!(!p.receive(0x33, 10, 0, 0));
        assert_eq!(p.read(LRBRXR, 0), Some(0));
        assert!(p.receive(0x44, 10, 0, 0));
        assert_eq!(p.read(LRBRXR, 0), Some(0x4433));
    }

    /// The transmit interrupt comes by count: none with a short run out and the ring empty, one once the next run has
    /// made up the sixteen; a flush counts afresh.
    #[test]
    fn a_transmit_interrupt_each_sixteen_bytes() {
        let mut p = LPort::new();
        let run = |p: &mut LPort, n: u16| -> u16 {
            for _ in 0..n {
                p.write(LRBTXR, 0x5500, BYTES);
            }
            assert_eq!(p.sent(0, 10), None);
            let mut told = 0;
            while p.sent(1_000, 10).is_some() {
                told += u16::from(p.sent_interrupt(BYTES, 15));
            }
            assert!(p.idle());
            told
        };
        assert_eq!([11, 5, 16, 3].map(|n| run(&mut p, n)), [0, 1, 1, 0]);
        assert!(p.write(LRBCSR, LRB_TXFLUSH, BYTES));
        assert_eq!([13, 3].map(|n| run(&mut p, n)), [0, 1]);
    }

    /// The receive interrupt comes once a pair, whether the bytes before it were read or not; a flush counts afresh.
    #[test]
    fn a_receive_interrupt_each_pair() {
        let mut p = LPort::new();
        assert_eq!(
            [1, 2, 3, 4, 5].map(|b| p.receive(b, 10, BYTES, 1)),
            [false, true, false, true, false]
        );
        assert!(p.write(LRBCSR, LRB_RXFLUSH, BYTES));
        assert_eq!([6, 7].map(|b| p.receive(b, 10, BYTES, 1)), [false, true]);
    }

    /// Fifteen bytes fill the receive ring; a flush makes room and leaves the pointers equal.
    #[test]
    fn a_full_ring_holds_the_line() {
        let mut p = LPort::new();
        for b in 0..15 {
            assert!(p.receives_at(0, 10).is_some());
            p.receive(b, 10, BYTES, 1);
        }
        assert_eq!((p.receives_at(0, 10), p.due(Some(0))), (None, u64::MAX));
        assert!(p.write(LRBCSR, LRB_RXFLUSH, BYTES));
        assert_eq!(p.peek(LRBRXCR, BYTES), Some(0xFF));
        assert!(p.taken());
        assert_eq!(p.receives_at(0, 10), Some(160));
        p.quiet();
        assert_eq!(p.due(Some(7)), 7);
    }
}
