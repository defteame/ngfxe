// SPDX-License-Identifier: MPL-2.0

//! The 6600's Bluetooth module as 5.53.0's driver meets it: the start and its reason, the buffer's size, a write's
//! three steps, a read by its count, sleep and wake from either side, the menus' commands with nobody around, and the
//! section.

use ngfxe_emu_state::{load, save};
use ngfxe_part_wireless::lrb5::{
    ADDRESS, ANSWER_US, ASK, AWAKE, BOOT_US, BUFFER, BUFFERS, COMMAND_RESET, COMMAND_WAKE, FEATURES, IDLE_US, Lrb5,
    REASON, SECTION, SENT, STATE_VERSION, VERSION, WAKE_US, event, reg,
};

/// The WD2 node's steps a second.
const HZ: u64 = 26_000_000;

/// The phone's driver and the time.
struct Phone {
    now: u64,
    m: Lrb5,
}

impl Phone {
    /// The module at power-on.
    fn new() -> Phone {
        Phone {
            now: 1,
            m: Lrb5::new(HZ),
        }
    }

    fn wait(&mut self, us: u64) {
        self.now += us * HZ / 1_000_000;
        self.m.advance(self.now);
    }

    fn get(&mut self, r: u8) -> u16 {
        self.m.read(r, self.now)
    }

    fn put(&mut self, r: u8, v: u16) {
        self.m.write(r, v, self.now);
    }

    /// The driver's service of the interrupt, which must have come: `STATUS`, read once.
    fn events(&mut self) -> u16 {
        assert!(self.m.interrupt(), "the interrupt line is high");
        let v = self.get(reg::STATUS);
        assert!(!self.m.interrupt(), "the read lets the line go");
        v
    }

    /// The module started, its buffer asked.
    fn started() -> Phone {
        let mut p = Phone::new();
        p.put(reg::STATUS, 0);
        p.put(reg::STATUS, COMMAND_RESET);
        p.wait(BOOT_US);
        assert_eq!(p.events(), event::RESET | AWAKE);
        assert_eq!(p.get(reg::RESET_REASON), REASON);
        p.put(reg::BUFFER, ASK);
        p.wait(ANSWER_US);
        assert_eq!((p.events(), p.get(reg::TRANSMIT)), (event::TRANSMIT | AWAKE, BUFFER));
        p
    }

    /// The packet `bytes` to the module, a zero after its type, in the driver's three steps.
    fn write(&mut self, bytes: &[u8]) {
        let mut bytes = bytes.to_vec();
        bytes.insert(1, 0);
        let n = bytes.len() as u16;
        self.put(reg::TRANSMIT, ASK | n);
        self.wait(ANSWER_US);
        assert_eq!((self.events(), self.get(reg::TRANSMIT)), (event::TRANSMIT | AWAKE, n));
        for pair in bytes.chunks(2) {
            let lo = pair.get(1).copied().unwrap_or(0);
            self.put(reg::DATA, u16::from_be_bytes([pair[0], lo]));
        }
        self.put(reg::TRANSMIT, ASK | SENT | n);
    }

    /// The packet named to the phone, taken by its count, less the zero after its type.
    fn read(&mut self) -> Vec<u8> {
        let n = usize::from(self.get(reg::RECEIVE_COUNT));
        let mut out = Vec::new();
        while out.len() < n {
            out.extend(self.get(reg::DATA).to_be_bytes());
        }
        out.truncate(n);
        assert_eq!(out.remove(1), 0);
        out
    }

    /// A command and its event.
    fn ask(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.write(bytes);
        self.wait(ANSWER_US);
        assert_eq!(self.events(), event::TRANSMIT | event::RECEIVE | AWAKE);
        assert_eq!(self.get(reg::TRANSMIT), SENT | (bytes.len() + 1) as u16);
        self.read()
    }
}

