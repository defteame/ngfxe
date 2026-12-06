// SPDX-License-Identifier: MPL-2.0

//! The harness end of the FBUS cable (item 17's FBUS cadence): scripted messages go in at given step counts; everything
//! the phone sends is acknowledged and printed; the run can stop on a message (`--fbus-until`) or walk the phone's
//! FileManager (`--fbus-walk`).
//!
//! A harness, not a model: the cable and the PC are outside the phone. The session implements the two ports: the PC end
//! ([`FbusPc`], an FBUS stack in gnokii's dialect with the PC's device id) and the phone's FBUS UART seen from outside
//! ([`HostUart`], the ACCIF's `host_send`/`host_recv`/`host_pending`). This crate reaches neither model (the
//! generic-machine rule).
//!
//! # Where the runner calls it
//!
//! | When | Call |
//! |---|---|
//! | the build: `SessionOptions.links.fbus_script` (`--fbus-send`, `--fbus-until`, `--fbus-walk`, `--fbus-log`) | [`FbusDriver::new`] |
//! | item 17's FBUS cadence: every 256 steps, never while off | [`FbusDriver::pump`], then [`FbusDriver::done`] ends the run |
//! | a restore | [`FbusDriver::replug`], its [`Replug::line`] |
//! | the end of the run | [`FbusDriver::report`] |
//! | a frontend that reads the phone's answers (the die factory), with [`FbusDriver::keep`] on | [`FbusDriver::received`] |
//!
//! Every line goes to `stdout`; with [`FbusDriver::quiet`] nothing is printed and messages are only counted. With
//! [`FbusDriver::keep`] each message received is also kept as data ([`FbusReceived`]), printed or not.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::{be_u16, be_u32};
use ngfxe_bytes::hex::HexSpacedUpper;
use ngfxe_phonet::fs;

use crate::uart::HostUart;
use ngfxe_emu_core::Diag;
use ngfxe_emu_proto::options::{FbusScript, FbusSend, FbusUntil};

use crate::say;

pub mod pc;

/// `0x55` bytes sent ahead of every message: the phone's UART may be asleep.
const PREAMBLE: u32 = 16;
/// The walk's queue: the object ids it holds, at most.
pub const WALK_MAX: usize = 2048;
/// The pump's period in steps: it runs where `(steps & 0xFF) == 0`.
pub const PUMP: u64 = 256;
/// The phone's FBUS device id.
pub use ngfxe_phonet::fbus::DEV_PHONE;

/// The file system's answer to [`fs::DETAILS`].
const FILE_DETAILS_RSP: u8 = fs::DETAILS + 1;
const FS_OBJ_AT: usize = 10;
/// A walk request with no reply after this many steps is given up (~4 s of guest time).
const WALK_TIMEOUT: u64 = 100_000_000;

/// The file system's object `id` on the phone's drive.
fn walk_object(id: u16) -> u32 {
    (fs::DRIVE << 16) | u32::from(id)
}

/// A message the PC end received from the phone.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PcMsg<'a> {
    /// The message type (the PhoNet resource).
    pub ty: u8,
    /// The sender's device id.
    pub src: u8,
    /// The payload.
    pub data: &'a [u8],
    /// Sent to the broadcast address.
    pub broadcast: bool,
}

/// A message the PC end received from the phone, kept as data ([`FbusDriver::keep`]): what its `FBUS <<` line prints,
/// `FBUS << @AT type 0xTY from 0xSRC  N bytes: BYTES` and `  (broadcast)` for a broadcast.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FbusReceived {
    /// The step count it was received at (the pump's).
    pub at: u64,
    /// The message type (the PhoNet resource).
    pub ty: u8,
    /// The sender's device id.
    pub src: u8,
    /// The payload.
    pub bytes: Vec<u8>,
    /// Sent to the broadcast address.
    pub broadcast: bool,
}

/// The PC end's counters, for the report.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct PcCounts {
    /// Messages sent.
    pub msgs_sent: u32,
    /// Frames sent.
    pub frames_sent: u32,
    /// Acknowledgements sent.
    pub acks_sent: u32,
    /// Messages received.
    pub msgs_rx: u32,
    /// Broadcasts received.
    pub bcast_rx: u32,
    /// Acknowledgements received.
    pub acks_rx: u32,
    /// Receive errors.
    pub rx_errors: u32,
}

