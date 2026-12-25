// SPDX-License-Identifier: MPL-2.0

//! A phone and a PC with Bluetooth in one room: the phone's side is this crate's controller with a small host on it (the
//! layers `ngfxe-pc` has, turned round), the PC's is `ngfxe-pc`'s engine with its jobs. Found, linked, paired by equal
//! and other codes, the services read, files pushed both ways and worked on, a link lost in the middle.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use ngfxe_bluetooth::air::Address;
use ngfxe_bluetooth::hci::{self, event, op};
use ngfxe_part_wireless::{Controller, ControllerConfig};
use ngfxe_pc::bluetooth::l2cap::{self, Channels, PSM_RFCOMM, PSM_SDP};
use ngfxe_pc::bluetooth::rfcomm::{self, Mux};
use ngfxe_pc::bluetooth::sdp::{self, Answer, Element, Query, Record, attribute, uuid};
use ngfxe_pc::bluetooth::{Device, Event, Heard};
use ngfxe_pc::files::{Drive, FileAnswer, FileStep, Service};
use ngfxe_pc::io::{Io, Task};
use ngfxe_pc::job::{Arrival, Ask, JobError};
use ngfxe_pc::obex::ObexStream;
use ngfxe_pc::obex::client::{Client, Object, OnLine, Progress};
use ngfxe_pc::obex::files::PC_SUITE;
use ngfxe_pc::testing;
use ngfxe_pc::{Error, Job, JobId, Outcome, Pc, Transport, Trouble, Update};

const HZ: u64 = 26_000_000;
const PHONE: Address = [1, 0, 0, 0xA, 0, 0];
const CODE: &[u8] = b"1234";
/// The phone's packet buffers for data.
const BUFFERS: u16 = 8;
/// The server of a serial port that is only a bell.
const BELL: u8 = 2;

/// The phone's push of a file: where it is with it.
enum Push {
    /// The link, then the PC's record.
    Asking(Query),
    /// The multiplexer, for the server the record named.
    Opening(u8),
    /// The line to a headset or a serial port, and what was said on it.
    Headset(u16, u8, Vec<u8>),
    /// The line, and the session on it.
    Line(u16, u8, Io, Task<Result<(), Error>>),
}

/// The phone: its controller and its host.
struct Phone {
    c: Box<Controller>,
    /// What is on its way through the air to it.
    air: Vec<u8>,
    handle: Option<u16>,
    channels: Channels,
    /// Pieces for the controller, and how many more it takes.
    out: VecDeque<Vec<u8>>,
    room: u16,
    muxes: BTreeMap<u16, Mux>,
    asked: Vec<u16>,
    records: Vec<Record>,
    lines: BTreeMap<(u16, u8), ObexStream>,
    files: testing::Phone,
    /// Nobody uses it without a pairing.
    locked: bool,
    /// The pairing is still under way, and what came meanwhile.
    held: Option<Vec<Vec<u8>>>,
    /// What its person enters; `None`: nobody looks at the phone.
    code: Option<&'static [u8]>,
    key: Option<[u8; 16]>,
    /// The file to send, and how far that is.
    send: Option<(&'static str, Vec<u8>)>,
    /// It wants the service of this class at a headset, not the place for its file.
    calls: Option<u16>,
    /// The voice link's handle.
    voice: Option<u16>,
    push: Option<Push>,
    /// It asks its person whether the PC may connect, and what came meanwhile.
    asks: bool,
    unread: Vec<(u16, Vec<u8>)>,
    /// The servers it lets the PC use.
    servers: Vec<u8>,
    /// How long after its bell it calls the PC back, in steps, and when that is.
    calls_back: Option<u64>,
    calls_at: Option<u64>,
    /// The search's answers.
    found: Vec<Address>,
    /// Links it has had.
    links: u32,
}

/// PC Suite's record as the 7610's are.
fn pc_suite(channel: u8) -> Record {
    let mut r = Record::object_push(channel, "Nokia OBEX PC Suite Services");
    let classes = Element::Sequence(vec![Element::Uuid(PC_SUITE)]);
    r.0.insert(attribute::CLASSES, classes);
    r.0.insert(attribute::HANDLE, Element::Uint(0x0001_0002, 4));
    r
}

impl Phone {
    fn new(now: u64) -> Phone {
        let mut p = Phone {
            c: Box::new(Controller::new(ControllerConfig {
                step_hz: HZ,
                address: PHONE,
                buffers: (339, 64, BUFFERS, 8),
                version: [1, 0, 7, 1, 10, 0, 7, 0],
                features: [0xFF, 0xFF, 5, 0, 0, 0, 0, 0],
                counts_answers: false,
            })),
            air: Vec::new(),
            handle: None,
            channels: Channels::new(),
            out: VecDeque::new(),
            room: BUFFERS,
            muxes: BTreeMap::new(),
            asked: Vec::new(),
            records: vec![Record::object_push(9, "OBEX Object Push"), pc_suite(12)],
            lines: BTreeMap::new(),
            files: testing::Phone::new(4000),
            locked: false,
            held: None,
            code: Some(CODE),
            key: None,
            send: None,
            calls: None,
            voice: None,
            push: None,
            asks: false,
            unread: Vec::new(),
            servers: vec![9, 12],
            calls_back: None,
            calls_at: None,
            found: Vec::new(),
            links: 0,
        };
        p.command(now, op::RESET, &[]);
        p.command(now, op::WRITE_LOCAL_NAME, "Nokia 7610".as_bytes());
        p.command(now, op::WRITE_CLASS_OF_DEVICE, &[0x0C, 0x02, 0x50]);
        p.command(now, op::WRITE_SCAN_ENABLE, &[3]);
        p
    }

