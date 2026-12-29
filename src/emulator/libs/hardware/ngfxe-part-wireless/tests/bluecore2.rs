// SPDX-License-Identifier: MPL-2.0

//! The 7610's Bluetooth chip as 7.0642.0's driver meets it: the reset and CTS, the link's two packets, the start (ready,
//! a key, the warm reset, the version, the address's key), the padding, the controller behind it, data both ways, sleep
//! and wake on the lines, the host's RTS, and the section.

use ngfxe_bluetooth::air::{self, Body, Frame};
use ngfxe_emu_state::{load, save};
use ngfxe_part_wireless::bc213143a::{BC3_MODEL_KEY, UART_MODEL_KEY, uart_config};
use ngfxe_part_wireless::bluecore2::{
    ANSWER_US, BOOT_US, BUFFERS, BUSY_US, BlueCore2, Config, READY_US, STATE_VERSION, VERSION_TJA4, WAKE_US, WAKES_US,
};

/// The WD2 node's steps a second.
const HZ: u64 = 26_000_000;

/// `us` microseconds in the node's steps.
const fn us(us: u64) -> u64 {
    us * HZ / 1_000_000
}

const fn chip(step_hz: u64) -> BlueCore2 {
    BlueCore2::new(Config::tja4(step_hz, VERSION_TJA4))
}

/// The host's lines and the time.
#[derive(Copy, Clone)]
struct Host {
    now: u64,
    reset: bool,
    wake: bool,
    rts: bool,
}

impl Host {
    /// The chip and the host at power-on: in reset, the wake-up line low; RTS low throughout, but where a test says.
    fn new() -> (BlueCore2, Host) {
        let h = Host {
            now: 1,
            reset: false,
            wake: false,
            rts: false,
        };
        (chip(HZ), h)
    }

    fn lines(&self, m: &mut BlueCore2) {
        m.set_rts(self.rts);
        m.lines(self.reset, self.wake, self.now);
    }

    /// `steps` on, through every step the chip has work at.
    fn wait(&mut self, m: &mut BlueCore2, steps: u64) {
        let end = self.now + steps;
        while m.due() <= end {
            self.now = self.now.max(m.due());
            m.advance(self.now);
        }
        self.now = end;
    }

    /// The chip's bytes for the host while it may send, all taken.
    fn read(&self, m: &mut BlueCore2) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(b) = m.take(self.now) {
            out.push(b);
        }
        m.taken(self.now);
        out
    }

    /// A packet to the chip.
    fn tell(&self, m: &mut BlueCore2, p: &[u8]) {
        for &b in p {
            m.give(b, self.now);
        }
    }

    /// The chip's next packet, once it has had its time.
    fn next(&mut self, m: &mut BlueCore2) -> Vec<u8> {
        self.wait(m, us(ANSWER_US));
        self.read(m)
    }

    /// A packet to the chip, and its answer.
    fn ask(&mut self, m: &mut BlueCore2, p: &[u8]) -> Vec<u8> {
        self.tell(m, p);
        self.next(m)
    }

    /// The reset released, the host's wake-up line high, and the boot's CTS fall.
    fn boot(&mut self, m: &mut BlueCore2) {
        self.lines(m);
        self.now += us(6_000);
        (self.reset, self.wake) = (true, true);
        self.lines(m);
        self.wait(m, us(BOOT_US));
    }

    /// The link's two packets and the ready event.
    fn link(&mut self, m: &mut BlueCore2) {
        self.boot(m);
        assert_eq!(self.ask(m, &LINK), LINK_ANSWER);
        assert_eq!(self.ask(m, &SLEEP), SLEEP_ANSWER);
        self.wait(m, us(READY_US));
        assert_eq!(self.read(m), READY);
    }

    /// The whole start: a key, the warm reset, the version, the address's key, the warm reset again.
    fn start(&mut self, m: &mut BlueCore2) {
        self.link(m);
        for key in [&CLOCK_KEY[..], &ADDRESS_KEY[..]] {
            let a = self.ask(m, key);
            // a GETRESP, status 0
            assert_eq!((&a[..6], &a[12..14]), (&[4, 0xFF, key[3], 0xC2, 1, 0][..], &[0, 0][..]));
            assert!(self.ask(m, &WARM_RESET).is_empty());
            self.wait(m, us(BOOT_US + READY_US));
            assert_eq!(self.read(m), READY);
        }
        assert!(m.started());
    }
}