/// Before the reset the module answers nothing; after it the reset's event, its reason and the buffer's size come.
#[test]
fn it_starts_when_the_phone_resets_it() {
    let mut p = Phone::new();
    p.put(reg::BUFFER, ASK);
    p.put(reg::STATUS, COMMAND_WAKE);
    p.wait(1_000_000);
    assert!(!p.m.interrupt());
    assert_eq!((p.get(reg::STATUS), p.get(reg::RESET_REASON)), (0, 0));
    assert_eq!(p.m.due(), u64::MAX);
    let p = Phone::started();
    assert!(p.m.awake());
}

/// A command goes in two bytes a word, a last odd one in the high half, and its event comes out by its count; bytes
/// past the count read 0.
#[test]
fn a_command_goes_in_and_its_event_comes_out() {
    let mut p = Phone::started();
    // Read BD_ADDR: five bytes with the zero, an odd number
    let [a, b, c, d, e, f] = ADDRESS;
    let answer = [0x04, 0x0E, 0x0A, 0x01, 0x09, 0x10, 0x00, a, b, c, d, e, f];
    assert_eq!(p.ask(&[0x01, 0x09, 0x10, 0x00]), answer);
    assert_eq!((p.get(reg::RECEIVE_COUNT), p.get(reg::DATA)), (0, 0));
    // Write Scan Enable: six
    assert_eq!(
        p.ask(&[0x01, 0x1A, 0x0C, 0x01, 0x03]),
        [0x04, 0x0E, 0x04, 0x01, 0x1A, 0x0C, 0x00]
    );
    assert_eq!(p.m.scan_enable(), 3);
    assert_eq!((p.m.n_packets, p.m.n_dropped, p.m.n_unknown), (2, 0, 0));
}

/// What 5.53.0's stack sends at its start, in its order: each command is answered with status 0, the questions with
/// this module's buffers, features and version and the name last written.
#[test]
fn the_stack_s_start_is_answered() {
    let mut p = Phone::started();
    let mut ask = |opcode: u16, params: &[u8]| {
        let [o0, o1] = opcode.to_le_bytes();
        let mut c = vec![0x01, o0, o1, params.len() as u8];
        c.extend(params);
        let e = p.ask(&c);
        assert_eq!(e[..2], [0x04, 0x0E]);
        assert_eq!((usize::from(e[2]), &e[4..6]), (e.len() - 3, &[o0, o1][..]));
        assert_eq!(e[6], 0, "{opcode:04X}");
        e[7..].to_vec()
    };
    assert_eq!(ask(0x1009, &[]), ADDRESS);
    assert_eq!(ask(0x0C31, &[1]), [0u8; 0]);
    assert_eq!(ask(0x0C33, &[0xA0, 0x02, 0x00, 0x20, 0x00, 0x00, 0x00]), [0u8; 0]);
    let (acl, sco, n_acl, n_sco) = BUFFERS;
    let ([a0, a1], [n0, n1], [s0, s1]) = (acl.to_le_bytes(), n_acl.to_le_bytes(), n_sco.to_le_bytes());
    assert_eq!(ask(0x1005, &[]), [a0, a1, sco, n0, n1, s0, s1]);
    assert_eq!(ask(0x0C16, &[0xA0, 0x1F]), [0u8; 0]);
    assert_eq!(ask(0x0C18, &[0x00, 0x80]), [0u8; 0]);
    assert_eq!(ask(0x0C1A, &[3]), [0u8; 0]);
    assert_eq!(ask(0x1003, &[]), FEATURES);
    assert_eq!(ask(0x1001, &[]), VERSION);
    let mut name = [0; 248];
    name[..4].copy_from_slice(b"Test");
    assert_eq!(ask(0x0C13, &name), [0u8; 0]);
    assert_eq!(ask(0x0C14, &[]), name);
    assert_eq!(p.m.n_unknown, 0);
}

/// Two commands' events: the second is named only once the first is taken, with an interrupt of its own.
#[test]
fn the_next_event_waits_for_the_one_before_it() {
    let mut p = Phone::started();
    p.write(&[0x01, 0x1A, 0x0C, 0x01, 0x03]);
    p.wait(ANSWER_US);
    let _ = p.events();
    assert_eq!(p.get(reg::RECEIVE_COUNT), 8);
    p.write(&[0x01, 0x3A, 0x0C, 0x04, 0x01, 0x33, 0x8B, 0x9E]);
    p.wait(ANSWER_US);
    assert_eq!(p.events(), event::TRANSMIT | AWAKE);
    assert_eq!(p.read()[4..6], [0x1A, 0x0C]);
    p.wait(ANSWER_US);
    assert_eq!(p.events(), event::RECEIVE | AWAKE);
    assert_eq!(p.read()[4..6], [0x3A, 0x0C]);
}

