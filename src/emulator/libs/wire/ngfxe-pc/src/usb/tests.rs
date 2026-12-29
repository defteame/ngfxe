// SPDX-License-Identifier: MPL-2.0

//! A PC's jobs over the USB cable, with a phone at its other end that is set up as a phone is: a modem, and two OBEX
//! functions of which the second gives the files.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_usb::cable::{self, Outcome, Report, Request};

use super::descriptor::{self, Configuration, Device};
use super::pipe::Pair;
use super::serial::Serial;
use super::session;
use crate::Error;
use crate::files::{FileAnswer, FileStep, Service};
use crate::io::{Io, Line as _, Task};
use crate::testing::Phone;

const DEVICE: [u8; 18] = [18, 1, 0, 2, 2, 0, 0, 64, 0x21, 4, 0x11, 4, 0, 1, 1, 2, 0, 1];

/// An interface's descriptor, one setting of it.
fn interface(n: u8, setting: u8, ends: u8, class: [u8; 3]) -> Vec<u8> {
    named(n, setting, ends, class, 0)
}

/// The same with the number of the text that names it.
fn named(n: u8, setting: u8, ends: u8, class: [u8; 3], text: u8) -> Vec<u8> {
    vec![9, 4, n, setting, ends, class[0], class[1], class[2], text]
}

/// A bulk endpoint's.
fn bulk(address: u8) -> Vec<u8> {
    vec![7, 5, address, 2, 64, 0, 0]
}

/// The functional descriptors of a control interface: the header and the union with `data`.
fn functional(control: u8, data: u8) -> Vec<u8> {
    vec![5, 0x24, 0, 0x10, 1, 5, 0x24, 6, control, data]
}

/// The phone's configuration: a modem at interfaces 0 and 1, OBEX at 2 and 3 and at 4 and 5.
fn configuration() -> Vec<u8> {
    configuration_of([0; 2])
}

/// The same with the numbers of the texts that name the OBEX functions.
fn configuration_of(texts: [u8; 2]) -> Vec<u8> {
    let mut b = vec![9, 2, 0, 0, 6, 1, 0, 0xC0, 0];
    b.extend(interface(0, 0, 1, [2, 2, 1]));
    b.extend(functional(0, 1));
    b.extend([7, 5, 0x81, 3, 16, 0, 10]);
    b.extend(interface(1, 0, 2, [0x0A, 0, 0]));
    b.extend([bulk(0x82), bulk(0x02)].concat());
    for ((n, e), text) in [(2, 3), (4, 4)].into_iter().zip(texts) {
        b.extend(named(n, 0, 0, [2, 0x0B, 0], text));
        b.extend(functional(n, n + 1));
        b.extend(interface(n + 1, 0, 0, [0x0A, 0, 0]));
        b.extend(interface(n + 1, 1, 2, [0x0A, 0, 0]));
        b.extend([bulk(0x80 | e), bulk(e)].concat());
    }
    let len = (b.len() as u16).to_le_bytes();
    b[2..4].copy_from_slice(&len);
    b
}

fn string(n: u8) -> Vec<u8> {
    let units: Vec<u16> = match n {
        0 => vec![0x0409],
        1 => "Maker".encode_utf16().collect(),
        3 => "SYNCML-SYNC-CLIENT-INIT".encode_utf16().collect(),
        4 => "PC Suite Services".encode_utf16().collect(),
        _ => "Phone".encode_utf16().collect(),
    };
    let mut b = vec![2 + 2 * units.len() as u8, 3];
    b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    b
}

/// The phone and the port it is plugged into.
struct Plug {
    here: bool,
    running: bool,
    address: u8,
    configuration: u8,
    settings: [u8; 6],
    /// The numbers of its OBEX functions' texts.
    texts: [u8; 2],
    /// Resets and, with their SETUP packets, the control transfers it has seen.
    resets: usize,
    seen: Vec<[u8; 8]>,
    /// The first control transfers that get no answer.
    deaf: usize,
    /// The first packets its files' program loses.
    loses: usize,
    frame: Vec<u8>,
    /// The length of each request to an endpoint, in order.
    outs: Vec<(u8, usize)>,
    /// What has come to the endpoint of each number, and what waits for the PC.
    got: [Vec<u8>; 5],
    gives: [Vec<u8>; 5],
    /// The PC waits for data, up to so many bytes.
    wanted: [usize; 5],
    files: Phone,
    out: Vec<u8>,
}

