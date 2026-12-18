// SPDX-License-Identifier: MPL-2.0

//! The 6230's Bluetooth module as 05.50's stack meets it: the reset and CTS, the link's two packets, the start (ready,
//! version, a persistent key, the warm reset), the transport's first commands, sleep and wake on the lines, RTS holding
//! nothing, the padding, and the section.

use ngfxe_emu_state::{load, save};
use ngfxe_part_wireless::bc213143a::{
    ANSWER_US, BOOT_US, BUFFERS, BUSY_US, Bc213143a, READY_US, SECTION, STATE_VERSION, VERSION, WAKE_US, kind,
};

/// The TIKU node's steps a second.
const HZ: u64 = 26_000_000;

/// `us` microseconds in the node's steps.
const fn us(us: u64) -> u64 {
    us * HZ / 1_000_000
}

/// The host's lines and the time, as 05.50's stack drives them.
struct Host {
    now: u64,
    reset: bool,
    wake: bool,
    rts: bool,
}

impl Host {
    /// The module and the host at power-on: in reset, the wake-up line and RTS high.
    fn new() -> (Bc213143a, Host) {
        (
            Bc213143a::new(HZ),
            Host {
                now: 1,
                reset: false,
                wake: true,
                rts: true,
            },
        )
    }

    fn lines(&self, m: &mut Bc213143a) {
        m.lines(self.reset, self.wake, self.rts, self.now);
    }

    /// `steps` on.
    fn wait(&mut self, m: &mut Bc213143a, steps: u64) {
        self.now += steps;
        m.advance(self.now);
    }

    /// The module's bytes for the host while it may send, all taken.
    fn read(&mut self, m: &mut Bc213143a) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(b) = m.take(self.now) {
            out.push(b);
        }
        m.taken(self.now);
        out
    }

    /// A packet to the module, padded as the stack pads it; its answer once the module has had its time.
    fn ask(&mut self, m: &mut Bc213143a, p: &[u8]) -> Vec<u8> {
        self.rts = false;
        self.lines(m);
        for &b in p {
            m.give(b, self.now);
        }
        if p.len() % 2 == 1 {
            m.give(0, self.now);
        }
        self.wait(m, us(ANSWER_US));
        self.read(m)
    }

    /// The reset held, released, and the boot's CTS fall.
    fn boot(&mut self, m: &mut Bc213143a) {
        self.lines(m);
        self.wait(m, us(6_000));
        self.reset = true;
        self.lines(m);
        self.wait(m, us(BOOT_US));
    }

    /// The link's two packets, the rate's change between them.
    fn link(&mut self, m: &mut Bc213143a) {
        self.boot(m);
        let _ = self.ask(m, &LINK);
        self.wait(m, us(2 * BUSY_US));
        let _ = self.ask(m, &SLEEP);
    }

    /// The start: ready, version, the address's key, the warm reset, ready again.
    fn start(&mut self, m: &mut Bc213143a) {
        self.link(m);
        self.wait(m, us(READY_US));
        let _ = self.read(m);
        let _ = self.ask(m, &VERSION_QUERY);
        let _ = self.ask(m, &ADDRESS_KEY);
        let _ = self.ask(m, &WARM_RESET);
        self.wait(m, us(BOOT_US + READY_US));
        let _ = self.read(m);
    }
}

/// The stack's type 6, its link's configuration \[C:fw: 05.50's at `0x734DC4`\].
const LINK: [u8; 10] = [0x06, 0x08, 0x00, 0x27, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65];
/// Its type 7, the link's sleep \[C:fw: `0x734DBE`\].
const SLEEP: [u8; 4] = [0x07, 0x02, 0x55, 0x00];
/// Its version query: the vendor command on descriptor `0xF3`.
const VERSION_QUERY: [u8; 7] = [0x01, 0x00, 0xFC, 0x03, 0xF3, 0x21, 0x01];
/// A BCCMD SETREQ of persistent key 1, the Bluetooth address (four words; the address here is made up).
const ADDRESS_KEY: [u8; 29] = [
    0x01, 0x00, 0xFC, 0x19, 0xC2, 0x02, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x01, 0x00, 0x04, 0x00,
    0x08, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
];
/// The BCCMD warm reset.
const WARM_RESET: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
/// The ready event: a Command Status for opcode 0, padded.
const READY: [u8; 8] = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00];