/// The PC on the cable: an FBUS stack in gnokii's dialect with the PC's device id (`0x0C`), built by the session. A
/// re-plug replaces it with a fresh one.
pub trait FbusPc {
    /// Queues a message for the phone behind `preamble` `0x55` bytes; false when its queue is full.
    fn send(&mut self, ty: u8, msg: &[u8], preamble: u32) -> bool;
    /// Bytes from the phone's TX pin: parsed, acknowledged, and each complete message handed to `on_msg`.
    fn receive(&mut self, bytes: &[u8], on_msg: &mut dyn FnMut(&PcMsg<'_>));
    /// Up to `out.len()` bytes for the phone's RX pin.
    fn to_phone(&mut self, out: &mut [u8]) -> usize;
    /// The counters.
    fn counts(&self) -> PcCounts;
}

/// The `--fbus-walk` state: a breadth-first queue of object ids.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct WalkState {
    /// Armed.
    pub on: bool,
    /// A request is out.
    pub busy: bool,
    /// Every object visited.
    pub done: bool,
    /// The step it starts at.
    pub at: u64,
    /// The step the request out was sent at.
    pub sent_at: u64,
    /// The queue, visited ones first.
    pub id: Vec<u16>,
    /// The next id to visit.
    pub next: u32,
    /// The id the request out asks about.
    pub cur: u16,
    /// Directories seen.
    pub n_dirs: u32,
    /// Files seen.
    pub n_files: u32,
    /// Errors (a bad status, no reply).
    pub n_errors: u32,
    /// Ids the full queue could not take.
    pub n_dropped: u32,
    /// The sizes of the files seen, summed.
    pub bytes: u64,
}

/// What a re-plug left behind.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Replug {
    /// Scripted sends due at or before the re-plug.
    pub sends_history: u32,
    /// Bytes that had left the phone's TX pin.
    pub bytes_dropped: u32,
}

impl Replug {
    /// The restore's line.
    #[must_use]
    pub fn line(&self, step: u64) -> String {
        format!(
            "restored  the FBUS cable is re-plugged at step {step}: a snapshot carries the phone, not the PC, whose \
             side starts afresh -- {} scripted send(s) at or before it are history, {} byte(s) the phone had sent \
             are not the new PC's",
            self.sends_history, self.bytes_dropped
        )
    }
}

/// The scripted PC on the FBUS cable, without its PC end: that is the [`FbusPc`] port.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FbusDriver {
    /// The sends, in time order (stable for equal steps).
    pub send: Vec<FbusSend>,
    /// The next send.
    pub next: u32,
    /// The walk.
    pub walk: WalkState,
    /// `--fbus-until`: the message to wait for and its grace, as the options give it.
    pub until: Option<FbusUntil>,
    /// Its message arrived.
    pub until_hit: bool,
    /// The step the run stops at, once hit.
    pub stop_at: u64,
    /// Nothing is printed; only counted.
    pub quiet: bool,
    /// Each message received is kept as data, in [`FbusDriver::received`] (off: printed and counted only).
    pub keep: bool,
    /// The messages received while kept, oldest first, until a frontend takes them.
    pub received: Vec<FbusReceived>,
    /// The step the pump last ran at, for the lines.
    pub steps: u64,
    /// `--fbus-until` matches.
    pub n_matched: u32,
}

impl FbusDriver {
    /// The driver for the script the options give (`--fbus-send`, `--fbus-until`, `--fbus-walk`, as `ngfxe-args`
    /// parsed them), its sends in time order, equal steps in the order given. With none of them (`--fbus-log` alone)
    /// it only listens, acknowledges and prints. `quiet`: print nothing.
    #[must_use]
    pub fn new(opts: &FbusScript, quiet: bool) -> FbusDriver {
        let mut send = opts.sends.clone();
        send.sort_by_key(|e| e.at); // stable: equal steps keep the order given
        let mut s = FbusDriver {
            send,
            until: opts.until,
            quiet,
            ..FbusDriver::default()
        };
        if let Some(w) = opts.walk {
            s.walk = WalkState {
                on: true,
                at: w.at,
                id: alloc::vec![w.id],
                ..WalkState::default()
            };
        }
        s
    }

    fn print_msg(&self, out: &mut Vec<Diag>, dir: &str, ty: u8, peer: u8, d: &[u8], note: &str) {
        if self.quiet {
            return;
        }
        let s = format!(
            "FBUS {dir} @{} type 0x{ty:02X} {} 0x{peer:02X}  {} bytes:{}{note}",
            self.steps,
            if dir.starts_with('>') { "to" } else { "from" },
            d.len(),
            HexSpacedUpper(d)
        );
        say(out, s);
    }

    fn walk_queue(&mut self, id: u16) {
        let w = &mut self.walk;
        if w.id.contains(&id) {
            return; // visited or already queued
        }
        if w.id.len() < WALK_MAX {
            w.id.push(id);
        } else {
            w.n_dropped += 1;
        }
    }