impl Plug {
    fn new() -> Plug {
        Plug {
            here: true,
            running: false,
            address: 0,
            configuration: 0,
            settings: [0; 6],
            texts: [0; 2],
            resets: 0,
            seen: Vec::new(),
            deaf: 0,
            loses: 0,
            frame: Vec::new(),
            outs: Vec::new(),
            got: Default::default(),
            gives: Default::default(),
            wanted: [0; 5],
            files: Phone::new(1024),
            out: Vec::new(),
        }
    }

    fn tell(&mut self, r: &Report<'_>) {
        let (head, data) = r.write();
        self.out.extend_from_slice(&head);
        self.out.extend_from_slice(data);
    }

    fn end(&mut self, endpoint: u8, outcome: Outcome, sent: usize, data: &[u8]) {
        self.tell(&Report::Ended {
            address: self.address,
            endpoint,
            outcome,
            sent: sent as u16,
            data,
        });
    }

    /// Bytes from the PC.
    fn hear(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.frame.is_empty() && b == 0 {
                continue;
            }
            self.frame.push(b);
            if cable::length(&self.frame) == Some(self.frame.len()) {
                let f = core::mem::take(&mut self.frame);
                self.ask(&Request::read(&f).expect("a request"));
            }
        }
    }

    fn ask(&mut self, r: &Request<'_>) {
        match *r {
            Request::Attach => {
                self.wanted = [0; 5];
                self.tell(&Report::Port { connected: self.here });
            }
            Request::Reset if self.here => {
                self.resets += 1;
                (self.running, self.address, self.configuration) = (true, 0, 0);
                self.tell(&Report::Reset);
            }
            Request::Reset => self.tell(&Report::Port { connected: false }),
            Request::Control {
                address, setup, data, ..
            } => {
                if !self.running {
                    return self.end(0, Outcome::Gone, 0, &[]);
                }
                if address != self.address || self.deaf > 0 {
                    self.deaf = self.deaf.saturating_sub(1);
                    return self.end(0, Outcome::Silent, 0, &[]);
                }
                self.seen.push(setup);
                match self.control(setup) {
                    Some(b) => {
                        let len = b.len().min(usize::from(u16::from_le_bytes([setup[6], setup[7]])));
                        self.end(0, Outcome::Done, data.len(), &b[..len]);
                    }
                    None => self.end(0, Outcome::Stalled, 0, &[]),
                }
                if setup[..2] == [0, 5] {
                    self.address = setup[2];
                }
            }
            Request::Out { pipe, data } => {
                assert_eq!(pipe.address, self.address);
                self.end(pipe.endpoint, Outcome::Done, data.len(), &[]);
                self.outs.push((pipe.endpoint, data.len()));
                self.got[usize::from(pipe.endpoint)].extend_from_slice(data);
                // its programs read a transfer to its end, a packet that isn't full
                if data.is_empty() || !data.len().is_multiple_of(64) {
                    self.work();
                }
            }
            Request::In { pipe, most } => {
                self.wanted[usize::from(pipe.endpoint & 15)] = most.into();
                self.give();
            }
            Request::Cancel { endpoint, .. } if endpoint & 0x80 != 0 => {
                self.wanted[usize::from(endpoint & 15)] = 0;
            }
            Request::Cancel { .. } => {}
        }
    }

    /// The answer to a control transfer; `None` refuses it.
    fn control(&mut self, s: [u8; 8]) -> Option<Vec<u8>> {
        Some(match s {
            [0x80, 6, _, 1, ..] => DEVICE.to_vec(),
            [0x80, 6, _, 2, ..] => configuration_of(self.texts),
            [0x80, 6, n, 3, ..] => string(n),
            [0x80, 8, ..] => vec![self.configuration],
            [0, 9, n, ..] => {
                self.configuration = n;
                Vec::new()
            }
            [1, 11, setting, _, n, ..] if setting <= 1 => {
                self.settings[usize::from(n)] = setting;
                Vec::new()
            }
            [0, 5, ..] | [0x21, 0x20 | 0x22, ..] => Vec::new(),
            _ => return None,
        })
    }

    /// What the phone's programs do with what came: the modem at endpoint 2, nobody at 3, the files at 4.
    fn work(&mut self) {
        while let Some(i) = self.got[2].iter().position(|b| *b == b'\r') {
            let line: Vec<u8> = self.got[2].drain(..=i).collect();
            let answer: &[u8] = match &line[..] {
                b"AT+CGMM\r" => b"\r\nPhone\r\n\r\nOK\r\n",
                b"AT\r" => b"\r\nOK\r\n",
                _ => b"\r\nERROR\r\n",
            };
            self.gives[2].extend(line.iter().chain(answer));
        }
        for n in [3, 4] {
            while let Some(&[_, h, l]) = self.got[n].first_chunk()
                && let len = usize::from(u16::from_be_bytes([h, l]))
                && self.got[n].len() >= len
            {
                assert_eq!(self.settings[2 * n - 3], 1, "the data interface is open");
                let packet: Vec<u8> = self.got[n].drain(..len).collect();
                if n == 4 && self.loses > 0 {
                    self.loses -= 1;
                    continue;
                }
                let answer = if n == 4 {
                    self.files.answer(&packet)
                } else {
                    vec![0xD3, 0, 3]
                };
                self.gives[n].extend(answer);
            }
        }
        self.give();
    }

    fn give(&mut self) {
        for n in 2..5 {
            if self.wanted[n] > 0 && !self.gives[n].is_empty() {
                // in pieces, as they come
                let len = self.gives[n].len().min(self.wanted[n]).min(700);
                let b: Vec<u8> = self.gives[n].drain(..len).collect();
                self.wanted[n] = 0;
                self.end(0x80 | n as u8, Outcome::Done, 0, &b);
            }
        }
    }
}

