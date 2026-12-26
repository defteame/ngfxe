// SPDX-License-Identifier: MPL-2.0

//! The link log (`--link-log`): the frames that cross a host link, both ways, a line each, with the step and the
//! guest time of the pump that moved them:
//!
//! ```text
//! FBUS >> @123456789 4.748000s 1B from 0C ftg 01 seq 60: 00 01 00 07 01 00
//! FBUS << @123460000 4.748138s ack 1B seq 00
//! IR   << @234567890 9.021880s SNRM a=FF c=93 len 24: 34 56 ... fcs ok
//! ```
//!
//! ```text
//! BT   >> @234567890 9.021880s DATA channel 0041, 24 of 24 byte(s)
//! ```
//!
//! FBUS frames are found by their sync byte (0x1E on the cable, 0x1C over IrDA). SIR frames lie between a BOF and an
//! EOF; they are unescaped, their FCS checked and the IrLAP control byte named. Bytes outside a frame (FBUS's 0x55
//! preamble, SIR's extra BOFs and the pad after an EOF) are skipped. `>>` is towards the phone (logged when the pump
//! takes the bytes from the client), `<<` from it.
//!
//! What a PC tool and the phone say is shown whole: the person asked to see it. What ngfxe's own PC and the phone say
//! carries the person's contacts, messages and files, so its frames are shown by type, sequence and length alone
//! ([`Show::Outline`]): a log is often sent to someone else.
//!
//! IrLAP's control names are a copy of `ngfxe-pc`'s (`irda::lap::name_of`): `ngfxe-pc` is a dependency only with the
//! feature `virtual-pc`, and the web core, which logs its links too, is built without it. A test with the feature on
//! holds the copy equal to the original for every control byte.

use ngfxe_bluetooth::air::{self, Body};
use ngfxe_digest::crc::crc16_x25;
use ngfxe_phonet::fbus;

/// What a log decodes.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LogKind {
    /// FBUS v2 frames (`--fbus-tcp`).
    Fbus,
    /// IrDA SIR frames, IrLAP named (`--ir-tcp`).
    Sir,
    /// The frames on the air around the Bluetooth controller.
    Air,
}

/// How much of a frame a line shows.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Show {
    /// Its payload too: a PC tool's session.
    Whole,
    /// Its type, sequence and length, never a byte of its payload: ngfxe's own PC.
    Outline,
}

/// A frame's bytes may run this long before the splitter gives up on it.
pub const FRAME_MAX: usize = 1200;

/// FBUS's IrDA sync byte (the cable's is [`fbus::FRAME_ID`]).
const FBUS_FRAME_ID_IR: u8 = 0x1C;
/// FBUS's header and checksum, in bytes.
const FBUS_HDR: usize = fbus::HDR_BYTES as usize;
const FBUS_CKSUM: usize = fbus::CKSUM_BYTES as usize;

/// A byte stream cut into frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Split {
    b: Vec<u8>,
    /// SIR: between a BOF and an EOF.
    in_frame: bool,
    /// SIR: the byte after a 0x7D.
    esc: bool,
}

/// What a SIR frame with its FCS appended runs to under [`crc16_x25`]: the residue `0xF0B8`, complemented.
const SIR_FCS_GOOD: u16 = 0x0F47;

/// IrLAP's control byte, named (IrLAP 1.1 §6.2): U frames with the P/F bit masked, S frames by bits 3..2, I frames
/// with their Ns and Nr. A copy of `ngfxe-pc`'s `irda::lap::name_of`, held equal by `irlap_names_are_the_pc_s`.
fn irlap_name(a: u8, c: u8) -> String {
    let cmd = a & 1 != 0;
    if c & 1 == 0 {
        return format!("I ns={} nr={}", (c >> 1) & 7, c >> 5);
    }
    if c & 3 == 1 {
        const S: [&str; 4] = ["RR", "RNR", "REJ", "SREJ"];
        return format!("{} nr={}", S[usize::from((c >> 2) & 3)], c >> 5);
    }
    String::from(match c & 0xEF {
        0x83 if cmd => "SNRM",
        0x83 => "RNRM",
        0x43 if cmd => "DISC",
        0x43 => "RD",
        0x63 => "UA",
        0x87 => "FRMR",
        0x0F => "DM",
        0x2F => "XID-cmd",
        0xAF => "XID-rsp",
        0xE3 => "TEST",
        0x03 => "UI",
        _ => "U?",
    })
}