    fn command(&mut self, now: u64, opcode: u16, params: &[u8]) {
        let packet = [&[1], &opcode.to_le_bytes()[..], &[params.len() as u8], params].concat();
        self.c.from_host(&packet, now);
    }

    /// Everything the controller has for its host, and what the host makes of it. Whether there was something.
    fn host(&mut self, now: u64) -> bool {
        let mut b = [0; 1100];
        let mut moved = false;
        while self.c.next_len() > 0 {
            let n = self.c.to_host(&mut b);
            self.packet(now, &b[..n]);
            moved = true;
        }
        moved |= self.layers(now);
        while self.room > 0
            && let Some(p) = self.out.pop_front()
        {
            self.room -= 1;
            self.c.from_host(&p, now);
            moved = true;
        }
        moved
    }

    fn packet(&mut self, now: u64, p: &[u8]) {
        let of = |at: usize| -> Address { p[at..at + 6].try_into().unwrap() };
        match (p[0], p[1]) {
            (hci::kind::ACL, _) if self.held.is_some() => self.held.as_mut().unwrap().push(p.to_vec()),
            (hci::kind::ACL, _) => self.channels.hears((p[2] >> 4) & 3 == hci::FIRST, &p[5..]),
            (_, event::INQUIRY_RESULT) => self.found.push(of(4)),
            (_, event::CONNECTION_REQUEST) => {
                self.command(now, op::ACCEPT_CONNECTION, &[&of(3)[..], &[1]].concat());
            }
            (_, event::CONNECTION_COMPLETE) if p[3] == 0 && p[12] == 0 => {
                self.voice = Some(u16::from_le_bytes([p[4], p[5]]));
            }
            (_, event::DISCONNECTION_COMPLETE) if self.voice == Some(u16::from_le_bytes([p[4], p[5]])) => {
                self.voice = None;
            }
            (_, event::CONNECTION_COMPLETE) if p[3] == 0 => {
                self.handle = Some(u16::from_le_bytes([p[4], p[5]]));
                self.links += 1;
                if self.locked {
                    self.held = Some(Vec::new());
                    self.command(now, op::AUTHENTICATE, &[p[4], p[5]]);
                }
                if self.send.is_some() || self.calls.is_some() {
                    self.channels.open(PSM_SDP);
                }
            }
            (_, event::DISCONNECTION_COMPLETE) => {
                self.handle = None;
                self.channels = Channels::new();
                self.muxes.clear();
                self.asked.clear();
                self.lines.clear();
                self.out.clear();
                self.room = BUFFERS;
                self.push = None;
                self.held = None;
            }
            (_, event::LINK_KEY_REQUEST) => match self.key {
                Some(k) => self.command(now, op::LINK_KEY_REPLY, &[&of(3)[..], &k].concat()),
                None => self.command(now, op::LINK_KEY_NEGATIVE, &of(3)),
            },
            (_, event::PIN_REQUEST) => {
                if let Some(code) = self.code {
                    let mut pin = [0; 16];
                    pin[..code.len()].copy_from_slice(code);
                    let reply = [&of(3)[..], &[code.len() as u8], &pin].concat();
                    self.command(now, op::PIN_REPLY, &reply);
                }
            }
            (_, event::LINK_KEY_NOTIFICATION) => self.key = Some(p[9..25].try_into().unwrap()),
            (_, event::AUTHENTICATION_COMPLETE) => {
                let held = self.held.take().unwrap_or_default();
                if p[3] == 0 {
                    for p in held {
                        self.packet(now, &p);
                    }
                } else {
                    let h = self.handle.unwrap().to_le_bytes();
                    self.command(now, op::DISCONNECT, &[h[0], h[1], 0x13]);
                }
            }
            (_, event::COMPLETED_PACKETS) => self.room += u16::from_le_bytes([p[6], p[7]]),
            _ => {}
        }
    }

    /// The layers above the controller.
    fn layers(&mut self, now: u64) -> bool {
        let mut moved = false;
        if self.calls_at.is_some_and(|t| t <= now) {
            self.calls_at = None;
            self.calls = Some(uuid::SERIAL_PORT);
            self.channels.open(PSM_SDP);
        }
        if !self.asks {
            for (channel, bytes) in std::mem::take(&mut self.unread) {
                self.muxes.get_mut(&channel).unwrap().hears(&bytes);
            }
        }
        while let Some(e) = self.channels.next_event() {
            moved = true;
            match e {
                l2cap::Event::Opened { channel, psm, theirs } => match (psm, theirs) {
                    (PSM_SDP, true) => self.asked.push(channel),
                    (PSM_SDP, false) => {
                        let class = self.calls.unwrap_or(uuid::OBJECT_PUSH);
                        let (q, first) = Query::new(sdp::short(class));
                        self.push = Some(Push::Asking(q));
                        self.channels.send(channel, &first);
                    }
                    _ => {
                        let mut m = Mux::new(!theirs, self.channels.mtu(channel), &self.servers);
                        if let Some(Push::Opening(server)) = self.push {
                            m.open(server);
                        }
                        self.muxes.insert(channel, m);
                    }
                },
                l2cap::Event::Data { channel, bytes } => {
                    if let Some(m) = self.muxes.get_mut(&channel) {
                        if self.asks {
                            self.unread.push((channel, bytes));
                        } else {
                            m.hears(&bytes);
                        }
                    } else if self.asked.contains(&channel) {
                        let a = sdp::answer(&self.records, &bytes, 100).unwrap();
                        self.channels.send(channel, &a);
                    } else if let Some(Push::Asking(q)) = &mut self.push {
                        match q.hears(&bytes) {
                            Answer::More(next) => self.channels.send(channel, &next),
                            Answer::Records(r) => {
                                self.push = Some(Push::Opening(r[0].channel().unwrap()));
                                self.channels.close(channel);
                                self.channels.open(PSM_RFCOMM);
                            }
                            Answer::Failed(e) => panic!("the PC's records: {e:#x}"),
                        }
                    }
                }
                l2cap::Event::Closed { channel, .. } => {
                    self.muxes.remove(&channel);
                    self.asked.retain(|&c| c != channel);
                }
            }
        }
        let on: Vec<u16> = self.muxes.keys().copied().collect();
        for channel in on {
            while let Some(e) = self.muxes.get_mut(&channel).unwrap().next_event() {
                moved = true;
                self.line(now, channel, e);
            }
        }
        if let Some(Push::Line(channel, dlci, io, task)) = &mut self.push {
            let m = self.muxes.get_mut(channel).unwrap();
            let done = task.poll(io);
            let out = io.output();
            if !out.is_empty() {
                m.send(*dlci, &out);
                moved = true;
            }
            if let Some(r) = done {
                r.unwrap();
                m.close(*dlci);
                self.push = None;
                self.send = None;
                moved = true;
            }
        }
        for (&channel, m) in &mut self.muxes {
            while let Some(f) = m.next_out() {
                self.channels.send(channel, &f);
                moved = true;
            }
        }
        while let Some(p) = self.channels.next_out() {
            let h = self.handle.unwrap();
            for (k, b) in p.chunks(339).enumerate() {
                let flag = if k == 0 { hci::FIRST } else { hci::LATER };
                let head = [h | u16::from(flag) << 12, b.len() as u16].map(u16::to_le_bytes);
                self.out.push_back([&[2], head.as_flattened(), b].concat());
            }
            moved = true;
        }
        moved
    }