/// An OBEX packet of `n` bytes that nobody knows.
fn message(n: usize) -> Vec<u8> {
    let [h, l] = (n as u16).to_be_bytes();
    let mut b = vec![0x82, h, l];
    b.resize(n, 0x55);
    b
}

/// Runs `t` against `plug` until it ends, the clock moved to each deadline.
fn drive<T>(io: &Io, plug: &mut Plug, mut t: Task<T>) -> T {
    for _ in 0..10_000 {
        if let Some(v) = t.poll(io) {
            return v;
        }
        plug.hear(&io.output());
        let said = core::mem::take(&mut plug.out);
        if said.is_empty() {
            io.tick(io.deadline().expect("a deadline"));
        } else {
            io.input(io.now(), &said);
        }
    }
    panic!("no end");
}

const LOOK: Duration = Duration::from_secs(10);

fn files(io: &Io, plug: &mut Plug, steps: Vec<FileStep>) -> Result<Vec<FileAnswer>, Error> {
    let on = io.clone();
    let t = Task::new(async move { session::files(&on, &Service::PcSuite, &steps, LOOK, 0x2000).await });
    drive(io, plug, t)
}

fn write(path: &str, data: &[u8]) -> FileStep {
    FileStep::Write {
        path: path.into(),
        data: data.to_vec(),
        make: false,
        replace: true,
        modified: None,
    }
}

fn read(path: &str) -> FileStep {
    FileStep::Read {
        path: path.into(),
        limit: 1 << 20,
    }
}

#[test]
fn a_phones_descriptors() {
    let d = Device::read(&DEVICE).unwrap();
    assert_eq!((d.vendor, d.product, d.packet), (0x0421, 0x0411, 64));
    assert_eq!(Device::read(&DEVICE[..17]), None);
    let c = Configuration::read(&configuration()).unwrap();
    let modem: Vec<_> = c.functions(descriptor::MODEM).collect();
    assert_eq!(
        (modem.len(), modem[0].data, modem[0].setting, modem[0].rest),
        (1, 1, 0, None)
    );
    assert_eq!(modem[0].notices.unwrap().address, 0x81);
    let obex: Vec<_> = c.functions(descriptor::OBEX).collect();
    assert_eq!(obex.len(), 2);
    assert_eq!(
        (obex[1].control, obex[1].data, obex[1].setting, obex[1].rest),
        (4, 5, 1, Some(0))
    );
    assert_eq!((obex[1].from_phone.address, obex[1].to_phone.address), (0x84, 0x04));
    let mut cut = configuration();
    cut.pop();
    assert_eq!(Configuration::read(&cut), None, "cut short");
    assert_eq!(descriptor::text(&string(1)).as_deref(), Some("Maker"));
}