/// In reset the module holds CTS high and its wake-up line low, and takes nothing; 2 ms after the release CTS falls and
/// its wake-up line rises.
#[test]
fn the_reset_holds_it_and_its_boot_lowers_cts() {
    let (mut m, mut h) = Host::new();
    h.lines(&mut m);
    assert!(m.cts() && !m.host_wake());
    m.give(0x06, h.now);
    assert_eq!(h.ask(&mut m, &LINK), Vec::<u8>::new());
    h.reset = true;
    h.lines(&mut m);
    h.wait(&mut m, us(BOOT_US) - 1);
    assert!(m.cts(), "still booting");
    h.wait(&mut m, 1);
    assert!(!m.cts() && m.host_wake() && m.awake());
    // the reset again: back to the start, its counts kept
    h.reset = false;
    h.lines(&mut m);
    assert!(m.cts() && !m.host_wake() && !m.awake());
}

/// The link: the type 6 back with its bytes 2 and 7 set; CTS busy 1 ms after that answer is out and free 1 ms later,
/// which sends the stack's queued type 7, back with byte 2 set to 0xCC; and busy again after it.
#[test]
fn the_link_s_two_packets_and_cts_busy_after_each() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    let a = h.ask(&mut m, &LINK);
    assert_eq!(a, [0x06, 0x08, 0x20, 0x27, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65]);
    assert!(!m.cts());
    h.wait(&mut m, us(BUSY_US));
    assert!(m.cts(), "busy");
    h.wait(&mut m, us(BUSY_US));
    assert!(!m.cts(), "free");
    assert_eq!(h.ask(&mut m, &SLEEP), [0x07, 0x02, 0xCC, 0x00]);
    h.wait(&mut m, us(BUSY_US));
    assert!(m.cts(), "busy after the type 7 too");
    h.wait(&mut m, us(BUSY_US));
    assert!(!m.cts());
}