/// A link's log: a frame splitter for each direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkLog {
    name: &'static str,
    kind: LogKind,
    hz: u64,
    to_phone: Split,
    to_host: Split,
}

impl LinkLog {
    /// A log named `name` (`FBUS`, `IR`) of `kind`, its times at `hz` guest ticks a second.
    #[must_use]
    pub fn new(name: &'static str, kind: LogKind, hz: u64) -> LinkLog {
        LinkLog {
            name,
            kind,
            hz: hz.max(1),
            to_phone: Split::default(),
            to_host: Split::default(),
        }
    }

    /// Both splitters start over: a new client, or a cable re-plugged after a restore.
    pub fn reset(&mut self) {
        self.to_phone = Split::default();
        self.to_host = Split::default();
    }

    /// Feeds bytes that crossed at step `steps`, guest tick `tick`; the lines of the frames they complete go onto
    /// `out`, as much of each as `show` says.
    pub fn feed(&mut self, bytes: &[u8], to_phone: bool, show: Show, steps: u64, tick: u64, out: &mut Vec<String>) {
        let head = Head {
            show,
            name: self.name,
            way: if to_phone { ">>" } else { "<<" },
            steps,
            t: tick as f64 / self.hz as f64,
            to_phone,
        };
        let s = if to_phone {
            &mut self.to_phone
        } else {
            &mut self.to_host
        };
        match self.kind {
            LogKind::Fbus => fbus_feed(s, bytes, &head, out),
            LogKind::Sir => sir_feed(s, bytes, &head, out),
            LogKind::Air => air_feed(s, bytes, &head, out),
        }
    }
}

/// What every line of one pump starts with.
struct Head {
    show: Show,
    name: &'static str,
    way: &'static str,
    steps: u64,
    t: f64,
    to_phone: bool,
}

impl Head {
    fn start(&self) -> String {
        format!("{:<4} {} @{} {:.6}s", self.name, self.way, self.steps, self.t)
    }
}

/// One FBUS frame's line.
fn fbus_line(f: &[u8], h: &Head) -> String {
    let (dest, src, ty) = (f[1], f[2], f[3]);
    let len = (usize::from(f[4]) << 8) | usize::from(f[5]);
    let blk = &f[FBUS_HDR..];
    let bad = if fbus::checksum_ok(f) { "" } else { "  BAD CHECKSUM" };
    if ty == fbus::TYPE_ACK && len == 2 {
        return format!("{} ack {:02X} seq {:02X}{bad}", h.start(), blk[0], blk[1]);
    }
    let mut s = format!(
        "{} {ty:02X} {} {:02X}",
        h.start(),
        if h.to_phone { "from" } else { "to" },
        if h.to_phone { src } else { dest }
    );
    if len >= 2 {
        let pl = len - 2;
        s.push_str(&format!(" ftg {:02X} seq {:02X}", blk[len - 2], blk[len - 1]));
        if h.show == Show::Outline {
            s.push_str(&format!(" ({pl} bytes)"));
        } else {
            let show = pl.min(48);
            s.push(':');
            for b in &blk[..show] {
                s.push_str(&format!(" {b:02X}"));
            }
            if pl > show {
                s.push_str(&format!(" ... ({pl} bytes)"));
            }
        }
    }
    s.push_str(bad);
    s
}

/// A byte stream split into FBUS frames by the cable's (0x1E) or IrDA's (0x1C) sync byte; anything outside a frame
/// skipped; a length past [`FRAME_MAX`] is not a frame.
fn fbus_feed(s: &mut Split, p: &[u8], h: &Head, out: &mut Vec<String>) {
    for &b in p {
        if s.b.is_empty() && b != fbus::FRAME_ID && b != FBUS_FRAME_ID_IR {
            continue;
        }
        s.b.push(b);
        if s.b.len() < FBUS_HDR {
            continue;
        }
        let len = (usize::from(s.b[4]) << 8) | usize::from(s.b[5]);
        let total = FBUS_HDR + len + (len & 1) + FBUS_CKSUM;
        if total > FRAME_MAX {
            s.b.clear(); // not a frame
            continue;
        }
        if s.b.len() == total {
            out.push(fbus_line(&s.b, h));
            s.b.clear();
        }
    }
}

