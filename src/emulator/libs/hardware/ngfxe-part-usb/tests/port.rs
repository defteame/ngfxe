// SPDX-License-Identifier: MPL-2.0

//! The PC's port against the controller with a small device's software behind it: what the PC asks for comes back, at
//! the bus's pace, and the same each time.

use ngfxe_part_usb::isp1182::{Isp1182, command, interrupt, mode, status};
use ngfxe_part_usb::port::{DEBOUNCE_NS, IDLE_NS, Port, RESET_NS};
use ngfxe_usb::bus::{Device, Given, Handshake, PACKET_MAX, SETUP_LEN, TO_HOST, transaction_ns};
use ngfxe_usb::cable::{DATA_MAX, Outcome, Pipe, RESYNC, Report, Request, length};

const HZ: u64 = 104_000_000;
const MS: u64 = HZ / 1000;

const fn pipe(endpoint: u8) -> Pipe {
    Pipe {
        address: 0,
        endpoint,
        packet: 64,
        interval: 0,
    }
}

/// A device: endpoint 1 to the host gives back what endpoint 2 took, upper case; a control request `0xC0 1` gives 100
/// bytes, one to the device is kept, any other is stalled.
struct Bench {
    chip: Isp1182,
    port: Box<Port>,
    now: u64,
    /// The software answers.
    works: bool,
    kept: Vec<u8>,
    left: Vec<u8>,
    echo: Vec<Vec<u8>>,
    heard: Vec<u8>,
}

impl Bench {
    fn new() -> Bench {
        let mut b = Bench {
            chip: Isp1182::new(HZ),
            port: Box::new(Port::new(HZ)),
            now: 0,
            works: true,
            kept: Vec::new(),
            left: Vec::new(),
            echo: Vec::new(),
            heard: Vec::new(),
        };
        b.chip.set_cable(true, 0);
        b.write(command::WRITE_ENABLE, &0xF07u32.to_le_bytes());
        b.write(command::WRITE_MODE, &[mode::INTENA | mode::SOFTCT]);
        b
    }

    fn write(&mut self, c: u8, data: &[u8]) {
        self.chip.write(true, c, self.now);
        for &d in data {
            self.chip.write(false, d, self.now);
        }
    }

    fn read(&mut self, c: u8, n: usize) -> Vec<u8> {
        self.chip.write(true, c, self.now);
        (0..n).map(|_| self.chip.read(false)).collect()
    }

    fn send(&mut self, i: u8, b: &[u8]) {
        let mut all = (b.len() as u16).to_le_bytes().to_vec();
        all.extend_from_slice(b);
        self.write(command::WRITE_BUFFER | i, &all);
        self.write(command::VALIDATE | i, &[]);
    }

    fn fetch(&mut self, i: u8) -> Vec<u8> {
        self.chip.write(true, command::READ_BUFFER | i, self.now);
        let n = u16::from_le_bytes([self.chip.read(false), self.chip.read(false)]);
        (0..n).map(|_| self.chip.read(false)).collect()
    }

    /// The software's interrupt routine.
    fn serve(&mut self) {
        while self.works && !self.chip.int_n() {
            let v = u32::from_le_bytes(self.read(command::INTERRUPT, 4).try_into().unwrap());
            if v & interrupt::RESET != 0 {
                for i in 0..16 {
                    let config = [0x83, 0xC3, 0xC3, 0x83].get(usize::from(i)).copied().unwrap_or(0);
                    self.write(command::WRITE_CONFIG | i, &[config]);
                }
            }
            for i in 0..4u8 {
                if v & (interrupt::ENDPOINT << i) != 0 {
                    let s = self.read(command::STATUS | i, 1)[0];
                    self.endpoint(i, s);
                }
            }
        }
    }

    fn endpoint(&mut self, i: u8, s: u8) {
        match i {
            0 if s & status::SETUP != 0 => {
                let p = self.fetch(0);
                self.write(command::ACKNOWLEDGE_SETUP, &[]);
                self.write(command::CLEAR, &[]);
                self.kept.clear();
                match (p[0], p[1]) {
                    (0xC0, 1) => {
                        self.left = (0..100).collect();
                        self.more();
                    }
                    (0x40, _) if p[6] != 0 => {}
                    (0x40, _) => self.send(1, &[]),
                    _ => {
                        self.write(command::STALL, &[]);
                        self.write(command::STALL | 1, &[]);
                    }
                }
            }
            0 if s & status::FULL != 0 => {
                let p = self.fetch(0);
                self.write(command::CLEAR, &[]);
                self.kept.extend_from_slice(&p);
                if p.len() < 64 && !p.is_empty() {
                    self.send(1, &[]);
                }
            }
            1 => self.more(),
            2 => self.echo(),
            3 => {
                let p = self.fetch(3);
                self.write(command::CLEAR | 3, &[]);
                self.echo.push(p.to_ascii_uppercase());
                if self.echo.len() == 1 {
                    self.send(2, &p.to_ascii_uppercase());
                }
            }
            _ => {}
        }
    }

