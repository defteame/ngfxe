// SPDX-License-Identifier: MPL-2.0

//! The 6230's Bluetooth module as 05.50's stack meets it, where it is not the 7610's chip (`tests/bluecore2.rs`): its
//! lines pace each packet, both ways, asleep too, and show its restart; it stays awake behind a packet; its version, its
//! buffers and the end of a search; and the section with RTS in it.

use ngfxe_bluetooth::air::{Body, Frame};
use ngfxe_emu_state::{load, save};
use ngfxe_part_wireless::BlueCore2;
use ngfxe_part_wireless::bc213143a::{BUFFERS, STAYS_US, VERSION, config};
use ngfxe_part_wireless::bluecore2::{ANSWER_US, BOOT_US, BUSY_US, READY_US, WAKE_US};

/// The TIKU node's steps a second.
const HZ: u64 = 26_000_000;

/// `us` microseconds in the node's steps.
const fn us(us: u64) -> u64 {
    us * HZ / 1_000_000
}

/// The host's lines and the time, as 05.50's stack drives them.
#[derive(Copy, Clone)]
struct Host {
    now: u64,
    reset: bool,
    wake: bool,
    rts: bool,
}

impl Host {
    /// The module and the host at power-on: in reset, the wake-up line and RTS high.
    fn new() -> (BlueCore2, Host) {
        let h = Host {
            now: 1,
            reset: false,
            wake: true,
            rts: true,
        };
        (BlueCore2::new(config(HZ)), h)
    }

    fn lines(&self, m: &mut BlueCore2) {
        m.set_rts(self.rts);
        m.lines(self.reset, self.wake, self.now);
    }

    /// RTS at `high`.
    fn set_rts(&mut self, m: &mut BlueCore2, high: bool) {
        self.rts = high;
        self.lines(m);
    }

    /// `steps` on, through every step the module has work at.
    fn wait(&mut self, m: &mut BlueCore2, steps: u64) {
        let end = self.now + steps;
        while m.due() <= end {
            self.now = self.now.max(m.due());
            m.advance(self.now);
        }
        self.now = end;
    }

    /// One packet of the module's, if it has begun one, with RTS raised at its header; what is on its way is taken.
    fn read(&mut self, m: &mut BlueCore2) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(b) = m.take(self.now) {
            out.push(b);
            if out.len() == 4 {
                self.set_rts(m, true);
            }
        }
        m.taken(self.now);
        out
    }

    /// A packet to the module, padded as the stack pads it.
    fn tell(&self, m: &mut BlueCore2, p: &[u8]) {
        for &b in p {
            m.give(b, self.now);
        }
        if p.len() % 2 == 1 {
            m.give(0, self.now);
        }
        m.taken(self.now);
    }

    /// The module's next packet, the host's receive set up for it.
    fn next(&mut self, m: &mut BlueCore2) -> Vec<u8> {
        self.set_rts(m, false);
        self.wait(m, us(ANSWER_US));
        self.read(m)
    }

    /// A packet to the module, and its answer.
    fn ask(&mut self, m: &mut BlueCore2, p: &[u8]) -> Vec<u8> {
        self.tell(m, p);
        self.next(m)
    }

    /// The reset released, and the boot's CTS fall.
    fn boot(&mut self, m: &mut BlueCore2) {
        self.lines(m);
        self.now += us(6_000);
        self.reset = true;
        self.lines(m);
        self.wait(m, us(BOOT_US));
    }

    /// The start: the link's two packets, ready, the version, the address's key, the warm reset, ready again.
    fn start(&mut self, m: &mut BlueCore2) {
        self.boot(m);
        assert_eq!(self.ask(m, &LINK), LINK_ANSWER);
        assert_eq!(self.ask(m, &SLEEP), SLEEP_ANSWER);
        self.wait(m, us(READY_US));
        assert_eq!(self.next(m), READY);
        let _ = (self.ask(m, &VERSION_QUERY), self.next(m));
        assert_eq!(self.ask(m, &ADDRESS_KEY).len(), 28);
        assert!(self.ask(m, &WARM_RESET).is_empty());
        self.wait(m, us(3 * BUSY_US + BOOT_US + READY_US));
        assert_eq!(self.next(m), READY);
        assert!(m.started());
        self.wait(m, us(2 * BUSY_US));
    }
}