/// A byte stream split into the air's frames, each named; the payload of a data frame never shown, nor a pairing's code.
fn air_feed(s: &mut Split, p: &[u8], h: &Head, out: &mut Vec<String>) {
    for &x in p {
        let mut b = [0; air::FRAME_MAX];
        let n = s.b.len().min(b.len() - 1);
        b[..n].copy_from_slice(&s.b[..n]);
        let n = air::hear(&mut b, n, x);
        s.b.clear();
        s.b.extend_from_slice(&b[..n]);
        if air::length(&s.b) != Some(n) {
            continue;
        }
        if let Some(f) = air::read(&s.b) {
            out.push(format!("{} {}", h.start(), air_words(&f.body)));
        }
        s.b.clear();
    }
}

/// What a frame of the air says.
fn air_words(b: &Body<'_>) -> String {
    let to = match b {
        Body::Hello => "HELLO",
        Body::Inquiry(_) => "INQUIRY",
        Body::Found(_) => "FOUND",
        Body::NameAsk => "NAME?",
        Body::Name(_) => "NAME",
        Body::Page { .. } => "PAGE",
        Body::Accept { .. } => "ACCEPT",
        Body::Refuse(why) => return format!("REFUSE {why:02X}"),
        Body::Detach(why) => return format!("DETACH {why:02X}"),
        // an L2CAP packet's beginning names its length and its channel
        Body::Data { first: true, bytes } if bytes.len() >= 4 => {
            let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let (whole, channel) = (word(0), word(2));
            let mut s = format!("DATA channel {channel:04X}, {} of {whole} byte(s)", bytes.len() - 4);
            // signalling: which command, and its number
            if let (1, Some([code, id])) = (channel, bytes.get(4..6)) {
                s.push_str(&format!(", signal {code:02X} number {id}"));
            }
            return s;
        }
        Body::Data { bytes, .. } => return format!("DATA goes on, {} byte(s)", bytes.len()),
        Body::Poll => "POLL",
        Body::Alive => "ALIVE",
        Body::Pair(_) => "PAIR",
        Body::Paired(_) => "PAIRED",
        Body::Key(_) => "KEY",
        Body::KeyOk => "KEY OK",
        Body::No(why) => return format!("NO {why:02X}"),
        Body::Encrypt(on) => return format!("ENCRYPT {}", u8::from(*on)),
        Body::EncryptIs(on) => return format!("ENCRYPT IS {}", u8::from(*on)),
        Body::Role => "ROLE",
        Body::RoleIs(why) => return format!("ROLE IS {why:02X}"),
        Body::CodeAsked => "CODE ASKED",
        Body::Voice => "VOICE",
        Body::VoiceIs(why) => return format!("VOICE IS {why:02X}"),
        Body::VoiceEnd(why) => return format!("VOICE END {why:02X}"),
    };
    String::from(to)
}

/// One SIR frame's line.
fn sir_line(f: &[u8], h: &Head) -> String {
    let n = f.len();
    if n < 4 {
        return format!("{} runt ({n} byte(s))", h.start());
    }
    let bad = if crc16_x25(f) == SIR_FCS_GOOD { "" } else { "  BAD FCS" };
    let mut s = format!("{} {} a={:02X} c={:02X}", h.start(), irlap_name(f[0], f[1]), f[0], f[1]);
    let info = n - 4;
    if info != 0 {
        s.push_str(&format!(" len {info}"));
        if h.show == Show::Whole {
            let show = info.min(40);
            s.push(':');
            for b in &f[2..2 + show] {
                s.push_str(&format!(" {b:02X}"));
            }
            if info > show {
                s.push_str(" ...");
            }
        }
    }
    s.push_str(bad);
    s
}