    fn walk_reply(&mut self, d: &[u8], out: &mut Vec<Diag>) {
        self.walk.busy = false;
        let len = d.len();
        if d[4] != 0x01 || len < FS_OBJ_AT + fs::OBJECT {
            self.walk.n_errors += 1;
            if !self.quiet {
                say(
                    out,
                    format!("FS  0x{:04X}  status 0x{:02X} ({len} bytes)", self.walk.cur, d[4]),
                );
            }
            return;
        }
        let o = &d[FS_OBJ_AT..];
        let mut name = String::new();
        let mut k = 0;
        while k < 100 && (o[2 * k] != 0 || o[2 * k + 1] != 0) {
            let (hi, lo) = (o[2 * k], o[2 * k + 1]);
            name.push(if hi == 0 && (0x20..0x7F).contains(&lo) {
                lo as char
            } else {
                '?'
            });
            k += 1;
        }
        // the length check above holds every field of the object
        let size = be_u32(o, 0xD0).unwrap_or(0);
        let ty = be_u32(o, 0xD8).unwrap_or(0);
        let parent = be_u32(o, 0xDC).unwrap_or(0);
        let attrs = be_u32(o, 0xE0).unwrap_or(0);
        let sub = be_u16(o, 0xD4).unwrap_or(0);
        let rec = be_u16(o, 0xD6).unwrap_or(0);
        let mut nchild = 0u32;
        let at = FS_OBJ_AT + fs::OBJECT;
        if len >= at + 8 && be_u32(d, at + 4) == Some(3) {
            // `end = at + be_u32(…)` wraps in u32 on purpose: a length near 2^32 ends below `at`, and no child is read
            let mut end = (at as u32).wrapping_add(be_u32(d, at).unwrap_or(0)) as usize;
            if end > len {
                end = len;
            }
            let mut i = at + 8;
            while i + 2 <= end {
                let words = usize::from(be_u16(d, i).unwrap_or(0));
                if words == 0 || i + 2 + 2 * words > end {
                    break;
                }
                // ids are one word on this build; a longer one keeps its low word
                let id = i + 2 + 2 * (words - 1);
                self.walk_queue(be_u16(d, id).unwrap_or(0));
                nchild += 1;
                i += 2 + 2 * words;
            }
        }
        let dir = ty == 2;
        if dir {
            self.walk.n_dirs += 1;
        } else {
            self.walk.n_files += 1;
            self.walk.bytes += u64::from(size);
        }
        if !self.quiet {
            say(
                out,
                format!(
                    "FS  0x{:04X} <- 0x{:04X}  {:<4} '{name}'  size {size}  type {ty:08X}  data {rec:02X}:{sub:04X}  \
                     attrs {attrs:08X}  children {nchild}",
                    self.walk.cur,
                    parent & 0xFFFF,
                    if dir { "dir" } else { "file" },
                ),
            );
        }
    }

    fn walk_pump(&mut self, pc: &mut dyn FbusPc, steps: u64, out: &mut Vec<Diag>) {
        let quiet = self.quiet;
        let w = &mut self.walk;
        if !w.on || w.done || steps < w.at {
            return;
        }
        // A reply that never comes must not wedge the walk.
        if w.busy && steps.wrapping_sub(w.sent_at) > WALK_TIMEOUT {
            w.busy = false;
            w.n_errors += 1;
            if !quiet {
                say(out, format!("FS  0x{:04X}  no reply", w.cur));
            }
        }
        if w.busy {
            return;
        }
        if w.next as usize >= w.id.len() {
            w.done = true;
            if !quiet {
                say(
                    out,
                    format!(
                        "FS  walk done @{steps}: {} dir(s), {} file(s), {} byte(s), {} error(s){}",
                        w.n_dirs,
                        w.n_files,
                        w.bytes,
                        w.n_errors,
                        if w.n_dropped != 0 { " -- QUEUE OVERFLOWED" } else { "" }
                    ),
                );
            }
            return;
        }
        w.cur = w.id[w.next as usize];
        w.next += 1;
        let req = fs::details(walk_object(w.cur));
        if pc.send(fs::PN_FILE, &req, PREAMBLE) {
            w.busy = true;
            w.sent_at = steps;
        }
    }