    fn line(&mut self, now: u64, channel: u16, e: rfcomm::Event) {
        match e {
            rfcomm::Event::Opened { dlci, theirs: true } if Mux::server(dlci) == BELL => {
                self.muxes.get_mut(&channel).unwrap().close(dlci);
                self.calls_at = self.calls_back.map(|t| now + t);
            }
            rfcomm::Event::Opened { dlci, theirs: true } => {
                self.lines.insert((channel, dlci), ObexStream::new());
            }
            rfcomm::Event::Opened { dlci, theirs: false } if self.calls.is_some() => {
                self.push = Some(Push::Headset(channel, dlci, Vec::new()));
            }
            rfcomm::Event::Opened { dlci, theirs: false } => {
                let (name, data) = self.send.clone().unwrap();
                let io = Io::new(clock(now));
                let mut line = OnLine::new(io.clone());
                let task = Task::new(async move {
                    let c = Client::connect(&mut line, None, 4000).await?;
                    let o = Object::file(name, &data);
                    c.put(&mut line, &o, 4000, Progress::one(data.len())).await?;
                    c.disconnect(&mut line).await
                });
                self.push = Some(Push::Line(channel, dlci, io, task));
            }
            rfcomm::Event::Data { dlci, bytes } => {
                if let Some(s) = self.lines.get_mut(&(channel, dlci)) {
                    for p in s.feed(&bytes) {
                        let a = self.files.answer(&p);
                        self.muxes.get_mut(&channel).unwrap().send(dlci, &a);
                    }
                } else if let Some(Push::Headset(_, _, said)) = &mut self.push {
                    said.extend(bytes);
                } else if let Some(Push::Line(_, _, io, _)) = &self.push {
                    io.input(clock(now), &bytes);
                }
            }
            rfcomm::Event::Closed { dlci, .. } => {
                self.lines.remove(&(channel, dlci));
                let m = self.muxes.get(&channel).unwrap();
                if m.opened_here() && m.is_empty() {
                    self.channels.close(channel);
                }
            }
        }
    }
}

impl Phone {
    /// Says `text` on the line to the headset.
    fn tell(&mut self, text: &str) {
        let Some(Push::Headset(channel, dlci, _)) = self.push else {
            panic!("no line to a headset");
        };
        self.muxes.get_mut(&channel).unwrap().send(dlci, text.as_bytes());
    }

    /// What the headset said since the last time.
    fn told(&mut self) -> String {
        match &mut self.push {
            Some(Push::Headset(_, _, said)) => String::from_utf8(std::mem::take(said)).unwrap(),
            _ => String::new(),
        }
    }
}

fn clock(now: u64) -> Duration {
    Duration::from_nanos((u128::from(now) * 1_000_000_000 / u128::from(HZ)) as u64)
}

/// The two and the time.
struct Room {
    now: u64,
    phone: Phone,
    pc: Pc,
    ups: Vec<Update>,
    /// The two hear each other.
    near: bool,
    /// The bytes the PC has said.
    said: usize,
}

impl Room {
    fn new() -> Room {
        Room {
            now: 1,
            phone: Phone::new(1),
            pc: Pc::bluetooth(Device::default(), Duration::ZERO),
            ups: Vec::new(),
            near: true,
            said: 0,
        }
    }