    fn more(&mut self) {
        if !self.left.is_empty() {
            let n = self.left.len().min(64);
            let p: Vec<u8> = self.left.drain(..n).collect();
            self.send(1, &p);
        }
    }

    fn echo(&mut self) {
        self.echo.remove(0);
        if let Some(p) = self.echo.first().cloned() {
            self.send(2, &p);
        }
    }

    fn ask(&mut self, r: Request<'_>) {
        let (head, data) = r.write();
        // in pieces, as a link brings them
        for piece in [&head[..1], &head[1..], data] {
            assert_eq!(self.port.offer(piece), piece.len());
        }
    }

    /// The machine to `until`, at the dues.
    fn run(&mut self, until: u64) {
        loop {
            self.port.advance(self.now, &mut self.chip);
            self.serve();
            let mut b = [0; 37];
            let n = self.port.collect(&mut b);
            self.heard.extend_from_slice(&b[..n]);
            if n != 0 {
                continue;
            }
            let due = self.port.due(&self.chip).max(self.now);
            if due > until {
                self.now = until;
                return;
            }
            self.now = due;
        }
    }

    /// The reports so far, each as a frame.
    fn reports(&mut self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        while let Some(n) = length(&self.heard).filter(|&n| n <= self.heard.len()) {
            out.push(self.heard.drain(..n).collect());
        }
        assert!(self.heard.is_empty(), "a frame cut short");
        out
    }

    fn report(&mut self, ms: u64) -> Vec<u8> {
        self.run(self.now + ms * MS);
        let mut all = self.reports();
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    /// Plugged into a PC, and the bus reset.
    fn up() -> Bench {
        let mut b = Bench::new();
        b.ask(Request::Attach);
        assert_eq!(Report::read(&b.report(1)), Some(Report::Port { connected: false }));
        assert_eq!(Report::read(&b.report(120)), Some(Report::Port { connected: true }));
        b.ask(Request::Reset);
        assert_eq!(Report::read(&b.report(80)), Some(Report::Reset));
        b
    }
}

fn ended<'a>(endpoint: u8, outcome: Outcome, sent: u16, data: &'a [u8]) -> Option<Report<'a>> {
    Some(Report::Ended {
        address: 0,
        endpoint,
        outcome,
        sent,
        data,
    })
}

const fn control<'a>(setup: [u8; 8], data: &'a [u8]) -> Request<'a> {
    Request::Control {
        address: 0,
        packet: 64,
        setup,
        data,
    }
}

#[test]
fn a_cable_with_no_pc_is_an_idle_bus() {
    let mut b = Bench::new();
    b.works = false;
    let idle = IDLE_NS * HZ / 1_000_000_000;
    b.run(idle - 1);
    assert!(b.chip.int_n());
    b.run(idle);
    assert!(!b.chip.int_n());
    assert_eq!(b.port.due(&b.chip), DEBOUNCE_NS * HZ / 1_000_000_000);
    b.run(1000 * MS);
    assert_eq!(b.port.due(&b.chip), u64::MAX, "nothing more to do");
}

#[test]
fn control_transfers_go_both_ways_and_stall() {
    let mut b = Bench::up();
    b.ask(control([0xC0, 1, 0, 0, 0, 0, 200, 0], &[]));
    let want: Vec<u8> = (0..100).collect();
    assert_eq!(Report::read(&b.report(1)), ended(0, Outcome::Done, 0, &want));
    b.ask(control([0xC0, 1, 0, 0, 0, 0, 64, 0], &[]));
    b.left.clear();
    assert_eq!(Report::read(&b.report(1)), ended(0, Outcome::Done, 0, &want[..64]));
    b.left.clear();
    b.ask(control([0x40, 9, 0, 0, 0, 0, 70, 0], &[5; 70]));
    assert_eq!(Report::read(&b.report(1)), ended(0, Outcome::Done, 70, &[]));
    assert_eq!(b.kept, [5; 70]);
    b.ask(control([0x40, 9, 0, 0, 0, 0, 0, 0], &[]));
    assert_eq!(Report::read(&b.report(1)), ended(0, Outcome::Done, 0, &[]));
    b.ask(control([0x80, 6, 0, 1, 0, 0, 8, 0], &[]));
    assert_eq!(Report::read(&b.report(1)), ended(0, Outcome::Stalled, 0, &[]));
    // and the next one goes through
    b.ask(control([0x40, 9, 0, 0, 0, 0, 0, 0], &[]));
    assert_eq!(Report::read(&b.report(1)), ended(0, Outcome::Done, 0, &[]));
}