    fn on_msg(&mut self, m: &PcMsg<'_>, out: &mut Vec<Diag>) {
        self.print_msg(
            out,
            "<<",
            m.ty,
            m.src,
            m.data,
            if m.broadcast { "  (broadcast)" } else { "" },
        );
        if self.keep {
            self.received.push(FbusReceived {
                at: self.steps,
                ty: m.ty,
                src: m.src,
                bytes: m.data.to_vec(),
                broadcast: m.broadcast,
            });
        }
        if self.walk.busy && !m.broadcast && m.ty == fs::PN_FILE && m.data.len() > 4 && m.data[3] == FILE_DETAILS_RSP {
            self.walk_reply(m.data, out);
        }
        if let Some(u) = self.until
            && !self.until_hit
            && !m.broadcast
            && m.ty == u.msg_type
            && m.data.len() > 3
            && m.data[3] == u.msg_id
        {
            self.until_hit = true;
            self.stop_at = self.steps.wrapping_add(u.grace);
            self.n_matched += 1;
            if !self.quiet {
                say(
                    out,
                    format!(
                        "FBUS until 0x{:02X}:0x{:02X} matched @{} -- stopping at {}",
                        u.msg_type, u.msg_id, self.steps, self.stop_at
                    ),
                );
            }
        }
    }

    /// Moves bytes both ways and sends what is due, at step count `steps`: the phone's bytes into the PC end (each
    /// message printed, the walk's reply taken, `--fbus-until` checked), the walk's next request, the sends due, and up
    /// to 64 bytes toward the phone while its RX queue holds fewer than 64.
    pub fn pump(&mut self, pc: &mut dyn FbusPc, cable: &mut dyn HostUart, steps: u64, out: &mut Vec<Diag>) {
        let mut buf = [0u8; 256];
        self.steps = steps;
        loop {
            let n = cable.host_recv(&mut buf);
            if n == 0 {
                break;
            }
            pc.receive(&buf[..n], &mut |m| self.on_msg(m, out));
        }
        self.walk_pump(pc, steps, out);
        while (self.next as usize) < self.send.len() && steps >= self.send[self.next as usize].at {
            let e = self.send[self.next as usize].clone();
            self.next += 1;
            if pc.send(e.msg_type, &e.payload, PREAMBLE) {
                self.print_msg(out, ">>", e.msg_type, DEV_PHONE, &e.payload, "");
            } else if !self.quiet {
                say(
                    out,
                    format!("FBUS >> @{steps} type 0x{:02X} REFUSED (queue full)", e.msg_type),
                );
            }
        }
        // Keep the phone's RX queue short: the host paces itself; the UART model paces the bytes to the baud rate.
        if cable.host_pending() < 64 {
            let n = pc.to_phone(&mut buf[..64]);
            if n != 0 {
                let _ = cable.host_send(&buf[..n]);
            }
        }
    }

    /// Whether the run is done with the cable: the `--fbus-until` message arrived and its grace ran, or the walk
    /// visited every object.
    #[must_use]
    pub fn done(&self, steps: u64) -> bool {
        (self.until_hit && steps >= self.stop_at) || (self.walk.on && self.walk.done)
    }

    /// Plugs the cable back in at `step`, into a phone restored from a snapshot: the bytes that had left the phone are
    /// dropped, and the sends due at or before `step` are skipped. The session replaces the PC end with a fresh one.
    pub fn replug(&mut self, cable: &mut dyn HostUart, step: u64) -> Replug {
        let mut r = Replug::default();
        let mut buf = [0u8; 256];
        loop {
            let n = cable.host_recv(&mut buf);
            if n == 0 {
                break;
            }
            r.bytes_dropped = r.bytes_dropped.wrapping_add(n as u32);
        }
        while (self.next as usize) < self.send.len() && self.send[self.next as usize].at <= step {
            self.next += 1;
            r.sends_history += 1;
        }
        self.steps = step;
        r
    }

    /// The end-of-run line.
    #[must_use]
    pub fn report(&self, c: &PcCounts) -> String {
        format!(
            "fbus-host sent {} msg(s) in {} frame(s), {} ack(s); received {} msg(s), {} broadcast, {} ack(s), {} \
             error(s){}",
            c.msgs_sent,
            c.frames_sent,
            c.acks_sent,
            c.msgs_rx,
            c.bcast_rx,
            c.acks_rx,
            c.rx_errors,
            if self.until.is_some() {
                if self.until_hit {
                    "; --fbus-until MATCHED"
                } else {
                    "; --fbus-until NOT matched"
                }
            } else {
                ""
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_request_asks_the_details_of_its_object() {
        for id in [0x0001u16, 0xABCD] {
            let [hi, lo] = id.to_be_bytes();
            assert_eq!(
                fs::details(walk_object(id)),
                [0x00, 0x01, 0x00, 0x14, 0x00, 0x00, 0x00, 0x01, hi, lo],
                "{id:#06X}"
            );
        }
        assert_eq!((fs::PN_FILE, FILE_DETAILS_RSP, fs::OBJECT), (0x6D, 0x15, 0xE8));
    }
}