/// SIR framing (IrPHY): a frame lies between a BOF (0xC0) and an EOF (0xC1), 0x7D escaping the next byte
/// (`x ^ 0x20`); the extra BOFs (0xFF) and anything after an EOF until the next BOF are not frame.
fn sir_feed(s: &mut Split, p: &[u8], h: &Head, out: &mut Vec<String>) {
    for &b in p {
        if b == 0xC0 {
            // (another) BOF: start over
            s.in_frame = true;
            s.esc = false;
            s.b.clear();
            continue;
        }
        if !s.in_frame {
            continue;
        }
        if b == 0xC1 {
            out.push(sir_line(&s.b, h));
            s.in_frame = false;
            s.b.clear();
            continue;
        }
        if b == 0x7D {
            s.esc = true;
            continue;
        }
        if s.b.len() == FRAME_MAX {
            s.in_frame = false;
            s.b.clear();
            continue;
        }
        s.b.push(if s.esc { b ^ 0x20 } else { b });
        s.esc = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An FBUS frame as a PC sends it: header, block, pad, checksum.
    fn fbus(dest: u8, src: u8, ty: u8, block: &[u8]) -> Vec<u8> {
        let mut f = vec![fbus::FRAME_ID, dest, src, ty, 0, block.len() as u8];
        f.extend_from_slice(block);
        if block.len() % 2 == 1 {
            f.push(0);
        }
        let e = f.iter().step_by(2).fold(0u8, |a, &b| a ^ b);
        let o = f.iter().skip(1).step_by(2).fold(0u8, |a, &b| a ^ b);
        f.push(e);
        f.push(o);
        f
    }

    #[test]
    fn fbus_frames_and_acks_are_logged_a_line_each() {
        let mut log = LinkLog::new("FBUS", LogKind::Fbus, 26_000_000);
        let mut out = Vec::new();
        let mut stream = vec![0x55, 0x55]; // the preamble is not frame
        stream.extend(fbus(
            0x00,
            0x0C,
            0x1B,
            &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60],
        ));
        log.feed(&stream[..5], true, Show::Whole, 123_456_789, 123_456_788, &mut out);
        assert!(out.is_empty(), "half a frame");
        log.feed(&stream[5..], true, Show::Whole, 123_456_789, 123_456_788, &mut out);
        assert_eq!(
            out,
            ["FBUS >> @123456789 4.748338s 1B from 0C ftg 01 seq 60: 00 01 00 07 01 00"]
        );
        out.clear();
        let mut ack = fbus(0x0C, 0x00, fbus::TYPE_ACK, &[0x1B, 0x00]);
        log.feed(&ack, false, Show::Whole, 123_460_000, 123_459_990, &mut out);
        assert_eq!(out, ["FBUS << @123460000 4.748461s ack 1B seq 00"]);
        out.clear();
        let n = ack.len();
        ack[n - 1] ^= 0xFF;
        log.feed(&ack, false, Show::Whole, 5, 26_000_000, &mut out);
        assert_eq!(out, ["FBUS << @5 1.000000s ack 1B seq 00  BAD CHECKSUM"]);
        out.clear();
        // a long block shows 48 bytes and its length
        let big: Vec<u8> = (0..60u8).collect();
        log.feed(&fbus(0x0C, 0x00, 0x02, &big), false, Show::Whole, 1, 0, &mut out);
        assert!(
            out[0].starts_with("FBUS << @1 0.000000s 02 to 0C ftg 3A seq 3B: 00 01 02"),
            "{}",
            out[0]
        );
        assert!(out[0].ends_with(" 2E 2F ... (58 bytes)"), "{}", out[0]);
    }

    /// ngfxe's own PC: a contact written over the cable leaves neither its name nor its number in the log.
    #[test]
    fn the_pc_s_own_frames_are_logged_without_their_payload() {
        let name: Vec<u8> = "Alice".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut block = vec![0x00, 0x01, 0x00, 0x0B];
        block.extend(&name);
        block.extend([0x01, 0x41]);
        let mut log = LinkLog::new("FBUS", LogKind::Fbus, 26_000_000);
        let mut out = Vec::new();
        let wire = fbus(0x00, 0x0C, 0x03, &block);
        log.feed(&wire, true, Show::Outline, 1, 26_000_000, &mut out);
        assert_eq!(out, ["FBUS >> @1 1.000000s 03 from 0C ftg 01 seq 41 (14 bytes)"]);
        out.clear();
        log.feed(&wire, true, Show::Whole, 1, 26_000_000, &mut out);
        assert!(out[0].contains("00 41 00 6C 00 69"), "a tool's is whole: {}", out[0]);
        out.clear();
        let mut ir = LinkLog::new("IR", LogKind::Sir, 1);
        let frame = [0x01u8, 0x46, 0x41, 0x6C];
        let fcs = crc16_x25(&frame).to_le_bytes();
        let wire: Vec<u8> = [0xC0].into_iter().chain(frame).chain(fcs).chain([0xC1]).collect();
        ir.feed(&wire, true, Show::Outline, 1, 0, &mut out);
        assert_eq!(out, ["IR   >> @1 0.000000s I ns=3 nr=2 a=01 c=46 len 2"]);
    }

    #[test]
    fn a_length_past_the_frame_limit_is_not_a_frame() {
        let mut log = LinkLog::new("FBUS", LogKind::Fbus, 1);
        let mut out = Vec::new();
        log.feed(&[0x1E, 0, 0, 0x02, 0x10, 0x00], true, Show::Whole, 0, 0, &mut out);
        let f = fbus(0, 0x0C, 0x1B, &[1, 2]);
        log.feed(&f, true, Show::Whole, 0, 0, &mut out);
        assert_eq!(out.len(), 1, "the splitter starts over after the bad length");
    }

    #[test]
    fn sir_frames_are_unescaped_checked_and_named() {
        // SNRM from the primary: a=FF (command), c=93; its FCS (complemented, least significant byte first) after
        let frame = [0xFFu8, 0x93, 0x34, 0x7D, 0xC0, 0x56];
        let fcs = crc16_x25(&frame).to_le_bytes();
        let mut wire = vec![0xFF, 0xFF, 0xC0];
        for &b in frame.iter().chain(fcs.iter()) {
            if matches!(b, 0xC0 | 0xC1 | 0x7D) {
                wire.push(0x7D);
                wire.push(b ^ 0x20);
            } else {
                wire.push(b);
            }
        }
        wire.push(0xC1);
        let mut log = LinkLog::new("IR", LogKind::Sir, 26_000_000);
        let mut out = Vec::new();
        log.feed(&wire, false, Show::Whole, 234_567_890, 234_567_889, &mut out);
        assert_eq!(out, ["IR   << @234567890 9.021842s SNRM a=FF c=93 len 4: 34 7D C0 56"]);
        out.clear();
        log.feed(&[0xC0, 1, 2, 0xC1], true, Show::Whole, 1, 0, &mut out);
        assert_eq!(out, ["IR   >> @1 0.000000s runt (2 byte(s))"]);
        out.clear();
        log.feed(&[0xC0, 0xFE, 0x63, 0, 0, 0xC1], true, Show::Whole, 1, 0, &mut out);
        assert_eq!(out, ["IR   >> @1 0.000000s UA a=FE c=63  BAD FCS"]);
    }

    #[test]
    fn irlap_names() {
        assert_eq!(irlap_name(0xFF, 0x93), "SNRM");
        assert_eq!(irlap_name(0xFE, 0x93), "RNRM");
        assert_eq!(irlap_name(0x01, 0x53), "DISC");
        assert_eq!(irlap_name(0x00, 0x53), "RD");
        assert_eq!(irlap_name(0x01, 0x2F), "XID-cmd");
        assert_eq!(irlap_name(0x01, 0x11), "RR nr=0");
        assert_eq!(irlap_name(0x01, 0xB5), "RNR nr=5");
        assert_eq!(irlap_name(0x01, 0x46), "I ns=3 nr=2");
        assert_eq!(irlap_name(0x01, 0x13), "UI");
        assert_eq!(irlap_name(0x01, 0x07), "U?");
    }

    /// The copy names every control byte as `ngfxe-pc` does, from a command (odd address) and a response (even),
    /// broadcast and connection addresses alike.
    #[cfg(feature = "virtual-pc")]
    #[test]
    fn irlap_names_are_the_pc_s() {
        for a in [0x00, 0x01, 0xFE, 0xFF] {
            for c in 0..=u8::MAX {
                assert_eq!(
                    irlap_name(a, c),
                    ngfxe_pc::irda::lap::name_of(a, c),
                    "a={a:02X} c={c:02X}"
                );
            }
        }
    }
}