/// The first job sets the phone up and finds the function that gives the files; the next finds the phone as it is.
#[test]
fn files_each_way_over_the_cable() {
    let io = Io::new(Duration::ZERO);
    io.keep_notes(true);
    let mut plug = Plug::new();
    let big: Vec<u8> = (0..20_000u32).map(|x| (x * 7) as u8).collect();
    let a = files(&io, &mut plug, vec![FileStep::Drives, write("E:/Images/b.jpg", &big)]).unwrap();
    assert!(matches!(&a[0], FileAnswer::Drives(d) if d.len() == 2));
    assert_eq!(a[1], FileAnswer::Done);
    assert_eq!(plug.files.files["E:/Images/b.jpg"], big);
    assert_eq!(
        (plug.resets, plug.settings),
        (1, [0; 6]),
        "set up once, and at rest after"
    );
    assert!(
        io.take_notes()
            .contains(&String::from("USB: 0421:0411, 'Maker' 'Phone'"))
    );

    let a = files(&io, &mut plug, vec![read("E:/Images/b.jpg")]).unwrap();
    assert_eq!(a, [FileAnswer::Bytes(big)]);
    assert_eq!(plug.resets, 1, "found as it was set up");
    assert_eq!(io.connected(), Some(true));
}

/// The function whose text names the service is asked for it before the others, which may never say a word.
#[test]
fn the_function_of_the_services_name_is_asked_first() {
    for (texts, asked) in [([3, 4], false), ([4, 3], true), ([0, 0], true), ([3, 0], true)] {
        let io = Io::new(Duration::ZERO);
        let mut plug = Plug::new();
        plug.texts = texts;
        let a = files(&io, &mut plug, vec![FileStep::Drives]).unwrap();
        assert!(matches!(&a[0], FileAnswer::Drives(d) if d.len() == 2));
        assert_eq!(plug.outs.iter().any(|(e, _)| *e == 3), asked, "{texts:?}");
    }
}

/// A phone that lost the CONNECT gets another, its function opened anew each time.
#[test]
fn a_function_that_lost_the_connect_is_opened_again() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    plug.texts = [3, 4];
    plug.loses = 2;
    let a = files(&io, &mut plug, vec![FileStep::Drives]).unwrap();
    assert!(matches!(&a[0], FileAnswer::Drives(d) if d.len() == 2));
    let opened = plug.seen.iter().filter(|s| s[..5] == [1, 11, 1, 0, 5]);
    assert_eq!(opened.count(), 3);
    assert!(io.now() < Duration::from_secs(60), "{:?}", io.now());
}

#[test]
fn a_phone_that_does_not_hear_at_first_is_set_up_again() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    plug.deaf = 2;
    assert!(files(&io, &mut plug, vec![FileStep::Drives]).is_ok());
    assert_eq!(plug.resets, 3);
}

#[test]
fn no_phone_on_the_cable() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    plug.here = false;
    assert_eq!(io.connected(), None, "nobody has looked");
    let e = files(&io, &mut plug, vec![FileStep::Drives]).unwrap_err();
    assert!(matches!(e, Error::Timeout(_)), "{e}");
    assert_eq!((io.now(), io.connected()), (LOOK, Some(false)));
}

#[test]
fn the_modem_as_a_serial_port() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    let on = io.clone();
    let t = Task::new(async move {
        let (host, phone) = session::connect(&on, LOOK).await?;
        let mut port = Serial::open(host, phone).await?;
        let model = port.command("AT+CGMM").await?;
        let refused = port.command("AT+NONE").await;
        port.close().await?;
        Ok::<_, Error>((model, refused))
    });
    let (model, refused) = drive(&io, &mut plug, t).unwrap();
    assert_eq!(model, ["Phone"]);
    assert!(matches!(refused, Err(Error::Protocol(e)) if e.contains("ERROR")));
    let state = plug.seen.iter().filter(|s| s[1] == 0x22).map(|s| s[2]);
    assert_eq!(state.collect::<Vec<_>>(), [3, 0], "opened and closed");
}