/// The driver's type 6, its link's configuration \[C:fw: `H4PlusHci.dll`\]: the divisor of its new rate, the chip's
/// clock in kHz.
const LINK: [u8; 12] = [0x06, 0x0A, 0x00, 0x45, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65, 0xFF, 0xFF];
const LINK_ANSWER: [u8; 12] = [0x06, 0x0A, 0x20, 0x45, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65, 0xFF, 0xFF];
/// Its type 7.
const SLEEP: [u8; 4] = [0x07, 0x02, 0x55, 0x00];
const SLEEP_ANSWER: [u8; 4] = [0x07, 0x02, 0xCC, 0x00];
/// A Command Status for opcode 0, padded.
const READY: [u8; 8] = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00];
/// A BCCMD SETREQ of persistent key `0x76`, one word.
const CLOCK_KEY: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x76, 0x00, 0x01, 0x00,
    0x08, 0x00, 0x01, 0x00,
];
/// A SETREQ of key 1, the address (made up here).
const ADDRESS_KEY: [u8; 29] = [
    0x01, 0x00, 0xFC, 0x19, 0xC2, 0x02, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x01, 0x00, 0x04, 0x00,
    0x08, 0x00, 0x11, 0x00, 0x33, 0x44, 0x55, 0x00, 0x77, 0x88,
];
/// That address, the LAP's low byte first: NAP `0x8877`, UAP `0x55`, LAP `0x114433`.
const ADDRESS: [u8; 6] = [0x33, 0x44, 0x11, 0x55, 0x77, 0x88];
/// The BCCMD warm reset.
const WARM_RESET: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
/// Its question for the chip's version.
const VERSION_QUERY: [u8; 7] = [0x01, 0x00, 0xFC, 0x03, 0xF3, 0x21, 0x01];
/// Read BD_ADDR.
const READ_ADDRESS: [u8; 4] = [0x01, 0x09, 0x10, 0x00];

/// Another device's page to the phone.
fn page(m: &mut BlueCore2) {
    let page = Frame {
        to: ADDRESS,
        from: [9, 9, 9, 9, 9, 9],
        body: Body::Page {
            class: [0x04, 0x01, 0x02],
            version: [1, 0, 0, 0, 0],
            features: [0; 8],
        },
    };
    let bytes = page.write();
    assert_eq!(m.controller.air_in(&bytes), bytes.len());
}
/// Its Connection Request: the caller, its class, a data link; padded.
const REQUEST: [u8; 14] = [4, 4, 10, 9, 9, 9, 9, 9, 9, 4, 1, 2, 1, 0];

/// In reset the chip holds CTS high and its wake-up line low and takes nothing; 5 ms after the release both change.
#[test]
fn the_reset_holds_it_and_its_boot_lowers_cts() {
    let (mut m, mut h) = Host::new();
    h.lines(&mut m);
    assert!(m.cts() && !m.host_wake());
    assert!(h.ask(&mut m, &LINK).is_empty());
    (h.reset, h.wake) = (true, true);
    h.lines(&mut m);
    h.wait(&mut m, us(BOOT_US) - 1);
    assert!(m.cts(), "still booting");
    h.wait(&mut m, 1);
    assert!(!m.cts() && m.host_wake() && m.awake());
    h.reset = false;
    h.lines(&mut m);
    assert!(m.cts() && !m.host_wake() && !m.awake());
}

/// CTS is busy for a millisecond after the answer to a link packet is out.
#[test]
fn cts_is_busy_after_an_answer() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    h.tell(&mut m, &LINK);
    assert_eq!((h.read(&mut m), m.due()), (vec![], h.now + us(ANSWER_US)));
    h.wait(&mut m, us(ANSWER_US));
    assert_eq!(h.read(&mut m), LINK_ANSWER);
    h.wait(&mut m, us(BUSY_US) - 1);
    assert!(!m.cts());
    h.wait(&mut m, 1);
    assert!(m.cts());
    h.wait(&mut m, us(BUSY_US));
    assert!(!m.cts());
}