    /// Runs until `until` or for `ms` milliseconds; whether it came.
    fn run(&mut self, ms: u64, mut until: impl FnMut(&Room) -> bool) -> bool {
        let end = self.now + ms * HZ / 1000;
        loop {
            let t = clock(self.now);
            let to = self.pc.output(t);
            let mut moved = !to.is_empty();
            self.said += to.len();
            if self.near {
                self.phone.air.extend(to);
            }
            let p = &mut self.phone;
            let took = p.c.air_in(&p.air[..p.air.len().min(64)]);
            p.air.drain(..took);
            moved |= took > 0;
            if p.c.due() <= self.now {
                p.c.advance(self.now);
                moved = true;
            }
            moved |= p.host(self.now);
            let mut b = [0; 1024];
            let n = p.c.air_out(&mut b);
            if n > 0 {
                moved = true;
                if self.near {
                    self.pc.input(t, &b[..n]);
                }
            }
            self.pc.drain(&mut self.ups);
            if until(self) {
                return true;
            }
            if moved {
                continue;
            }
            // the PC's clock counts nanoseconds: the step at or after it
            let due = self.pc.deadline().map_or(u64::MAX, |d| {
                (d.as_nanos() * u128::from(HZ)).div_ceil(1_000_000_000) as u64
            });
            let next = self.phone.c.due().min(due.max(self.now + 1));
            let next = next.min(self.phone.calls_at.unwrap_or(u64::MAX));
            if next > end {
                self.now = end;
                return false;
            }
            self.now = next;
        }
    }

    /// A job to its end.
    fn job(&mut self, job: Job) -> Result<Outcome, JobError> {
        let id = self.pc.push(job).unwrap();
        assert!(self.run(400_000, |r| r.end(id).is_some()), "{:?}", self.ups);
        self.end(id).unwrap()
    }

    fn end(&self, id: JobId) -> Option<Result<Outcome, JobError>> {
        self.ups.iter().find_map(|u| match u {
            Update::Finished { id: i, result } if *i == id => Some(result.clone()),
            _ => None,
        })
    }

    fn notes(&self) -> Vec<&str> {
        let notes = self.ups.iter().filter_map(|u| match u {
            Update::Note { text, .. } => Some(text.as_str()),
            _ => None,
        });
        notes.collect()
    }

    fn asked(&self) -> Vec<Option<&Ask>> {
        let asks = self.ups.iter().filter_map(|u| match u {
            Update::Asks { what, .. } => Some(what.as_ref()),
            _ => None,
        });
        asks.collect()
    }

    fn air(&self) -> Vec<&Event> {
        let events = self.ups.iter().filter_map(|u| match u {
            Update::Bluetooth(e) => Some(e),
            _ => None,
        });
        events.collect()
    }
}

fn trouble(t: Trouble) -> Result<Outcome, JobError> {
    Err(JobError::Link(Error::Bluetooth(t)))
}

const LOOK: Duration = Duration::from_secs(20);

fn push(name: &str, data: &[u8]) -> Job {
    Job::ObexPush {
        on: Transport::Bluetooth,
        name: String::from(name),
        mime: None,
        data: data.to_vec(),
        obex_max: 0x2000,
        timeout: LOOK,
    }
}

fn files(steps: Vec<FileStep>) -> Job {
    Job::Files {
        on: Transport::Bluetooth,
        service: Service::PcSuite,
        steps,
        obex_max: 0x2000,
        timeout: LOOK,
    }
}

/// `n` bytes that repeat nowhere near.
fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 + i / 256) as u8).collect()
}

#[test]
fn a_phone_is_found_by_its_name_and_not_when_it_hides() {
    let mut r = Room::new();
    let Ok(Outcome::Found(f)) = r.job(Job::Find { timeout: LOOK }) else {
        panic!("{:?}", r.ups);
    };
    assert_eq!(
        (f.address.as_str(), f.name.as_str(), f.class, f.paired),
        ("00:00:0A:00:00:01", "Nokia 7610", 0x50_020C, false)
    );
    let mut r = Room::new();
    r.phone.command(1, op::WRITE_SCAN_ENABLE, &[0]);
    let e = r.job(Job::Find { timeout: LOOK });
    assert_eq!(e, trouble(Trouble::NotFound));
    assert!(clock(r.now) >= LOOK && clock(r.now) < LOOK * 2);
}

/// Not one byte for a phone that asks nothing, so all it does, and what is recorded of it, is the same with the PC there
/// and without.
#[test]
fn the_pc_says_nothing_unasked() {
    let mut r = Room::new();
    r.run(60_000, |_| false);
    assert_eq!((r.said, r.pc.deadline()), (0, None));
    r.phone.command(r.now, op::INQUIRY, &[0x33, 0x8B, 0x9E, 4, 0]);
    assert!(r.run(6_000, |r| !r.phone.found.is_empty()));
    assert!(r.said > 0);
}

#[test]
fn the_phone_finds_the_pc() {
    let mut r = Room::new();
    r.phone.command(1, op::INQUIRY, &[0x33, 0x8B, 0x9E, 4, 0]);
    assert!(r.run(6_000, |r| !r.phone.found.is_empty()));
    assert_eq!(r.phone.found, [Device::default().address]);
}

#[test]
fn a_file_for_the_phones_inbox_and_the_link_goes_after_it() {
    let mut r = Room::new();
    let data = bytes(30_000);
    let from = clock(r.now);
    let Ok(Outcome::Pushed(s)) = r.job(push("game.jar", &data)) else {
        panic!("{:?}", r.ups);
    };
    assert_eq!(s.sent.unwrap().bytes, data.len());
    assert_eq!(
        r.phone.files.inbox,
        [(
            String::from("game.jar"),
            Some(String::from("application/octet-stream")),
            data
        )]
    );
    // not faster than the air is: 339 bytes in six slots
    let took = clock(r.now) - from;
    assert!(
        took > Duration::from_micros(30_000 / 339 * 3_750) && took < Duration::from_secs(5),
        "{took:?}"
    );
    assert!(r.ups.contains(&Update::Progress {
        id: JobId(1),
        done: 30_000,
        total: 30_000
    }));
    assert!(r.asked().is_empty(), "nobody had to do anything");
    assert!(r.run(4_000, |r| r.phone.handle.is_none()), "the PC lets the link go");
    assert!(r.run(1, |r| !r.pc.active()));
    // a phone it knows is called at once, no search before it
    let known = r.ups.len();
    r.job(push("b.vcf", b"BEGIN:VCARD")).unwrap();
    assert_eq!(r.phone.files.inbox.len(), 2);
    let again = r.ups[known..].iter();
    assert!(
        !again
            .clone()
            .any(|u| matches!(u, Update::Note { text, .. } if text.contains("searching")))
    );
}