/// The start: ready 2 ms after the link is up; the version; the address's key, which the module keeps; the warm reset
/// unanswered, then ready again.
#[test]
fn the_start_ready_version_key_and_warm_reset() {
    let (mut m, mut h) = Host::new();
    h.link(&mut m);
    assert_eq!(h.read(&mut m), Vec::<u8>::new());
    h.wait(&mut m, us(READY_US));
    assert_eq!(h.read(&mut m), READY);
    let v = h.ask(&mut m, &VERSION_QUERY);
    let mut want = vec![0x04, 0xFF, 10, 0xF3, 0x00, 0x21, 0x00, 0x01, 0x00];
    want.extend_from_slice(&VERSION);
    want.push(0);
    assert_eq!(v, want, "the echo, the code, a pad");
    let k = h.ask(&mut m, &ADDRESS_KEY);
    assert_eq!(&k[..4], &[0x04, 0xFF, 0x19, 0xC2]);
    assert_eq!(
        (k[4], k[5], k[12], k[13]),
        (0x01, 0x00, 0x00, 0x00),
        "a GETRESP, status 0"
    );
    assert_eq!(&k[6..12], &ADDRESS_KEY[7..13]);
    assert_eq!((k.len(), &k[14..28]), (28, &ADDRESS_KEY[15..29]), "even: no pad");
    assert_eq!(m.bdaddr(), [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    assert!(!m.started());
    assert_eq!(
        h.ask(&mut m, &WARM_RESET),
        Vec::<u8>::new(),
        "the warm reset is not answered"
    );
    assert!(m.started());
    h.wait(&mut m, us(BOOT_US + READY_US) - us(ANSWER_US) - 1);
    assert_eq!(h.read(&mut m), Vec::<u8>::new());
    h.wait(&mut m, 1);
    assert_eq!(h.read(&mut m), READY);
}

/// The transport's first commands, each a Command Complete: Read Buffer Size with the buffers, three with status 0; any
/// other command "Unknown HCI Command".
#[test]
fn the_transport_s_first_commands() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    let (acl, sco, nacl, nsco) = BUFFERS;
    let mut want = vec![0x04, 0x0E, 11, 0x01, 0x05, 0x10, 0x00];
    want.extend_from_slice(&acl.to_le_bytes());
    want.push(sco);
    want.extend_from_slice(&nacl.to_le_bytes());
    want.extend_from_slice(&nsco.to_le_bytes());
    assert_eq!(h.ask(&mut m, &[0x01, 0x05, 0x10, 0x00]), want, "even: no pad");
    for (cmd, op) in [
        (
            &[0x01, 0x33, 0x0C, 0x07, 0x53, 0x01, 0x40, 0x05, 0x00, 0x01, 0x00][..],
            [0x33, 0x0C],
        ),
        (&[0x01, 0x31, 0x0C, 0x01, 0x01][..], [0x31, 0x0C]),
        (&[0x01, 0x24, 0x0C, 0x03, 0x04, 0x02, 0x40][..], [0x24, 0x0C]),
    ] {
        assert_eq!(h.ask(&mut m, cmd), [0x04, 0x0E, 0x04, 0x01, op[0], op[1], 0x00, 0x00]);
    }
    // Reset: not known
    assert_eq!(
        h.ask(&mut m, &[0x01, 0x03, 0x0C, 0x00]),
        [0x04, 0x0E, 0x04, 0x01, 0x03, 0x0C, 0x01, 0x00]
    );
}

/// The controller with nobody around: Read BD_ADDR gives the address the stack wrote (the key's words read as CSR's
/// LAP, UAP and NAP); Write Local Name, Write Current IAC LAP and Write Scan Enable take status 0.
#[test]
fn the_controller_s_address_and_settings() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    // the key's words 0x2211 0x4433 0x6655 0x8877: LAP 0x114433 (its top byte the first word's low one), UAP 0x55,
    // NAP 0x8877
    assert_eq!(
        h.ask(&mut m, &[0x01, 0x09, 0x10, 0x00]),
        [
            0x04, 0x0E, 0x0A, 0x01, 0x09, 0x10, 0x00, 0x33, 0x44, 0x11, 0x55, 0x77, 0x88, 0x00
        ]
    );
    let mut name = vec![0x01, 0x13, 0x0C, 0xF8];
    name.extend_from_slice(b"Nokia 6230");
    name.resize(4 + 248, 0);
    for cmd in [
        &name[..],
        &[0x01, 0x3A, 0x0C, 0x04, 0x01, 0x33, 0x8B, 0x9E][..],
        &[0x01, 0x1A, 0x0C, 0x01, 0x03][..],
    ] {
        let a = h.ask(&mut m, cmd);
        assert_eq!(
            a,
            [0x04, 0x0E, 0x04, 0x01, cmd[1], cmd[2], 0x00, 0x00],
            "{:02X}{:02X}",
            cmd[2],
            cmd[1]
        );
    }
    assert_eq!(m.n_dropped, 0);
    assert_eq!(
        (m.local_name(), m.scan_enable()),
        (&b"Nokia 6230"[..], 0x03),
        "what the host wrote, kept"
    );
}

/// Inquiry: a Command Status at once, an Inquiry Complete with no device (its status and no responses) once its length
/// (here 8 × 1.28 s) has passed, the host interface asleep meanwhile and waking for it; Inquiry Cancel ends one at once,
/// with no Inquiry Complete.
#[test]
fn an_inquiry_finds_nobody() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    let inquiry = [0x01, 0x01, 0x04, 0x05, 0x33, 0x8B, 0x9E, 0x08, 0x00];
    assert_eq!(
        h.ask(&mut m, &inquiry),
        [0x04, 0x0F, 0x04, 0x00, 0x01, 0x01, 0x04, 0x00]
    );
    // the stack lets the module sleep meanwhile: its host interface does
    h.wake = false;
    h.lines(&mut m);
    assert!(!m.awake() && m.cts() && !m.host_wake());
    // the ask waited the answer's time already
    h.wait(&mut m, us(8 * 1_280_000) - us(ANSWER_US) - 1);
    assert_eq!(h.read(&mut m), Vec::<u8>::new());
    h.wait(&mut m, 1);
    assert!(!m.awake(), "waking for the end");
    h.wait(&mut m, us(WAKE_US));
    assert!(m.awake() && !m.cts() && m.host_wake());
    // its status and its count of responses, as Bluetooth 1.1 has them, padded
    assert_eq!(h.read(&mut m), [0x04, 0x01, 0x02, 0x00, 0x00, 0x00]);
    assert!(!m.awake(), "asleep again once its end is out, the host's line low");
    // the host wakes it for the next one; cancelled, no end comes
    h.wake = true;
    h.lines(&mut m);
    h.wait(&mut m, us(WAKE_US));
    assert_eq!(h.ask(&mut m, &inquiry).len(), 8);
    assert_eq!(
        h.ask(&mut m, &[0x01, 0x02, 0x04, 0x00]),
        [0x04, 0x0E, 0x04, 0x01, 0x02, 0x04, 0x00, 0x00]
    );
    h.wait(&mut m, us(20 * 1_280_000));
    assert_eq!(h.read(&mut m), Vec::<u8>::new());
}