/// The version as the driver takes it: a Command Status first, then the count of its characters and one of the codes it
/// knows. A variable it does not have is refused.
#[test]
fn the_version_has_its_length() {
    let (mut m, mut h) = Host::new();
    h.link(&mut m);
    assert_eq!(h.ask(&mut m, &VERSION_QUERY), [4, 0x0F, 4, 0, 1, 0x00, 0xFC, 0]);
    assert_eq!(
        h.next(&mut m),
        [4, 0xFF, 10, 0xF3, 0, 0x21, 0, 1, 4, b'0', b'6', b'c', b'c', 0]
    );
    let mut other = CLOCK_KEY;
    other[11] = 0x04;
    let a = h.ask(&mut m, &other);
    assert_eq!((a[4], &a[12..14]), (1, &[1, 0][..]));
    assert_eq!(m.n_dropped, 0);
}

/// The 9500's driver's three requests of the chip's memory, variable `0x1001`, in its order \[C:fw: `H4PlusHci.dll`,
/// `0x50246BAF`, `0x50246BC6`, `0x50246BEB`\]: the word it waits for, eight words, and the same eight to another place.
const COUNT_READ: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x00, 0x00, 0x09, 0x00, 0x01, 0xFF, 0x01, 0x10, 0x00, 0x00, 0x64, 0xD8, 0x01, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
const CELLS_READ: [u8; 37] = [
    0x01, 0x00, 0xFC, 0x21, 0xC2, 0x00, 0x00, 0x10, 0x00, 0x02, 0xFF, 0x01, 0x10, 0x00, 0x00, 0x58, 0xD8, 0x08, 0x00,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
const CELLS_WRITE: [u8; 37] = [
    0x01, 0x00, 0xFC, 0x21, 0xC2, 0x02, 0x00, 0x10, 0x00, 0x03, 0xFF, 0x01, 0x10, 0x00, 0x00, 0xEB, 0xD0, 0x08, 0x00,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// The 9500's module: its code, its revisions and features as a real one gives them, and the memory its driver reads
/// before its start is done. The driver looks at byte 17 of the vendor event's parameters, 8 or more is enough
/// (`0x50242F2C`), and takes the eight words from there on where the event has all of them (`0x50242EB8`).
#[test]
fn the_9500s_module_answers_its_drivers_questions() {
    let (_, mut h) = Host::new();
    let mut m = BlueCore2::new(uart_config(UART_MODEL_KEY, HZ).unwrap());
    h.link(&mut m);
    assert_eq!(h.ask(&mut m, &VERSION_QUERY)[1], 0x0F, "a Command Status first");
    assert_eq!(h.next(&mut m)[8..], [4, b'0', b'3', b'8', b'0', 0]);
    let a = h.ask(&mut m, &COUNT_READ);
    assert_eq!(&a[..14], &[4, 0xFF, 0x13, 0xC2, 1, 0, 9, 0, 1, 0xFF, 1, 0x10, 0, 0]);
    assert_eq!(&a[14..18], &COUNT_READ[15..19], "the place and the count come back");
    assert_eq!(a[2], 0x13);
    assert_eq!(a[3..][17..19], [8, 0], "the driver goes on");
    let a = h.ask(&mut m, &CELLS_READ);
    assert_eq!((a[2], &a[3..][17..33]), (33, &[0; 16][..]), "all eight words are there");
    assert_eq!((&a[12..14], &a[14..18]), (&[0, 0][..], &CELLS_READ[15..19]));
    let a = h.ask(&mut m, &CELLS_WRITE);
    assert_eq!((&a[3..6], &a[12..14]), (&[0xC2, 1, 0][..], &[0, 0][..]), "taken");
    // the controller behind it: Read Local Version Information, Read Local Supported Features
    let a = h.ask(&mut m, &[1, 0x01, 0x10, 0]);
    assert_eq!(&a[6..15], &[0, 1, 0x80, 0x03, 1, 10, 0, 0x80, 0x03]);
    let a = h.ask(&mut m, &[1, 0x03, 0x10, 0]);
    assert_eq!(&a[6..15], &[0, 0xBF, 0xEE, 0x0F, 0, 0, 0, 0, 0]);
}

/// The 7710's driver knows the older chip by `038` and one of 0, 1, 2: its own chip gives none of them.
#[test]
fn the_7710s_module_isn_t_taken_for_the_older_chip() {
    let (_, mut h) = Host::new();
    let mut m = BlueCore2::new(uart_config(BC3_MODEL_KEY, HZ).unwrap());
    h.start(&mut m);
    h.ask(&mut m, &VERSION_QUERY);
    let a = h.next(&mut m);
    assert_eq!((a.len(), a[8]), (14, 4));
    assert_ne!(a[9..12], *b"038");
    assert!(uart_config("bc213143a", HZ).is_none(), "the 6230's is on other lines");
}

/// A chip whose driver asks for no memory knows no such variable: the 7610's.
#[test]
fn a_chip_without_words_knows_no_memory() {
    let (mut m, mut h) = Host::new();
    h.link(&mut m);
    let a = h.ask(&mut m, &COUNT_READ);
    assert_eq!(&a[12..14], &[1, 0], "no such variable");
}

/// The class of device is a key of the driver's, and holds through the warm reset behind it: the drivers of the 7610,
/// the 9500 and the 7710 write it as such, and their stacks never by the controller's command \[C:fw; C:run\]. A real
/// 7610 is found with this one \[C:hw\].
#[test]
fn the_class_of_device_is_a_key() {
    // key 3, two words, the high one first: 0x50020C, a smartphone that offers telephony and object transfer
    const CLASS: [u8; 25] = [
        0x01, 0x00, 0xFC, 0x15, 0xC2, 0x02, 0x00, 0x0A, 0x00, 0x01, 0x00, 0x03, 0x70, 0x00, 0x00, 0x03, 0x00, 0x02,
        0x00, 0x00, 0x00, 0x50, 0x00, 0x0C, 0x02,
    ];
    const READ_CLASS: [u8; 4] = [0x01, 0x23, 0x0C, 0x00];
    for mut m in [chip(HZ), BlueCore2::new(uart_config(UART_MODEL_KEY, HZ).unwrap())] {
        let (_, mut h) = Host::new();
        h.link(&mut m);
        assert_eq!(h.ask(&mut m, &READ_CLASS)[6..], [0, 0, 0, 0]);
        assert_eq!(h.ask(&mut m, &CLASS)[12..14], [0, 0], "taken");
        assert!(h.ask(&mut m, &WARM_RESET).is_empty());
        h.wait(&mut m, us(BOOT_US + READY_US));
        assert_eq!(h.read(&mut m), READY);
        assert_eq!(h.ask(&mut m, &READ_CLASS)[6..], [0, 0x0C, 0x02, 0x50]);
    }
}

/// Started, the controller answers with the address the driver wrote, and with the chip's buffers.
#[test]
fn the_controller_has_the_address_written() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    let mut want = vec![4, 0x0E, 10, 1, 0x09, 0x10, 0];
    want.extend(ADDRESS);
    want.push(0);
    assert_eq!(h.ask(&mut m, &READ_ADDRESS), want);
    let a = h.ask(&mut m, &[0x01, 0x05, 0x10, 0x00]);
    assert_eq!(u16::from_le_bytes([a[7], a[8]]), BUFFERS.0);
    // the machine's own reset forgets it: the driver writes it at every start
    h.reset = false;
    h.lines(&mut m);
    assert_eq!(m.sends_from(), None);
}

/// Started, it sleeps while the host's wake-up line is low, wakes 5 ms after its rise, and wakes on its own for what
/// comes from the air: its line wakes the host, whose RTS is high until its port is ready for the packet.
#[test]
fn sleep_and_wake_on_the_lines_and_from_the_air() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    // inquiry and page scan on
    h.ask(&mut m, &[0x01, 0x1A, 0x0C, 0x01, 0x03]);
    h.wait(&mut m, us(2 * BUSY_US));
    h.wake = false;
    h.lines(&mut m);
    assert!(!m.awake() && m.cts() && !m.host_wake());
    h.wake = true;
    h.lines(&mut m);
    h.wait(&mut m, us(WAKE_US));
    assert!(m.awake() && !m.cts() && m.host_wake());
    (h.wake, h.rts) = (false, true);
    h.lines(&mut m);
    assert_eq!((m.awake(), m.n_sleeps), (false, 2));

    // another device asks for a link: its request wakes the chip, and the phone
    page(&mut m);
    assert_eq!(m.due(), 0);
    m.advance(h.now);
    assert!(!m.awake());
    h.wait(&mut m, us(WAKE_US));
    assert!(m.awake() && m.host_wake() && !m.cts());
    h.wait(&mut m, us(10_000));
    assert_eq!((h.read(&mut m), m.host_wake()), (vec![], true), "the host is not ready");
    h.rts = false;
    h.lines(&mut m);
    m.advance(h.now);
    assert_eq!(h.read(&mut m), REQUEST);
    assert!(!m.awake(), "asleep again, the host's line still low");
}