#[test]
fn the_phones_folders_in_one_session() {
    let mut r = Room::new();
    let big = bytes(50_000);
    let answers = r.job(files(vec![
        FileStep::Drives,
        FileStep::Read {
            path: String::from("E:\\Images\\a.jpg"),
            limit: 1 << 20,
        },
        FileStep::Write {
            path: String::from("E:\\Others\\game.sis"),
            data: big.clone(),
            make: true,
            replace: false,
            modified: None,
        },
        FileStep::Open {
            path: String::from("E:\\Others\\game.sis"),
        },
    ]));
    let Ok(Outcome::Files(a)) = answers else {
        panic!("{answers:?}");
    };
    let drives = ["C:", "E:"].map(|d| Drive {
        path: String::from(d),
        ..Drive::default()
    });
    assert_eq!(
        a,
        [
            FileAnswer::Drives(drives.into()),
            FileAnswer::Bytes(r.phone.files.files["E:/Images/a.jpg"].clone()),
            FileAnswer::Done,
            FileAnswer::Done,
        ]
    );
    assert_eq!(r.phone.files.files["E:/Others/game.sis"], big);
    assert_eq!(r.phone.files.opened, ["E:/Others/game.sis"]);
    assert!(
        r.notes().iter().any(|n| n.contains("RFCOMM server 12")),
        "{:?}",
        r.notes()
    );
}

#[test]
fn the_line_for_files_stays_open_for_the_next_look() {
    let mut r = Room::new();
    let look = || files(vec![FileStep::Drives]);
    let lines = |r: &Room| r.notes().iter().filter(|n| n.contains("RFCOMM server 12")).count();
    assert!(matches!(r.job(look()), Ok(Outcome::Files(_))));
    assert!(!r.pc.active(), "nothing is under way on it");
    assert!(!r.run(30_000, |r| r.phone.handle.is_none()));
    assert!(matches!(r.job(look()), Ok(Outcome::Files(_))));
    assert_eq!((lines(&r), r.phone.links), (1, 1), "the phone was asked once");
    // a file for the Inbox goes beside it, by a line of its own
    assert!(matches!(r.job(push("a.vcf", b"1")), Ok(Outcome::Pushed(_))));
    assert!(matches!(r.job(look()), Ok(Outcome::Files(_))));
    assert_eq!((lines(&r), r.phone.links), (1, 1));
    // nobody looks any more
    assert!(!r.run(55_000, |r| r.phone.handle.is_none()));
    assert!(r.run(10_000, |r| r.phone.handle.is_none()));
    assert!(matches!(r.job(look()), Ok(Outcome::Files(_))));
    assert_eq!((lines(&r), r.phone.links), (2, 2));
    // out of reach meanwhile
    r.near = false;
    assert!(r.run(40_000, |r| r.phone.handle.is_none()));
    r.near = true;
    assert!(matches!(r.job(look()), Ok(Outcome::Files(_))));
    assert_eq!((lines(&r), r.phone.links), (3, 3));
}

#[test]
fn what_the_phone_offers() {
    let mut r = Room::new();
    let Ok(Outcome::Services(s)) = r.job(Job::Services { timeout: LOOK }) else {
        panic!("{:?}", r.ups);
    };
    let seen: Vec<_> = s
        .iter()
        .map(|o| (o.name.as_str(), o.classes[0].as_str(), o.server))
        .collect();
    assert_eq!(
        seen,
        [
            ("OBEX Object Push", "0x1105", Some(9)),
            (
                "Nokia OBEX PC Suite Services",
                "00005005-0000-1000-8000-0002ee000001",
                Some(12)
            ),
        ]
    );
    // a service it does not have
    r.phone.records.pop();
    let e = r.job(files(vec![FileStep::Drives]));
    assert_eq!(e, trouble(Trouble::NoService));
}

/// The serial port of a phone with mRouter is a bell: the phone lets go of the PC's line and connects to the PC's own
/// serial port, over the same link.
#[test]
fn a_phone_that_calls_back() {
    let look = || Job::Files {
        on: Transport::Bluetooth,
        service: Service::MRouter,
        steps: vec![FileStep::Drives],
        obex_max: 0,
        timeout: LOOK,
    };
    let mut r = Room::new();
    r.phone.records.push(Record::serial_port(BELL, "Bluetooth Serial Port"));
    // its person says no: that is told at once
    let from = r.now;
    assert_eq!(r.job(look()), trouble(Trouble::NotAccepted));
    assert!(r.now - from < 5 * HZ);
    // it takes the call, and that is all
    r.phone.servers.push(BELL);
    let late = r.job(look());
    assert!(matches!(late, Err(JobError::Link(Error::Timeout(_)))), "{late:?}");
    // later than an idle link would last
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
    let links = r.phone.links;
    r.phone.calls_back = Some(3 * HZ);
    let id = r.pc.push(look()).unwrap();
    let said = |r: &Room| match &r.phone.push {
        Some(Push::Headset(_, _, said)) => said.first().copied(),
        _ => None,
    };
    assert!(r.run(20_000, |r| said(r).is_some()), "{:?}", r.ups);
    assert_eq!(said(&r), Some(0x7E), "PPP on the phone's line");
    assert_eq!(r.phone.links, links + 1);
    // the port was there for this one line
    r.pc.stop(id, "stopped");
    assert!(r.run(5_000, |r| r.phone.muxes.is_empty()));
}