/// With nothing to do it falls asleep and says so; the phone's wake brings it back, with an event also when it was
/// awake already.
#[test]
fn it_sleeps_when_idle_and_wakes_for_the_phone() {
    let mut p = Phone::started();
    p.wait(IDLE_US);
    assert_eq!(p.events(), event::SLEEP, "both levels low");
    assert!(p.m.asleep());
    assert_eq!(p.m.due(), u64::MAX, "nothing more to do");
    for _ in 0..2 {
        p.put(reg::STATUS, 0);
        p.put(reg::STATUS, COMMAND_WAKE);
        p.wait(WAKE_US);
        assert_eq!(p.events(), event::WAKE | AWAKE);
    }
    // a write begun as it falls asleep goes on
    p.wait(IDLE_US);
    let _ = p.events();
    assert_eq!(p.ask(&[0x01, 0x09, 0x10, 0x00]).len(), 13);
    assert_eq!(p.m.n_sleeps, 2);
}

/// An inquiry ends after its own length with nobody found: the module, asleep by then, wakes to say so.
#[test]
fn an_inquiry_finds_nobody() {
    let mut p = Phone::started();
    // eight units of 1.28 s
    let e = p.ask(&[0x01, 0x01, 0x04, 0x05, 0x33, 0x8B, 0x9E, 0x08, 0x00]);
    assert_eq!(e, [0x04, 0x0F, 0x04, 0x00, 0x01, 0x01, 0x04]);
    p.wait(IDLE_US);
    assert_eq!(p.events(), event::SLEEP);
    let end = p.m.due();
    assert!(end > p.now + 10 * HZ && end < p.now + 11 * HZ);
    p.wait(10_240_000);
    assert!(!p.m.interrupt());
    p.wait(WAKE_US);
    assert_eq!(p.events(), event::WAKE | event::RECEIVE | AWAKE);
    assert_eq!(p.read(), [0x04, 0x01, 0x02, 0x00, 0x00]);
}

/// The name is kept; a command the module does not know is answered so; a packet cut short is dropped.
#[test]
fn the_name_an_unknown_command_and_a_short_packet() {
    let mut p = Phone::started();
    let mut name = vec![0x01, 0x13, 0x0C, 248];
    name.extend(b"Test");
    name.resize(4 + 248, 0);
    assert_eq!(p.ask(&name)[6], 0);
    assert_eq!(p.m.local_name(), b"Test");
    assert_eq!(p.ask(&[0x01, 0x34, 0x12, 0x00])[6], 0x01);
    p.write(&[0x01, 0x1A, 0x0C, 0x05, 0x03]);
    p.wait(ANSWER_US);
    assert_eq!(p.events(), event::TRANSMIT | AWAKE);
    assert_eq!((p.m.n_unknown, p.m.n_dropped), (1, 1));
}

/// The section round trip with an answer on its way, and the step rate as a fact compared on load.
#[test]
fn its_section_resumes_with_an_answer_on_its_way() {
    let mut p = Phone::started();
    p.write(&[0x01, 0x09, 0x10, 0x00]);
    let bytes = save("lrb5", &mut p.m).unwrap();
    let mut q = Phone {
        now: p.now,
        ..Phone::new()
    };
    load("lrb5", &mut q.m, &bytes).unwrap();
    assert_eq!(q.m, p.m);
    for x in [&mut p, &mut q] {
        x.wait(ANSWER_US);
        let _ = x.events();
    }
    assert_eq!(p.read(), q.read());
    let mut other = Lrb5::new(HZ / 2);
    assert!(load("lrb5", &mut other, &bytes).is_err());
    assert_eq!(STATE_VERSION, 1);
    let _ = SECTION;
}