/// The first time after the driver opened its port its RTS stays low while the chip sleeps, and it empties the port at
/// the chip's line's rise: the packet comes a while behind that.
#[test]
fn a_host_at_rest_is_woken_before_the_packet() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    h.ask(&mut m, &[0x01, 0x1A, 0x0C, 0x01, 0x03]);
    h.wait(&mut m, us(2 * BUSY_US));
    h.wake = false;
    h.lines(&mut m);
    h.wait(&mut m, us(100_000));
    page(&mut m);
    m.advance(h.now);
    h.wait(&mut m, us(WAKE_US));
    assert_eq!((m.host_wake(), m.due()), (true, h.now + us(WAKES_US)));
    h.wait(&mut m, us(WAKES_US) - 1);
    assert!(h.read(&mut m).is_empty());
    h.wait(&mut m, 1);
    assert_eq!(h.read(&mut m), REQUEST);
}

/// Data goes through whole and unpadded inside: the longest packet the buffers name, from the host to the air. CTS is
/// busy after it too, for the driver waits for that before its next packet.
#[test]
fn the_longest_data_packet_is_taken() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    let n = usize::from(BUFFERS.0);
    let mut p = vec![2, 1, 0x20];
    p.extend((n as u16).to_le_bytes());
    p.extend((0..n).map(|k| k as u8));
    h.tell(&mut m, &p);
    let before = m.n_packets;
    assert_eq!(m.n_dropped, 0);
    assert!(h.read(&mut m).is_empty());
    let mut cts = Vec::new();
    for _ in 0..3 {
        cts.push(m.cts());
        h.wait(&mut m, us(BUSY_US));
    }
    assert_eq!(cts, [false, true, false]);
    // the next command is read from its own first byte, with a pad byte before it too
    m.give(0, h.now);
    assert_eq!(h.ask(&mut m, &READ_ADDRESS)[4..6], [0x09, 0x10]);
    assert_eq!((m.n_packets, m.n_dropped), (before + 1, 0));
}