#[test]
fn a_phone_that_wants_a_pairing_first() {
    let mut r = Room::new();
    r.phone.locked = true;
    r.job(push("a.vcf", b"1")).unwrap();
    assert!(r.phone.key.is_some());
    let paired = Event::Paired { phone: PHONE };
    assert_eq!(r.air().iter().filter(|e| ***e == paired).count(), 1);
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
    // the next time the key both keep is enough
    r.phone.code = None;
    r.job(push("b.vcf", b"2")).unwrap();
    assert_eq!(r.air().iter().filter(|e| ***e == paired).count(), 1);
    let Ok(Outcome::Found(f)) = r.job(Job::Find { timeout: LOOK }) else {
        panic!("{:?}", r.ups);
    };
    assert!(f.paired);
    // the phone has forgotten the PC, and its person enters another code
    r.phone.key = None;
    r.phone.code = Some(b"4321");
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
    assert_eq!(r.job(push("c.vcf", b"3")), trouble(Trouble::WrongCode));
    assert_eq!(r.phone.files.inbox.len(), 2);
}

/// The app was started again: the phone has kept its pairing, the PC is a new one and knows of none. The key the phone shows
/// is enough, nobody is asked for a code, and from then on it is that key alone.
#[test]
fn a_pairing_from_before_the_pc_was_made() {
    let mut r = Room::new();
    r.phone.locked = true;
    r.job(push("a.vcf", b"1")).unwrap();
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
    r.pc = Pc::bluetooth(Device::default(), clock(r.now));
    r.ups.clear();
    r.phone.code = None;
    r.job(push("b.vcf", b"2")).unwrap();
    assert_eq!(r.phone.files.inbox.len(), 2);
    assert!(r.asked().is_empty(), "{:?}", r.ups);
    assert!(
        !r.air().contains(&&Event::Paired { phone: PHONE }),
        "that is said of a code"
    );
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
    r.phone.key = Some([1; 16]);
    assert!(r.job(push("c.vcf", b"3")).is_err());
    assert_eq!(r.phone.files.inbox.len(), 2);
}

#[test]
fn a_pairing_the_pc_asks_for() {
    let mut r = Room::new();
    assert_eq!(r.job(Job::Pair { timeout: LOOK }), Ok(Outcome::Paired));
    assert_eq!(r.asked(), [Some(&Ask::Code(String::from("1234"))), None]);
    assert!(r.phone.key.is_some());
    let mut r = Room::new();
    r.phone.code = Some(b"12345");
    assert_eq!(r.job(Job::Pair { timeout: LOOK }), trouble(Trouble::WrongCode));
    // nobody looks at the phone, for as long as a person may take: the link goes with the question
    let mut r = Room::new();
    r.phone.code = None;
    let from = r.now;
    assert_eq!(r.job(Job::Pair { timeout: LOOK }), trouble(Trouble::NotPaired));
    assert!(r.now - from > 100 * HZ);
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
}

#[test]
fn a_person_who_types_the_code_slowly() {
    let mut r = Room::new();
    r.phone.code = None;
    let id = r.pc.push(Job::Pair { timeout: LOOK }).unwrap();
    assert!(!r.run(15_000, |r| r.end(id).is_some()));
    assert!(r.phone.handle.is_some(), "the link waits with the PC");
    let mut pin = [0; 16];
    pin[..4].copy_from_slice(CODE);
    let pc = Device::default().address;
    let now = r.now;
    r.phone.command(now, op::PIN_REPLY, &[&pc[..], &[4], &pin].concat());
    assert!(r.run(5_000, |r| r.end(id).is_some()));
    assert_eq!(r.end(id), Some(Ok(Outcome::Paired)));
    // a stopped job waits no longer either
    let mut r = Room::new();
    r.phone.code = None;
    let id = r.pc.push(Job::Pair { timeout: LOOK }).unwrap();
    assert!(!r.run(8_000, |r| r.end(id).is_some()));
    r.pc.stop(id, "stopped");
    assert!(r.run(4_000, |r| r.phone.handle.is_none()));
}

#[test]
fn a_person_who_takes_a_while_is_asked() {
    let mut r = Room::new();
    r.phone.locked = true;
    r.phone.code = None;
    let id = r.pc.push(push("a.vcf", b"1")).unwrap();
    assert!(!r.run(8_000, |r| r.end(id).is_some()));
    assert_eq!(r.asked(), [Some(&Ask::Code(String::from("1234")))]);
    let asked = Event::CodeAsked {
        phone: PHONE,
        code: String::from("1234"),
    };
    assert!(r.air().contains(&&asked));
    // the code at last
    let now = r.now;
    let mut pin = [0; 16];
    pin[..4].copy_from_slice(CODE);
    let pc = Device::default().address;
    r.phone.command(now, op::PIN_REPLY, &[&pc[..], &[4], &pin].concat());
    assert!(r.run(5_000, |r| r.end(id).is_some()));
    assert_eq!(r.phone.files.inbox.len(), 1);
    let on = |u: &Update| matches!(u, Update::Asks { what: None, .. });
    let sent = |u: &Update| matches!(u, Update::Progress { .. });
    let first = |f: &dyn Fn(&Update) -> bool| r.ups.iter().position(f).unwrap();
    assert!(first(&on) < first(&sent), "the phone goes on before the file does");
}