#[test]
fn bulk_data_goes_there_and_back_at_the_bus_pace() {
    let mut b = Bench::up();
    let text: Vec<u8> = (0..1000u32).map(|i| b'a' + (i % 26) as u8).collect();
    let from = b.now;
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 1),
        most: 2048,
    });
    b.ask(Request::Out {
        pipe: pipe(2),
        data: &text,
    });
    b.run(from + 10 * MS);
    let all = b.reports();
    assert_eq!(all.len(), 2);
    assert_eq!(Report::read(&all[0]), ended(2, Outcome::Done, 1000, &[]));
    assert_eq!(
        Report::read(&all[1]),
        ended(TO_HOST | 1, Outcome::Done, 0, &text.to_ascii_uppercase())
    );
    // sixteen packets each way take at least their time on the wire
    let mut b = Bench::up();
    let from = b.now;
    b.ask(Request::Out {
        pipe: pipe(2),
        data: &text,
    });
    let wire = 15 * transaction_ns(64) * HZ / 1_000_000_000;
    b.run(from + wire);
    assert!(b.reports().is_empty());
}

/// A device whose data ends with a full packet and no empty one after it: the request ends a frame later with what there
/// is, and one that asks for no more than came ends at once.
#[test]
fn data_that_ends_with_a_full_packet_is_told_after_a_frame() {
    let mut b = Bench::up();
    let text = [b'x'; 128];
    for (most, wait) in [(2048, true), (128, false)] {
        b.ask(Request::In {
            pipe: pipe(TO_HOST | 1),
            most,
        });
        b.ask(Request::Out {
            pipe: pipe(2),
            data: &text,
        });
        // two packets each way and their gaps
        let from = b.now;
        b.run(from + MS);
        let all = b.reports();
        assert_eq!(all.len(), if wait { 1 } else { 2 });
        assert_eq!(Report::read(&all[0]), ended(2, Outcome::Done, 128, &[]));
        let last = if wait { b.report(1) } else { all[1].clone() };
        assert_eq!(Report::read(&last), ended(TO_HOST | 1, Outcome::Done, 0, &[b'X'; 128]));
        assert_eq!(b.port.due(&b.chip), u64::MAX);
    }
}

#[test]
fn an_empty_packet_goes_as_one() {
    let mut b = Bench::up();
    b.ask(Request::Out {
        pipe: pipe(2),
        data: &[],
    });
    assert_eq!(Report::read(&b.report(1)), ended(2, Outcome::Done, 0, &[]));
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 1),
        most: 64,
    });
    assert_eq!(Report::read(&b.report(1)), ended(TO_HOST | 1, Outcome::Done, 0, &[]));
}

#[test]
fn a_request_waits_and_can_be_taken_back() {
    let mut b = Bench::up();
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 1),
        most: 64,
    });
    let from = b.now;
    b.run(from + 1000 * MS);
    assert!(b.reports().is_empty());
    assert_eq!(b.port.due(&b.chip), u64::MAX, "waiting costs nothing");
    b.ask(Request::Cancel {
        address: 0,
        endpoint: TO_HOST | 1,
        afresh: false,
    });
    b.ask(Request::Out {
        pipe: pipe(2),
        data: b"x",
    });
    assert_eq!(Report::read(&b.report(1)), ended(2, Outcome::Done, 1, &[]));
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 1),
        most: 64,
    });
    assert_eq!(Report::read(&b.report(1)), ended(TO_HOST | 1, Outcome::Done, 0, b"X"));
}

#[test]
fn an_endpoint_that_is_not_there_is_silent() {
    let mut b = Bench::up();
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 9),
        most: 64,
    });
    assert_eq!(Report::read(&b.report(1)), ended(TO_HOST | 9, Outcome::Silent, 0, &[]));
}

#[test]
fn an_interrupt_endpoint_is_tried_at_its_interval() {
    let mut b = Bench::up();
    let p = Pipe {
        interval: 10,
        ..pipe(TO_HOST | 1)
    };
    for n in 0..3 {
        b.ask(Request::Out {
            pipe: pipe(2),
            data: b"tick",
        });
        b.ask(Request::In { pipe: p, most: 64 });
        let from = b.now;
        b.run(from + 5 * MS);
        assert_eq!(b.reports().len(), if n == 0 { 2 } else { 1 }, "{n}");
        b.run(from + 11 * MS);
        assert_eq!(b.reports().len(), usize::from(n != 0), "{n}");
        b.now -= 6 * MS;
    }
}