/// A message that fills its last packet has an empty one behind it, wherever the cable's requests cut it, and the next
/// message waits for that; each is answered.
#[test]
fn each_message_ends_with_a_packet_that_is_not_full() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    let on = io.clone();
    let lengths = [63, 64, 65, 127, 128, 129, 384, 2047, 2048, 2049, 4096];
    let t = Task::new(async move {
        let (host, phone) = session::connect(&on, LOOK).await?;
        let f = phone.configuration.functions(descriptor::OBEX).next().expect("an OBEX");
        let mut pair = Pair::open(host, &phone, &f).await?.of_messages();
        for n in lengths {
            pair.send(&message(n))?;
            assert_eq!(pair.receive(on.now() + LOOK).await?, [0xD3, 0, 3], "{n} bytes");
        }
        // one behind the other
        for n in [64, 65, 384] {
            pair.send(&message(n))?;
        }
        let mut said = Vec::new();
        while said.len() < 9 {
            said.extend(pair.receive(on.now() + LOOK).await?);
        }
        pair.close(&phone, &f).await.map(|_| said)
    });
    assert_eq!(drive(&io, &mut plug, t).unwrap(), [0xD3, 0, 3].repeat(3));
    let outs: Vec<usize> = plug.outs.iter().map(|(_, n)| *n).collect();
    let alone = [
        63, 64, 0, 65, 127, 128, 0, 129, 384, 0, 2047, 2048, 0, 2048, 1, 2048, 2048, 0,
    ];
    assert_eq!(outs, [&alone[..], &[64, 0, 65, 384, 0]].concat());
}

/// Files whose last packet is at the edge, each way.
#[test]
fn files_that_fill_their_last_packet() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    for n in [63, 64, 65, 127, 128, 129, 384] {
        // a PUT's last packet has six bytes before the file's
        let data = vec![n as u8; n - 6];
        let a = files(&io, &mut plug, vec![write("E:/Images/a.jpg", &data)]).unwrap();
        assert_eq!(a, [FileAnswer::Done]);
        assert!(plug.outs.contains(&(4, n)), "{n} bytes: {:?}", plug.outs);
        let a = files(&io, &mut plug, vec![read("E:/Images/a.jpg")]).unwrap();
        assert_eq!(a, [FileAnswer::Bytes(data)]);
    }
}

/// A command that fills its last packet has an empty one behind it as well.
#[test]
fn a_command_that_fills_a_packet() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    let on = io.clone();
    let t = Task::new(async move {
        let (host, phone) = session::connect(&on, LOOK).await?;
        let mut port = Serial::open(host, phone).await?;
        let refused = port.command(&"A".repeat(63)).await;
        port.close().await.map(|_| refused)
    });
    assert!(matches!(drive(&io, &mut plug, t), Ok(Err(Error::Protocol(_)))));
    assert_eq!(plug.outs, [(2, 64), (2, 0)]);
}

/// The modem's bytes are a stream: what waits behind a full packet goes on in the empty one's place.
#[test]
fn a_stream_goes_on_behind_a_full_packet() {
    let io = Io::new(Duration::ZERO);
    let mut plug = Plug::new();
    let on = io.clone();
    let t = Task::new(async move {
        let (host, phone) = session::connect(&on, LOOK).await?;
        let f = phone
            .configuration
            .functions(descriptor::MODEM)
            .next()
            .expect("a modem");
        let mut pair = Pair::open(host, &phone, &f).await?;
        for bytes in [&[b'A'; 64][..], b"A", b"\r"] {
            pair.send(bytes)?;
        }
        let said = pair.receive(on.now() + LOOK).await?;
        pair.close(&phone, &f).await.map(|_| said)
    });
    let said = drive(&io, &mut plug, t).unwrap();
    assert!(said.ends_with(b"\r\nERROR\r\n"), "{said:?}");
    assert_eq!(plug.outs, [(2, 64), (2, 2)]);
}