#[test]
fn a_person_asked_to_let_the_pc_connect() {
    let mut r = Room::new();
    r.phone.asks = true;
    let id = r.pc.push(push("a.vcf", b"1")).unwrap();
    assert!(!r.run(8_000, |r| r.end(id).is_some()));
    assert_eq!(r.asked(), [Some(&Ask::Accept)], "no code: the phone asks for none");
    r.phone.asks = false;
    assert!(r.run(5_000, |r| r.end(id).is_some()));
    let Some(Ok(Outcome::Pushed(sent))) = r.end(id) else {
        panic!("{:?}", r.end(id));
    };
    assert_eq!(sent.phone_nickname, "Nokia 7610");
    assert_eq!(r.asked(), [Some(&Ask::Accept), None]);
    let code = |e: &&Event| matches!(e, Event::CodeAsked { .. });
    assert!(!r.air().iter().any(code));
}

#[test]
fn a_file_from_the_phone_while_no_job_runs() {
    let mut r = Room::new();
    let data = bytes(20_000);
    r.phone.send = Some(("Image(001).jpg", data.clone()));
    let to = [&Device::default().address[..], &[0x18, 0xCC, 1, 0, 0, 0, 1]].concat();
    r.phone.command(1, op::CREATE_CONNECTION, &to);
    let whole = |u: &Update| matches!(u, Update::Arrival(Arrival::Arrived { .. }));
    assert!(r.run(10_000, |r| r.ups.iter().any(whole)), "{:?}", r.ups);
    let name = String::from("Image(001).jpg");
    let coming =
        |u: &Update| matches!(u, Update::Arrival(Arrival::Coming { name: n, total: Some(20_000), .. }) if *n == name);
    assert!(r.ups.iter().any(coming), "{:?}", r.ups);
    let there: Vec<_> = r.ups.iter().filter(|u| whole(u)).collect();
    assert_eq!(
        there,
        [&Update::Arrival(Arrival::Arrived {
            name,
            mime: None,
            bytes: data
        })]
    );
    assert!(
        r.run(5_000, |r| r.phone.send.is_none()),
        "the phone's own session ends well"
    );
}

#[test]
fn a_file_from_the_phone_that_breaks_off() {
    let mut r = Room::new();
    r.phone.send = Some(("Image(002).jpg", bytes(400_000)));
    let to = [&Device::default().address[..], &[0x18, 0xCC, 1, 0, 0, 0, 1]].concat();
    r.phone.command(1, op::CREATE_CONNECTION, &to);
    let coming = |u: &Update| matches!(u, Update::Arrival(Arrival::Coming { .. }));
    assert!(r.run(10_000, |r| r.ups.iter().any(coming)), "{:?}", r.ups);
    r.near = false;
    let broken = Update::Arrival(Arrival::Broken {
        name: String::from("Image(002).jpg"),
        why: String::from("the link broke off"),
    });
    assert!(r.run(60_000, |r| r.ups.contains(&broken)), "{:?}", r.ups.last());
    let whole = |u: &Update| matches!(u, Update::Arrival(Arrival::Arrived { .. }));
    assert!(!r.ups.iter().any(whole));
}

#[test]
fn the_phone_out_of_reach_and_back() {
    let mut r = Room::new();
    let id = r.pc.push(push("big.jar", &bytes(400_000))).unwrap();
    assert!(!r.run(4_000, |r| r.end(id).is_some()));
    assert!(r.phone.handle.is_some());
    r.near = false;
    assert!(r.run(60_000, |r| r.end(id).is_some()));
    assert!(
        matches!(r.end(id), Some(Err(JobError::Link(Error::Closed)))),
        "{:?}",
        r.end(id)
    );
    assert!(r.run(60_000, |r| r.phone.handle.is_none()));
    r.near = true;
    r.job(push("small.jar", &bytes(4_000))).unwrap();
    assert_eq!(r.phone.files.inbox.len(), 1);
    // the phone goes back to an earlier moment: the job stops, the next one works
    let id = r.pc.push(push("big.jar", &bytes(400_000))).unwrap();
    assert!(!r.run(4_000, |r| r.end(id).is_some()));
    r.pc.restored("the phone went back to a snapshot");
    r.phone = Phone::new(r.now);
    assert!(r.run(10, |r| r.end(id).is_some()));
    r.job(push("small.jar", &bytes(4_000))).unwrap();
    assert_eq!(r.phone.files.inbox.len(), 1);
}

/// The phone goes back to a moment it had a link in, which the PC has not: it learns so at the first thing it says.
#[test]
fn a_link_from_an_earlier_moment() {
    let mut r = Room::new();
    r.pc.push(push("big.jar", &bytes(400_000))).unwrap();
    assert!(!r.run(4_000, |_| false));
    assert!(r.phone.handle.is_some());
    r.pc.restored("the phone went back to a snapshot");
    assert!(r.run(10_000, |r| r.phone.handle.is_none()));
    r.job(push("small.jar", &bytes(4_000))).unwrap();
    assert_eq!(r.phone.files.inbox.len(), 1);
}

/// What the headset has told since the start.
fn at(r: &Room) -> Vec<Event> {
    let ups = r.ups.iter().filter_map(|u| match u {
        Update::Headset(e) => Some(e.clone()),
        _ => None,
    });
    ups.collect()
}