/// Started, it sleeps while the host's wake-up line is low and nothing waits: CTS high, its own line low. The line's
/// rise wakes it 2 ms later, when a type 7 is answered again; the line's fall sends it back to sleep.
#[test]
fn sleep_and_wake_on_the_lines() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    assert!(m.awake(), "awake while the host's line is high");
    h.wake = false;
    h.lines(&mut m);
    assert!(!m.awake() && m.cts() && !m.host_wake());
    assert_eq!(m.n_sleeps, 1);
    h.wait(&mut m, us(1_000_000));
    h.wake = true;
    h.lines(&mut m);
    h.wait(&mut m, us(WAKE_US) - 1);
    assert!(m.cts());
    h.wait(&mut m, 1);
    assert!(!m.cts() && m.host_wake());
    assert_eq!(h.ask(&mut m, &SLEEP), [0x07, 0x02, 0xCC, 0x00]);
    h.wake = false;
    h.lines(&mut m);
    assert!(m.cts() && !m.host_wake());
    assert_eq!(m.n_sleeps, 2);
}

/// Before the start, the host's wake-up line does not send it to sleep.
#[test]
fn it_does_not_sleep_before_its_start() {
    let (mut m, mut h) = Host::new();
    h.link(&mut m);
    h.wake = false;
    h.lines(&mut m);
    assert!(m.awake() && !m.cts());
}

/// RTS holds nothing: the stack raises it at each packet's header, and the packet comes whole.
#[test]
fn rts_holds_nothing() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    for &b in &LINK {
        m.give(b, h.now);
    }
    assert!(h.rts, "the stack's RTS high");
    assert_eq!(h.read(&mut m), Vec::<u8>::new(), "not before its time");
    h.wait(&mut m, us(ANSWER_US));
    assert_eq!(h.read(&mut m).len(), LINK.len());
}

/// An odd packet's pad is skipped: the next packet starts after it.
#[test]
fn a_pad_follows_an_odd_packet() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    let a = h.ask(&mut m, &[0x01, 0x31, 0x0C, 0x01, 0x01]);
    let b = h.ask(&mut m, &[0x01, 0x24, 0x0C, 0x03, 0x04, 0x02, 0x40]);
    assert_eq!((a[4], b[4]), (0x31, 0x24));
    assert_eq!(m.n_dropped, 0);
}

/// The section round trip mid-start, and the step rate as a fact compared on load.
#[test]
fn its_section_resumes_mid_start() {
    let (mut m, mut h) = Host::new();
    h.link(&mut m);
    let bytes = save("bc213143a", &mut m).unwrap();
    let mut back = Bc213143a::new(HZ);
    load("bc213143a", &mut back, &bytes).unwrap();
    assert_eq!(back, m);
    h.wait(&mut m, us(READY_US));
    back.advance(h.now);
    let mut h2 = Host { ..h };
    assert_eq!(h.read(&mut m), h2.read(&mut back));
    let mut other = Bc213143a::new(HZ / 2);
    assert!(load("bc213143a", &mut other, &bytes).is_err());
    assert_eq!(STATE_VERSION, 1);
    let _ = (SECTION, kind::EVENT);
}