/// Two packets behind each other: RTS rises at the first one's header, which goes whole; the second waits for its fall,
/// and the busy pulse of the packet before them doesn't. With RTS low throughout the second still leaves the host the
/// time to raise it.
#[test]
fn a_packet_begins_only_with_rts_low() {
    let (mut m, mut h) = Host::new();
    h.link(&mut m);
    h.tell(&mut m, &VERSION_QUERY);
    h.wait(&mut m, us(ANSWER_US));
    assert_eq!([0; 4].map(|_| m.take(h.now)), [4, 0x0F, 4, 0].map(Some));
    h.rts = true;
    h.lines(&mut m);
    assert_eq!(h.read(&mut m), [1, 0x00, 0xFC, 0]);
    h.wait(&mut m, us(BUSY_US));
    assert!(m.cts());
    h.wait(&mut m, us(10_000));
    assert_eq!((m.cts(), h.read(&mut m)), (false, vec![]));
    h.rts = false;
    h.lines(&mut m);
    assert_eq!(h.next(&mut m).len(), 14);

    h.tell(&mut m, &VERSION_QUERY);
    h.wait(&mut m, us(ANSWER_US));
    assert_eq!(h.read(&mut m).len(), 8);
    h.wait(&mut m, us(ANSWER_US) - 1);
    assert!(h.read(&mut m).is_empty());
    h.wait(&mut m, 1);
    assert_eq!(h.read(&mut m).len(), 14);
}

/// The section round trip mid-start, and the step rate as a fact compared on load.
#[test]
fn its_section_resumes_mid_start() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    h.ask(&mut m, &LINK);
    h.ask(&mut m, &SLEEP);
    let bytes = save("bluecore2", &mut m).unwrap();
    let mut back = chip(HZ);
    load("bluecore2", &mut back, &bytes).unwrap();
    assert_eq!(back, m);
    let mut h2 = h;
    h.wait(&mut m, us(READY_US));
    h2.wait(&mut back, us(READY_US));
    assert_eq!((h.read(&mut m), h2.read(&mut back)), (READY.to_vec(), READY.to_vec()));
    assert!(load("bluecore2", &mut chip(HZ / 2), &bytes).is_err());
    assert_eq!(STATE_VERSION, 1);
    let _ = air::EVERYONE;
}