/// A headset beside the PC: the phone finds both, pairs with the headset, rings it, and the call's sound has its link.
#[test]
fn a_call_at_the_headset() {
    let mut r = Room::new();
    assert!(r.pc.set_headset(true, clock(r.now)));
    assert!(!r.pc.headset().unwrap().press(), "nobody is at its line");
    r.phone.command(1, op::INQUIRY, &[0x33, 0x8B, 0x9E, 4, 0]);
    assert!(r.run(6_000, |r| r.phone.found.len() == 2));
    let ear = Device::headset();
    assert_eq!(r.phone.found, [Device::default().address, ear.address]);
    let to = |sco: bool| [&ear.address[..], &[0x18, 0xCC, 1, 0, 0, 0, u8::from(sco)]].concat();
    (r.phone.calls, r.phone.locked, r.phone.code) = (Some(uuid::HEADSET), true, Some(&b"0000"[..]));
    r.phone.command(r.now, op::CREATE_CONNECTION, &to(true));
    let line = |r: &Room| at(r).contains(&Event::Headset(Heard::Connected));
    assert!(r.run(10_000, line), "{:?}", at(&r));
    assert_eq!(
        at(&r),
        [
            Event::Linked { phone: PHONE },
            Event::CodeAsked {
                phone: PHONE,
                code: String::from("0000")
            },
            Event::Paired { phone: PHONE },
            Event::Headset(Heard::Connected)
        ]
    );
    assert!(r.air().is_empty(), "the PC has no part in it");
    r.run(100, |_| false);
    r.phone.tell("\r\n+VGS=9\r\n");
    r.phone.tell("\r\nRING\r\n");
    r.run(100, |_| false);
    assert_eq!(
        at(&r)[4..],
        [Event::Headset(Heard::Speaker(9)), Event::Headset(Heard::Ring)]
    );
    assert!(r.pc.headset().unwrap().press());
    assert!(r.pc.headset().unwrap().turn_speaker(12));
    r.run(100, |_| false);
    assert_eq!(r.phone.told(), "AT+CKPD=200\r");
    r.phone.tell("\r\nOK\r\n");
    r.run(100, |_| false);
    assert_eq!(r.phone.told(), "AT+VGS=12\r");
    // the call's sound
    let h = r.phone.handle.unwrap().to_le_bytes();
    r.phone.command(r.now, op::ADD_SCO, &[h[0], h[1], 0x80, 0]);
    assert!(r.run(1_000, |r| r.phone.voice.is_some()));
    assert!(r.phone.c.voice());
    let v = r.phone.voice.unwrap().to_le_bytes();
    r.phone.command(r.now, op::DISCONNECT, &[v[0], v[1], 0x13]);
    assert!(r.run(1_000, |r| r.phone.voice.is_none()));
    r.run(100, |_| false);
    assert_eq!(
        at(&r)[6..],
        [Event::Headset(Heard::Voice(true)), Event::Headset(Heard::Voice(false))]
    );
    // taken away, it says so itself
    assert!(r.pc.set_headset(false, clock(r.now)));
    assert!(r.run(100, |r| r.phone.handle.is_none()));
    assert_eq!(
        at(&r)[8..],
        [Event::Headset(Heard::Gone), Event::Unlinked { phone: PHONE }]
    );
}

/// A phone that asks for Hands-Free alone, as S60's do: it gets the headset's other server, is asked there about its calls,
/// and by what it tells of them the one button takes a call, ends it, and dials the last number.
#[test]
fn a_call_by_hands_free() {
    let mut r = Room::new();
    assert!(r.pc.set_headset(true, clock(r.now)));
    let to = [&Device::headset().address[..], &[0x18, 0xCC, 1, 0, 0, 0, 1]].concat();
    r.phone.calls = Some(uuid::HANDS_FREE);
    r.phone.command(1, op::CREATE_CONNECTION, &to);
    let line = |r: &Room| at(r).contains(&Event::Headset(Heard::Connected));
    assert!(r.run(10_000, line), "{:?}", at(&r));
    let Some(Push::Headset(_, dlci, _)) = &r.phone.push else {
        panic!("no line to the headset");
    };
    assert_eq!(dlci >> 1, 2, "the server the record names");
    // what the phone says, and the headset after it
    let says = |r: &mut Room, words: &str| {
        if !words.is_empty() {
            r.phone.tell(words);
        }
        r.run(100, |_| false);
        r.phone.told()
    };
    assert_eq!(says(&mut r, ""), "AT+BRSF=16\r");
    assert_eq!(says(&mut r, "\r\n+BRSF: 0\r\n\r\nOK\r\n"), "AT+CIND=?\r");
    let names = "\r\n+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3))\r\n\r\nOK\r\n";
    assert_eq!(says(&mut r, names), "AT+CIND?\r");
    assert_eq!(says(&mut r, "\r\n+CIND: 1,0,0\r\n\r\nOK\r\n"), "AT+CMER=3,0,0,1\r");
    assert_eq!(says(&mut r, "\r\nOK\r\n"), "");
    let pressed = |r: &mut Room, words: &str| {
        assert_eq!(says(r, words), "");
        assert!(r.pc.headset().unwrap().press());
        let said = says(r, "");
        assert_eq!(says(r, "\r\nOK\r\n"), "");
        said
    };
    assert_eq!(pressed(&mut r, "\r\n+CIEV: 3,1\r\n\r\nRING\r\n"), "ATA\r");
    assert_eq!(pressed(&mut r, "\r\n+CIEV: 2,1\r\n\r\n+CIEV: 3,0\r\n"), "AT+CHUP\r");
    assert_eq!(pressed(&mut r, "\r\n+CIEV: 2,0\r\n"), "AT+BLDN\r");
    assert_eq!(at(&r).last(), Some(&Event::Headset(Heard::Ring)));
}

/// A computer has no sound: the phone's call for a voice link is refused.
#[test]
fn no_voice_with_the_pc() {
    let mut r = Room::new();
    let to = [&Device::default().address[..], &[0x18, 0xCC, 1, 0, 0, 0, 1]].concat();
    r.phone.command(1, op::CREATE_CONNECTION, &to);
    assert!(r.run(1_000, |r| r.phone.handle.is_some()));
    let h = r.phone.handle.unwrap().to_le_bytes();
    r.phone.command(r.now, op::ADD_SCO, &[h[0], h[1], 0x80, 0]);
    r.run(2_000, |_| false);
    assert_eq!((r.phone.voice, r.phone.c.voice()), (None, false));
    assert!(r.phone.handle.is_some());
}