#[test]
fn a_cable_pulled_out_ends_what_is_under_way() {
    let mut b = Bench::up();
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 1),
        most: 64,
    });
    b.run(b.now + MS);
    b.chip.set_cable(false, b.now);
    b.run(b.now + MS);
    let all = b.reports();
    assert_eq!(all.len(), 2);
    assert_eq!(Report::read(&all[0]), ended(TO_HOST | 1, Outcome::Gone, 0, &[]));
    assert_eq!(Report::read(&all[1]), Some(Report::Port { connected: false }));
    b.ask(Request::In {
        pipe: pipe(TO_HOST | 1),
        most: 64,
    });
    assert_eq!(Report::read(&b.report(1)), ended(TO_HOST | 1, Outcome::Gone, 0, &[]));
    b.ask(Request::Reset);
    assert_eq!(Report::read(&b.report(1)), Some(Report::Port { connected: false }));
}

/// A PC that comes anew hears of nothing asked before, and goes on with the device as it is set up: the packet after the
/// first is DATA1, whoever asks. A reset takes its time, and the endpoints are at their start after it.
#[test]
fn a_pc_that_comes_anew_starts_over() {
    let mut b = Bench::up();
    b.ask(Request::Out {
        pipe: pipe(2),
        data: b"one",
    });
    assert_eq!(b.report(1).len(), 8);
    b.ask(Request::Attach);
    assert_eq!(Report::read(&b.report(1)), Some(Report::Port { connected: true }));
    b.ask(Request::Out {
        pipe: pipe(2),
        data: b" and two",
    });
    assert_eq!(Report::read(&b.report(1)), ended(2, Outcome::Done, 8, &[]));
    assert_eq!(b.echo, [b"ONE".to_vec(), b" AND TWO".to_vec()]);
    b.echo.clear();
    let from = b.now;
    b.ask(Request::Reset);
    b.run(from + RESET_NS * HZ / 1_000_000_000 - 1);
    assert!(b.reports().is_empty());
    assert_eq!(Report::read(&b.report(1)), Some(Report::Reset));
    b.ask(Request::Out {
        pipe: pipe(2),
        data: b"two",
    });
    assert_eq!(Report::read(&b.report(1)), ended(2, Outcome::Done, 3, &[]));
}

/// Bytes that are no request are counted and pass; the next request is read.
#[test]
fn nonsense_does_no_harm() {
    let mut b = Bench::up();
    b.port.offer(&[0, 0, 0x55, 0, 0, 0x99, 2, 0, 1, 2]);
    b.port.offer(&[7, 0xFF, 0xFF]);
    b.port.offer(&vec![7; 0xFFFF]);
    assert_eq!(b.port.n_refused, 3);
    b.ask(Request::Attach);
    assert_eq!(Report::read(&b.report(1)), Some(Report::Port { connected: true }));
    // a frame that another PC left unfinished
    let long = [7; DATA_MAX];
    let (head, data) = Request::Out {
        pipe: pipe(2),
        data: &long,
    }
    .write();
    for cut in [1, 2, 3, 9, 500] {
        let whole = [&head[..], data].concat();
        b.port.offer(&whole[..cut]);
        b.port.offer(&[0; RESYNC]);
        b.ask(Request::Attach);
        assert_eq!(
            Report::read(&b.report(1)),
            Some(Report::Port { connected: true }),
            "{cut}"
        );
    }
}

/// A controller that shows its software a reset's beginning and its end.
#[derive(Default)]
struct Watcher {
    begun: Vec<u64>,
    over: Vec<u64>,
    now: u64,
}

impl Device for Watcher {
    fn connected(&self) -> bool {
        true
    }
    fn reset(&mut self) {
        self.begun.push(self.now);
    }
    fn reset_over(&mut self) {
        self.over.push(self.now);
    }
    fn suspend(&mut self, _: bool) {}
    fn ready(&self, _: u8, _: u8) -> bool {
        false
    }
    fn setup(&mut self, _: u8, _: &[u8; SETUP_LEN]) -> Handshake {
        Handshake::Silent
    }
    fn take(&mut self, _: u8, _: u8, _: bool, _: &[u8]) -> Handshake {
        Handshake::Silent
    }
    fn give(&mut self, _: u8, _: u8, _: &mut [u8; PACKET_MAX]) -> Given {
        Given::Silent
    }
}

#[test]
fn a_reset_has_a_beginning_and_an_end() {
    let (mut port, mut dev) = (Port::new(HZ), Watcher::default());
    port.advance(0, &mut dev);
    dev.now = port.due(&dev).max(DEBOUNCE_NS / 1_000_000 * MS);
    port.advance(dev.now, &mut dev);
    port.offer(&Request::Reset.write().0);
    port.advance(dev.now, &mut dev);
    let end = port.due(&dev);
    assert_eq!((dev.begun.len(), dev.over.len()), (1, 0));
    dev.now = end;
    port.advance(end, &mut dev);
    assert_eq!(dev.over, [dev.begun[0] + RESET_NS / 1_000_000 * MS]);
}