/// The stack's type 6, its link's configuration \[C:fw: 05.50's at `0x734DC4`\].
const LINK: [u8; 10] = [0x06, 0x08, 0x00, 0x27, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65];
const LINK_ANSWER: [u8; 10] = [0x06, 0x08, 0x20, 0x27, 0x01, 0x00, 0x00, 0x44, 0x90, 0x65];
/// Its type 7, the link's sleep \[C:fw: `0x734DBE`\].
const SLEEP: [u8; 4] = [0x07, 0x02, 0x55, 0x00];
const SLEEP_ANSWER: [u8; 4] = [0x07, 0x02, 0xCC, 0x00];
/// Its version query: the vendor command on descriptor `0xF3`.
const VERSION_QUERY: [u8; 7] = [0x01, 0x00, 0xFC, 0x03, 0xF3, 0x21, 0x01];
/// A BCCMD SETREQ of persistent key 1, the Bluetooth address (four words; the address here is made up).
const ADDRESS_KEY: [u8; 29] = [
    0x01, 0x00, 0xFC, 0x19, 0xC2, 0x02, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x03, 0x70, 0x00, 0x00, 0x01, 0x00, 0x04, 0x00,
    0x08, 0x00, 0x11, 0x00, 0x33, 0x44, 0x55, 0x00, 0x77, 0x88,
];
/// That address, the LAP's low byte first.
const ADDRESS: [u8; 6] = [0x33, 0x44, 0x11, 0x55, 0x77, 0x88];
/// The BCCMD warm reset.
const WARM_RESET: [u8; 23] = [
    0x01, 0x00, 0xFC, 0x13, 0xC2, 0x02, 0x00, 0x09, 0x00, 0x00, 0x00, 0x02, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
/// The ready event: a Command Status for opcode 0, padded.
const READY: [u8; 8] = [0x04, 0x0F, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00];

/// The busy pulse of CTS comes once the answer is taken, not before it, and after a packet with no answer at once.
#[test]
fn a_pulse_of_cts_follows_every_packet() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    h.tell(&mut m, &LINK);
    // the host's receive is not set up yet: no answer, and no pulse
    h.wait(&mut m, us(10_000));
    assert_eq!((m.cts(), h.read(&mut m)), (false, vec![]));
    assert_eq!(h.next(&mut m), LINK_ANSWER);
    h.wait(&mut m, us(BUSY_US));
    assert!(m.cts(), "busy");
    h.wait(&mut m, us(BUSY_US));
    assert!(!m.cts(), "free");

    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    // data, for a link that is not there
    h.tell(&mut m, &[0x02, 0x01, 0x20, 0x02, 0x00, 0xAA, 0xBB]);
    h.wait(&mut m, us(BUSY_US));
    assert!(m.cts(), "busy after data");
    h.wait(&mut m, us(BUSY_US));
    assert!(!m.cts());
}

/// The warm reset as 05.50's stack follows it: CTS falls twice, once behind the packet's pulse, once as the restart
/// ends. The stack raises its RTS at the first fall and lowers it at the second, then the ready event comes and the
/// module can sleep.
#[test]
fn a_warm_reset_s_restart_shows_on_the_lines() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    h.ask(&mut m, &LINK);
    h.ask(&mut m, &SLEEP);
    h.wait(&mut m, us(READY_US));
    assert_eq!(h.next(&mut m), READY);
    h.wait(&mut m, us(2 * BUSY_US));
    h.wake = false;
    h.lines(&mut m);
    assert!(m.awake(), "no sleep before the start is done");
    h.tell(&mut m, &WARM_RESET);
    h.wait(&mut m, us(BUSY_US));
    assert_eq!((m.cts(), m.host_wake()), (true, true), "the packet's pulse");
    h.wait(&mut m, us(BUSY_US));
    assert_eq!((m.cts(), m.started()), (false, false), "its fall");
    h.set_rts(&mut m, true);
    h.wait(&mut m, us(BUSY_US));
    assert_eq!((m.cts(), m.host_wake()), (true, false), "the restart");
    h.wait(&mut m, us(BOOT_US));
    assert_eq!((m.cts(), m.host_wake()), (false, true), "its end");
    h.set_rts(&mut m, false);
    h.wait(&mut m, us(READY_US));
    assert_eq!((h.read(&mut m), m.n_sleeps), (READY.to_vec(), 0), "ready");
    h.wait(&mut m, us(1_000_000));
    assert_eq!((m.awake(), m.n_sleeps), (false, 1), "asleep, and no other restart");
}

/// The host's wake-up line low, the module stays awake [`STAYS_US`] behind a packet's last byte, either way, for the
/// stack takes a short packet's end that late; a next packet has it start over.
#[test]
fn it_stays_awake_behind_a_packet() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    h.wake = false;
    h.lines(&mut m);
    let ends = us(ANSWER_US) + us(STAYS_US);
    for _ in 0..2 {
        assert_eq!(h.ask(&mut m, &[1, 0x1A, 0x0C, 1, 3])[..2], [4, 0x0E]);
        h.wait(&mut m, ends - 1);
        assert!(m.awake() && m.host_wake() && !m.cts());
    }
    h.wait(&mut m, 1);
    assert_eq!((m.awake(), m.host_wake(), m.cts()), (false, false, true));
    assert_eq!(m.n_sleeps, 1);
}

/// Two packets behind each other wait for RTS one by one: the version's Command Status and its event, with a code
/// outside the six the firmware knows.
#[test]
fn a_packet_begins_only_with_rts_low() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    h.ask(&mut m, &LINK);
    h.ask(&mut m, &SLEEP);
    h.wait(&mut m, us(READY_US));
    assert_eq!(h.next(&mut m), READY);
    assert_eq!(h.ask(&mut m, &VERSION_QUERY), [4, 0x0F, 4, 0, 1, 0x00, 0xFC, 0]);
    // RTS rose at its header: the next one waits, and the busy pulse behind the first goes on
    h.wait(&mut m, us(BUSY_US));
    assert!(m.cts());
    h.wait(&mut m, us(10_000));
    assert_eq!((m.cts(), m.sends_from()), (false, None));
    let mut want = vec![4, 0xFF, 10, 0xF3, 0, 0x21, 0, 1, 4];
    want.extend(VERSION);
    want.push(0);
    assert_eq!(h.next(&mut m), want);
    // RTS left low, the next packet still leaves the host the time to raise it
    h.tell(&mut m, &VERSION_QUERY);
    h.set_rts(&mut m, false);
    h.wait(&mut m, us(ANSWER_US));
    while m.take(h.now).is_some() {}
    m.taken(h.now);
    assert_eq!(m.sends_from(), None);
    h.wait(&mut m, us(ANSWER_US) - 1);
    assert_eq!(m.sends_from(), None);
    h.wait(&mut m, 1);
    assert!(m.sends_from().is_some());
}

/// Read Buffer Size has the module's own buffers, and the longest data they name is taken.
#[test]
fn its_buffers() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    let (acl, sco, acl_n, sco_n) = BUFFERS;
    let mut want = vec![4, 0x0E, 11, 1, 0x05, 0x10, 0];
    want.extend(acl.to_le_bytes());
    want.push(sco);
    want.extend(acl_n.to_le_bytes());
    want.extend(sco_n.to_le_bytes());
    assert_eq!(h.ask(&mut m, &[1, 0x05, 0x10, 0]), want);
    let mut p = vec![2, 1, 0x20];
    p.extend(acl.to_le_bytes());
    p.resize(5 + usize::from(acl), 7);
    h.tell(&mut m, &p);
    assert_eq!(m.n_dropped, 0);
    assert_eq!(h.ask(&mut m, &[1, 0x09, 0x10, 0])[7..13], ADDRESS);
}

/// A search in an empty room ends with its status and the count of its answers, and wakes the module for that.
#[test]
fn the_end_of_a_search_carries_its_count() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    // the general code, 8 units of 1.28 s
    let a = h.ask(&mut m, &[1, 0x01, 0x04, 5, 0x33, 0x8B, 0x9E, 8, 0]);
    assert_eq!(a, [4, 0x0F, 4, 0, 1, 0x01, 0x04, 0]);
    h.wake = false;
    h.lines(&mut m);
    h.wait(&mut m, us(2 * STAYS_US));
    assert!(!m.awake());
    h.wait(&mut m, us(8 * 1_280_000));
    assert!(m.awake() && m.host_wake());
    assert_eq!(h.next(&mut m), [4, 0x01, 2, 0, 0, 0]);
    h.wait(&mut m, us(2 * STAYS_US));
    assert!(!m.awake(), "asleep again, the host's line still low");
}

/// Asleep with RTS high, the module wakes for what comes from the air and waits for the host's receive.
#[test]
fn it_wakes_with_rts_high_and_waits() {
    let (mut m, mut h) = Host::new();
    h.start(&mut m);
    h.ask(&mut m, &[1, 0x1A, 0x0C, 1, 3]);
    h.wake = false;
    h.set_rts(&mut m, true);
    h.wait(&mut m, us(2 * STAYS_US));
    assert!(!m.awake() && m.cts() && !m.host_wake());
    let page = Frame {
        to: ADDRESS,
        from: [9; 6],
        body: Body::Page {
            class: [0x04, 0x01, 0x02],
            version: [1, 0, 0, 0, 0],
            features: [0; 8],
        },
    };
    let bytes = page.write();
    assert_eq!(m.controller.air_in(&bytes), bytes.len());
    h.wait(&mut m, us(WAKE_US));
    assert!(m.awake() && m.host_wake() && !m.cts());
    h.wait(&mut m, us(100_000));
    assert!(m.awake(), "a packet waits");
    assert_eq!((m.sends_from(), h.read(&mut m)), (None, vec![]));
    assert_eq!(h.next(&mut m)[..3], [4, 4, 10]);
    h.wait(&mut m, us(2 * STAYS_US));
    assert!(!m.awake());
}

/// The section, with an answer that waits for RTS, goes on as it was.
#[test]
fn its_section_keeps_what_waits() {
    let (mut m, mut h) = Host::new();
    h.boot(&mut m);
    h.tell(&mut m, &LINK);
    h.wait(&mut m, us(5_000));
    let bytes = save("bluecore2", &mut m).unwrap();
    let mut back = BlueCore2::new(config(HZ));
    load("bluecore2", &mut back, &bytes).unwrap();
    assert_eq!(back, m);
    let mut h2 = h;
    assert_eq!(
        (h.next(&mut m), h2.next(&mut back)),
        (LINK_ANSWER.to_vec(), LINK_ANSWER.to_vec())
    );
    assert_eq!(back, m);
}
