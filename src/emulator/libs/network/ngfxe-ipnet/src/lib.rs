// SPDX-License-Identifier: MPL-2.0

//! The operator's IP network behind the GGSN: IPv4, UDP, TCP, DNS, the WAP and HTTP gateway, the MMSC, push-to-talk,
//! the relay.
//!
//! The network is `10.64.0.0/16`, inside the machine. The GGSN (`ngfxe-vnet`) hands it every IPv4 packet a handset
//! sends and collects its packets for the handsets ([`Network::pop`]). All of it is state: the core in `ngfxe-vnet`'s
//! `net.ip` section ([`state`]), each optional service in its own (`net.inet`, `net.poc`, `net.mms`, `net.relay`,
//! `net.stream`, `net.mail`, `net.sync`).
//!
//! **On the gateway** ([`GATEWAY`], `10.64.0.1`):
//!
//! - DNS on UDP 53 ([`dns`]);
//! - the origin server on TCP 80 and the proxy on 8080 ([`http`]), and the WAP 1.x gateway on UDP 9201 and 9200
//!   ([`wsp`] over [`wtp`], headers in [`wsph`]), all three in front of one gateway ([`gate`], its cookie jar in
//!   [`cookie`]) that routes a request by its URL and answers in the markup the browser takes;
//! - the operator's site ([`site`]), its test pages (`/t/…`, [`probe`]) and a canned sample of the modern web
//!   ([`sample`]); any other host is the internet, "not connected" unless the internet port is on;
//! - the MMSC ([`mms`]), push-to-talk ([`poc`]: SIP on UDP 5060, voice and talk control on 6000) and Java apps offered
//!   over the air ([`apps`]);
//! - ICMP echo.
//!
//! With `--net stream=on` the gateway is the operator's streaming server too: RTSP on TCP 554, its clip in RTP from UDP
//! 6970 ([`stream`]). Streams come from it alone, never from the internet.
//!
//! With `--net mail=on` it is the operator's mail service as well: SMTP, POP3 and IMAP4 on TCP 25, 110 and 143, one
//! mailbox ([`mail`]). Mail goes nowhere outside the machine.
//!
//! With `--net sync=on` it is the operator's Sync service too: SyncML over HTTP, for a phone's contacts, calendar and
//! tasks ([`sync`]).
//!
//! It is the operator's picture server as well: the pictures a phone's image uploader posts go to the host
//! ([`pictures`]).
//!
//! With `--net relay=on` the host carries a phone's own connections to addresses outside the network ([`relay`]), and
//! those the phone opens through the proxy for its own TLS ([`relay::tunnel`]). Otherwise such a packet gets ICMP
//! network unreachable (RFC 792); a UDP datagram to a port nobody serves gets port unreachable, and a TCP segment a
//! reset. [`wire`] reads and writes the packets; [`tcp`] keeps the connections.
//!
//! **Time** is the machine's: every entry takes `now` in machine ticks, and timers run when [`Network::poll`] is called
//! at or after [`Network::next_due`]. No host access, no global state, no randomness (TCP's initial sequence numbers
//! come from a counter).
//!
//! With **the internet port** ([`inet`], `--net internet=host`) a request for a page or a name outside the zone goes to
//! the host and is answered at a later step.
//!
//! `no_std` + `alloc`.

#![no_std]

extern crate alloc;

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use ngfxe_emu_core::net_options::Content;

pub mod apps;
pub mod cookie;
pub mod dns;
pub mod gate;
pub mod http;
pub mod inet;
pub mod mail;
pub mod mms;
pub mod pictures;
pub mod poc;
pub mod probe;
pub mod relay;
pub mod sample;
pub mod site;
pub mod state;
pub mod stream;
pub mod sync;
pub mod wsp;
pub mod wsph;
pub mod wtp;

pub use ngfxe_tcpip::{tcp, wire};

use tcp::{CONNS, Tcp4};
use wire::{Ends, PROTO_ICMP, PROTO_TCP, PROTO_UDP};

/// The operator's gateway: DNS, web site, proxy \[S\].
pub const GATEWAY: [u8; 4] = [10, 64, 0, 1];
/// [`GATEWAY`] as text, as in a URL or a `Host` header (a test holds the two equal).
pub const GATEWAY_TEXT: &str = "10.64.0.1";
/// The refusal where the network has no mail service.
const NO_MAIL: &str = "this network has no mail service (--net gprs=1,internet=operator,mail=on)";
/// The operator's network, `10.64.0.0/16` \[S\].
pub const NET: [u8; 2] = [10, 64];
/// The origin server's port.
pub const PORT_HTTP: u16 = 80;
/// The proxy's port (the settings' default).
pub const PORT_PROXY: u16 = 8080;
/// The DNS port.
pub const PORT_DNS: u16 = 53;
/// Packets queued for the GGSN, at most \[S\]; more are dropped and counted.
pub const OUT_MAX: usize = 64;
/// The longest network name kept, octets \[S\].
pub const NETWORK_NAME_MAX: usize = 32;

/// The service on a connection.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Service {
    /// Opened on the proxy's port.
    pub proxy: bool,
    /// Its one request is answered.
    pub answered: bool,
}

/// The optional services, chosen from `--net` at [`Network::new`] and fixed after: wiring, not state. A service with
/// state saves it in its own section.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Services {
    /// The internet port ([`inet`], `--net internet=host`).
    pub internet: bool,
    /// How the gateway passes on other sites' pages (`--net content=`).
    pub content: Content,
    /// The push-to-talk service ([`poc`]).
    pub poc: bool,
    /// The operator's MMSC ([`mms`]).
    pub mms: bool,
    /// The relay ([`relay`], `--net relay=on`).
    pub relay: bool,
    /// The operator's streaming server ([`stream`], `--net stream=on`).
    pub stream: bool,
    /// The operator's mail service ([`mail`], `--net mail=on`).
    pub mail: bool,
    /// The operator's Sync service ([`sync`], `--net sync=on`).
    pub sync: bool,
}

/// The operator's network.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Network {
    /// The name its pages show (the cell's long name; a build fact).
    pub name: [u8; NETWORK_NAME_MAX],
    /// The name's length.
    pub name_len: u8,
    /// TCP.
    pub tcp: Tcp4,
    /// The service on each connection.
    pub svc: [Service; CONNS],
    /// The WAP 1.x gateway (WSP on UDP 9200 and 9201).
    pub wap: wsp::Wap,
    /// The gateway's cookie jar ([`cookie`]).
    pub jar: cookie::Jar,
    /// The internet port ([`inet`]), saved in `net.inet`.
    pub inet: inet::Port,
    /// How the gateway passes on other sites' pages ([`Services::content`]): wiring, in no section. A recording names
    /// it in its options; a snapshot's waiting requests are answered under the loading session's setting.
    content: Content,
    /// Packets for the handsets, oldest first.
    pub out: VecDeque<Vec<u8>>,
    /// The IP identification of the last packet sent.
    pub ip_id: u16,
    /// Packets received.
    pub n_in: u32,
    /// Packets not read (malformed, a bad checksum, a fragment).
    pub n_bad: u32,
    /// ICMP destination unreachables sent.
    pub n_unreach: u32,
    /// DNS queries answered.
    pub n_dns: u32,
    /// DNS answers of "no such name".
    pub n_nxdomain: u32,
    /// HTTP requests and WSP methods answered.
    pub n_http: u32,
    /// ICMP echoes answered.
    pub n_ping: u32,
    /// Packets dropped: the queue was full.
    pub n_drop: u32,
    /// Trace lines ([`Network::take_lines`]; not state).
    lines: Vec<String>,
    /// Whether trace lines are kept ([`Network::set_output`]; wiring).
    log: bool,
    /// The push-to-talk service ([`poc`], `--net poc=on`), saved in `net.poc`.
    poc: Option<alloc::boxed::Box<poc::Service>>,
    /// The MMSC ([`mms`]), with the operator's internet on; saved in `net.mms`.
    mms: Option<alloc::boxed::Box<mms::Mmsc>>,
    /// The relay ([`relay`], `--net relay=on`), saved in `net.relay`.
    relay: Option<alloc::boxed::Box<relay::Relay>>,
    /// The streaming server ([`stream`], `--net stream=on`), saved in `net.stream`.
    stream: Option<alloc::boxed::Box<stream::Stream>>,
    /// The mail service ([`mail`], `--net mail=on`), saved in `net.mail`.
    mail: Option<alloc::boxed::Box<mail::Service>>,
    /// The Sync service ([`sync`], `--net sync=on`), saved in `net.sync`.
    sync: Option<alloc::boxed::Box<sync::Sync>>,
    /// The picture server ([`pictures`]), in no section: it keeps nothing the phone could ask for.
    pictures: pictures::Pictures,
    /// The suites offered over the air ([`apps`]): content outside the phone, in no section (a restoring session
    /// offers its own).
    pub apps: apps::Apps,
    /// Notes for the host, such as each page served ([`Network::take_notes`]; not state).
    notes: Vec<String>,
    /// Whether notes are kept ([`Network::set_output`], the caller's `NET` lines switch; wiring).
    say: bool,
}

impl Network {
    /// A network named `name` (at most [`NETWORK_NAME_MAX`] octets kept) on a machine clocked at `hz`, offering
    /// `services`.
    #[must_use]
    pub fn new(hz: u64, name: &[u8], services: Services) -> Network {
        let mut n = [0u8; NETWORK_NAME_MAX];
        let k = name.len().min(NETWORK_NAME_MAX);
        n[..k].copy_from_slice(&name[..k]);
        Network {
            name: n,
            name_len: k as u8,
            tcp: Tcp4::new(hz),
            svc: [Service::default(); CONNS],
            wap: wsp::Wap::default(),
            jar: cookie::Jar::default(),
            inet: inet::Port {
                on: services.internet,
                ..inet::Port::default()
            },
            content: services.content,
            out: VecDeque::new(),
            ip_id: 0,
            n_in: 0,
            n_bad: 0,
            n_unreach: 0,
            n_dns: 0,
            n_nxdomain: 0,
            n_http: 0,
            n_ping: 0,
            n_drop: 0,
            lines: Vec::new(),
            log: false,
            poc: services.poc.then(alloc::boxed::Box::default),
            mms: services.mms.then(alloc::boxed::Box::default),
            relay: services.relay.then(alloc::boxed::Box::default),
            stream: services.stream.then(alloc::boxed::Box::default),
            mail: services.mail.then(alloc::boxed::Box::default),
            sync: services.sync.then(alloc::boxed::Box::default),
            pictures: pictures::Pictures::default(),
            apps: apps::Apps::default(),
            notes: Vec::new(),
            say: false,
        }
    }

    /// The services it was built with.
    #[must_use]
    pub fn services(&self) -> Services {
        Services {
            internet: self.inet.on,
            content: self.content,
            poc: self.poc.is_some(),
            mms: self.mms.is_some(),
            relay: self.relay.is_some(),
            stream: self.stream.is_some(),
            mail: self.mail.is_some(),
            sync: self.sync.is_some(),
        }
    }

    /// The internet port, the push-to-talk service and the relay as a new network has them: what a snapshot of a network
    /// without them leaves.
    pub fn ports_new(&mut self) {
        self.inet = inet::Port {
            on: self.inet.on,
            ..inet::Port::default()
        };
        if let Some(p) = self.poc.as_deref_mut() {
            *p = poc::Service::default();
        }
        if let Some(r) = self.relay.as_deref_mut() {
            *r = relay::Relay::default();
        }
    }

    /// The push-to-talk service, if offered.
    pub fn poc_mut(&mut self) -> Option<&mut poc::Service> {
        self.poc.as_deref_mut()
    }

    /// The MMSC, if any.
    #[must_use]
    pub fn mms(&self) -> Option<&mms::Mmsc> {
        self.mms.as_deref()
    }

    /// The MMSC, if any.
    pub fn mms_mut(&mut self) -> Option<&mut mms::Mmsc> {
        self.mms.as_deref_mut()
    }

    /// The relay, if offered.
    #[must_use]
    pub fn relay(&self) -> Option<&relay::Relay> {
        self.relay.as_deref()
    }

    /// The relay, if offered.
    pub fn relay_mut(&mut self) -> Option<&mut relay::Relay> {
        self.relay.as_deref_mut()
    }

    /// The streaming server, if offered.
    #[must_use]
    pub fn stream(&self) -> Option<&stream::Stream> {
        self.stream.as_deref()
    }

    /// The streaming server, if offered.
    pub fn stream_mut(&mut self) -> Option<&mut stream::Stream> {
        self.stream.as_deref_mut()
    }

    /// The mail service, if offered.
    #[must_use]
    pub fn mail(&self) -> Option<&mail::Service> {
        self.mail.as_deref()
    }

    /// The mail service, if offered.
    pub fn mail_mut(&mut self) -> Option<&mut mail::Service> {
        self.mail.as_deref_mut()
    }

    /// The Sync service, if offered.
    #[must_use]
    pub fn sync(&self) -> Option<&sync::Sync> {
        self.sync.as_deref()
    }

    /// The Sync service, if offered.
    pub fn sync_mut(&mut self) -> Option<&mut sync::Sync> {
        self.sync.as_deref_mut()
    }

    /// Machine ticks per millisecond, every service's time base (a build fact, saved with TCP's state).
    #[must_use]
    pub(crate) fn ticks_ms(&self) -> u64 {
        self.tcp.ticks_ms
    }

    /// The gateway's context ([`gate::Ctx`]), the WAP gateway and the connections, borrowed apart.
    fn gateway(&mut self) -> (gate::Ctx<'_>, &mut wsp::Wap, &mut [tcp::Conn; CONNS]) {
        let ctx = gate::Ctx {
            name: &self.name[..usize::from(self.name_len)],
            jar: &mut self.jar,
            content: self.content,
            room: usize::MAX,
            mms: self.mms.as_deref_mut(),
            sync: self.sync.as_deref_mut(),
            pictures: &mut self.pictures,
            apps: &self.apps,
            stream: self.stream.is_some(),
        };
        (ctx, &mut self.wap, &mut self.tcp.conns)
    }

    fn line(&mut self, f: core::fmt::Arguments<'_>) {
        if self.log {
            self.lines.push(alloc::format!("{f}"));
        }
    }

    fn note(&mut self, f: core::fmt::Arguments<'_>) {
        if self.say {
            self.notes.push(alloc::format!("{f}"));
        }
    }

    /// Sets whether trace lines ([`Network::take_lines`]) and notes for the host ([`Network::take_notes`]) are kept.
    /// Wiring, not state; both off in a new network.
    pub fn set_output(&mut self, log: bool, say: bool) {
        self.log = log;
        self.say = say;
    }

    /// The notes since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// The trace lines since the last call.
    pub fn take_lines(&mut self) -> Vec<String> {
        core::mem::take(&mut self.lines)
    }

    fn emit(&mut self, p: Vec<u8>) {
        if self.out.len() >= OUT_MAX {
            self.n_drop = self.n_drop.wrapping_add(1);
            return;
        }
        self.out.push_back(p);
    }

    fn emit_all(&mut self, ps: Vec<Vec<u8>>) {
        for p in ps {
            self.emit(p);
        }
    }

    /// Sends `data` in a UDP datagram between `e`'s ends, under the next IP identification; a datagram over the MTU
    /// goes in fragments.
    fn send_udp(&mut self, e: &Ends, data: &[u8]) {
        self.ip_id = self.ip_id.wrapping_add(1);
        let pk = wire::udp_packet(e, self.ip_id, data);
        self.emit_all(wire::fragments(pk, wire::MTU));
    }

    /// Sends what TCP may send at `now`.
    fn poll_tcp(&mut self, now: u64) {
        let mut out = Vec::new();
        let mut id = self.ip_id;
        self.tcp.poll(now, &mut id, &mut out);
        self.ip_id = id;
        self.emit_all(out);
    }

    /// The next packet for a handset, oldest first.
    pub fn pop(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    /// The octets the network has for the handsets and has not sent yet: TCP waits for its segments' acknowledgements,
    /// WTP for its group's.
    #[must_use]
    pub fn unsent(&self) -> usize {
        self.tcp.unsent() + self.wap.unsent()
    }

    /// The earliest tick a timer runs out.
    #[must_use]
    pub fn next_due(&self) -> Option<u64> {
        let ms = self.ticks_ms();
        [
            self.tcp.next_due(),
            self.wap.next_due(ms),
            self.inet.next_due(ms),
            self.poc.as_ref().and_then(|p| p.next_due()),
            self.relay_next_due(),
            self.stream.as_ref().and_then(|s| s.next_due(ms)),
            self.sync.as_ref().and_then(|s| s.next_due(ms)),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Sends the push-to-talk service's datagrams from the gateway and keeps its notes and lines.
    fn poc_done(&mut self, d: poc::Done) {
        for l in d.lines {
            self.line(format_args!("{l}"));
        }
        for n in d.notes {
            self.note(format_args!("{n}"));
        }
        for o in d.out {
            let e = Ends {
                src: GATEWAY,
                dst: o.dst,
                src_port: o.src_port,
                dst_port: o.dst_port,
            };
            self.send_udp(&e, &o.data);
        }
    }

    /// Passes a frame from the push-to-talk link ([`poc::link`]) at tick `now` to the service; false without one.
    pub fn poc_frame(&mut self, now: u64, frame: &[u8]) -> bool {
        let ms = self.ticks_ms();
        let Some(svc) = self.poc.as_mut() else {
            return false;
        };
        let d = svc.frame_in(now, ms, frame);
        self.poc_done(d);
        true
    }

    /// Moves the MMSC's notes into the network's, in order.
    fn mms_said(&mut self) {
        let notes = self.mms.as_deref_mut().map(mms::Mmsc::take_notes).unwrap_or_default();
        for n in notes {
            self.note(format_args!("{n}"));
        }
    }

    /// Sets the MMSC's clock before each call that may reach it: the network's clock in seconds since 1970-01-01 00:00
    /// UTC, which a message's `Date` takes as is, and whether it was `given` for the run ([`mms::Mmsc::clock_given`]).
    pub fn mms_clock(&mut self, seconds: u64, given: bool) {
        if let Some(m) = self.mms.as_deref_mut() {
            m.clock = seconds;
            m.clock_given = given;
        }
    }

    /// Puts a message for the phone into the MMSC ([`mms::Mmsc::deliver`]) and returns which it is, from 1.
    ///
    /// # Errors
    ///
    /// No MMSC (the operator's internet is off), or why the MMSC refused the message.
    pub fn mms_deliver(&mut self, from: &str, subject: &str, parts: Vec<mms::Part>) -> Result<u32, String> {
        let Some(m) = self.mms.as_deref_mut() else {
            return Err(String::from(
                "this network has no MMSC (--net gprs=1,internet=operator)",
            ));
        };
        let r = m.deliver(from, subject, parts);
        self.mms_said();
        r
    }

    /// Moves the mail service's notes and trace lines into the network's, in order.
    fn mail_said(&mut self) {
        let Some(m) = self.mail.as_deref_mut() else {
            return;
        };
        let (notes, lines) = (m.take_notes(), m.take_lines());
        for l in lines {
            self.line(format_args!("MAIL {l}"));
        }
        for n in notes {
            self.note(format_args!("{n}"));
        }
    }

    /// Sets the mail service's clock before each call that may reach it: the network's clock in seconds since
    /// 1970-01-01 00:00 UTC, from which a message has its `Date`.
    pub fn mail_clock(&mut self, seconds: u64) {
        if let Some(m) = self.mail.as_deref_mut() {
            m.at(seconds);
        }
    }

    /// Puts mail `m` for the phone into its mailbox ([`mail::Service::deliver`]) and returns which it is, from 1.
    ///
    /// # Errors
    ///
    /// No mail service, or why it refused the mail.
    pub fn mail_deliver(&mut self, m: &ngfxe_media::mail::Mail) -> Result<u32, String> {
        let Some(svc) = self.mail.as_deref_mut() else {
            return Err(String::from(NO_MAIL));
        };
        let r = svc.deliver(m);
        self.mail_said();
        r
    }

    /// Puts the phone's mailbox back as the host kept it ([`mail::Service::put_back`]).
    ///
    /// # Errors
    ///
    /// No mail service, or why it refused the mailbox.
    pub fn mailbox_back(&mut self, kept: &ngfxe_emu_core::mailbox::Mailbox) -> Result<(), String> {
        let Some(svc) = self.mail.as_deref_mut() else {
            return Err(String::from(NO_MAIL));
        };
        let r = svc.put_back(kept);
        self.mail_said();
        r
    }

    /// The mails the phone sent since the last call, oldest first, for the host.
    pub fn mail_take_sent(&mut self) -> Vec<mail::Sent> {
        self.mail
            .as_deref_mut()
            .map(mail::Service::take_sent)
            .unwrap_or_default()
    }

    /// The pictures the phone uploads, as far as they came since the last call, for the host.
    pub fn take_uploads(&mut self) -> Vec<ngfxe_emu_core::upload::Upload> {
        self.pictures.take_news()
    }

    /// Hears from the picture server which picture's connection is gone, and moves its notes into the network's.
    fn pictures_said(&mut self) {
        self.pictures.settle(&self.tcp.conns);
        for n in self.pictures.take_notes() {
            self.note(format_args!("{n}"));
        }
    }

    /// The phone has closed its last data connection, or left GPRS: a synchronisation it was in the middle of has ended,
    /// and a picture has broken off, its connection let go.
    pub fn phone_left(&mut self) {
        for i in 0..CONNS {
            if pictures::comes(&self.tcp.conns[i]) {
                (self.tcp.conns[i], self.svc[i]) = Default::default();
            }
        }
        self.pictures_said();
        if let Some(s) = self.sync.as_deref_mut() {
            s.phone_left();
            self.sync_said();
        }
    }

    /// Moves the Sync service's notes into the network's, in order.
    fn sync_said(&mut self) {
        let notes = self.sync.as_deref_mut().map(sync::Sync::take_notes).unwrap_or_default();
        for n in notes {
            self.note(format_args!("{n}"));
        }
    }

    /// Offers a suite over the air at `apps.operator` ([`apps::Apps::offer`]) and returns its descriptor's URL.
    ///
    /// # Errors
    ///
    /// Why the suite is not offered.
    pub fn ota_offer(&mut self, jad: &[u8], jar: &[u8]) -> Result<String, String> {
        let r = self.apps.offer(jad, jar);
        if let Ok(url) = &r {
            self.note(format_args!("the operator's applications: a suite offered at {url}"));
        }
        r
    }

    /// Turns the MMSC's echo on or off (what the phone sends comes back to it); false without an MMSC.
    pub fn mms_echo(&mut self, on: bool) -> bool {
        let Some(m) = self.mms.as_deref_mut() else {
            return false;
        };
        m.echo = on;
        self.note(format_args!("the MMSC: echo {}", if on { "on" } else { "off" }));
        true
    }

    /// The MMSC's notifications and delivery reports for the network to push, at most `room` of them, each once; no
    /// report while the phone is off (`on`).
    pub fn mms_take_pushes(&mut self, room: usize, on: bool) -> Vec<Vec<u8>> {
        let m = self.mms.as_deref_mut();
        m.map(|m| m.take_pushes(room, on)).unwrap_or_default()
    }

    /// The phone may lose what comes in the next `for_s` seconds: delivery reports wait them out
    /// ([`mms::Mmsc::hold_reports`]).
    pub fn mms_hold_reports(&mut self, for_s: u64) {
        if let Some(m) = self.mms.as_deref_mut() {
            m.hold_reports(for_s);
        }
    }

    /// The phone took a notification that begins with `start`, and may lose it: once more `delay` seconds from now
    /// ([`mms::Mmsc::again`]).
    pub fn mms_again(&mut self, start: &[u8], delay: u64) {
        if let Some(m) = self.mms.as_deref_mut() {
            m.again(start, delay);
        }
    }

    /// The messages the phone sent since the last call, oldest first, for the host.
    pub fn mms_take_sent(&mut self) -> Vec<mms::Message> {
        self.mms.as_deref_mut().map(mms::Mmsc::take_sent).unwrap_or_default()
    }

    /// The messages the phone would not take since the last call, oldest first, for the host.
    pub fn mms_take_refused(&mut self) -> Vec<mms::Refused> {
        self.mms.as_deref_mut().map(mms::Mmsc::take_refused).unwrap_or_default()
    }

    /// Sends ICMP destination unreachable (RFC 792 type 3) with `code`, quoting `p`'s header and first eight octets.
    fn unreachable(&mut self, p: &[u8], ip: &wire::Ipv4<'_>, code: u8) {
        let ihl = usize::from(p[0] & 0x0F) * 4;
        let quote = &p[..(ihl + 8).min(p.len())];
        let mut body = alloc::vec![3u8, code, 0, 0, 0, 0, 0, 0];
        body.extend_from_slice(quote);
        let c = wire::checksum(&body, 0);
        body[2..4].copy_from_slice(&c.to_be_bytes());
        let src = if ip.dst[..2] == NET { ip.dst } else { GATEWAY };
        let mut pk = alloc::vec![0u8; wire::IPV4_HDR + body.len()];
        self.ip_id = self.ip_id.wrapping_add(1);
        wire::write_ipv4(&mut pk, src, ip.src, PROTO_ICMP, self.ip_id, body.len());
        pk[wire::IPV4_HDR..].copy_from_slice(&body);
        self.n_unreach = self.n_unreach.wrapping_add(1);
        self.emit(pk);
    }

    /// Takes an IPv4 packet from a handset at tick `now`.
    pub fn input(&mut self, now: u64, p: &[u8]) {
        self.n_in = self.n_in.wrapping_add(1);
        let ip = match wire::parse_ipv4(p) {
            Ok(ip) => ip,
            Err(why) => {
                self.n_bad = self.n_bad.wrapping_add(1);
                self.line(format_args!("IP   refused ({why:?})"));
                return;
            }
        };
        if ip.dst != GATEWAY {
            if self.relay.is_some() && ip.dst[..2] != NET {
                match ip.proto {
                    PROTO_TCP => return self.relay_tcp(now, p, &ip),
                    PROTO_UDP => return self.relay_udp(now, p, &ip),
                    _ => {}
                }
            }
            let [a, b, c, d] = ip.dst;
            self.line(format_args!("IP   to {a}.{b}.{c}.{d}: not on the operator's network"));
            if ip.proto != PROTO_ICMP {
                self.unreachable(p, &ip, if ip.dst[..2] == NET { 1 } else { 0 });
            }
            return;
        }
        match ip.proto {
            PROTO_UDP => self.udp(now, p, &ip),
            PROTO_TCP => self.tcp_in(now, &ip),
            PROTO_ICMP => {
                self.ip_id = self.ip_id.wrapping_add(1);
                if let Some(r) = wire::icmp_echo_reply(&ip, self.ip_id) {
                    self.n_ping = self.n_ping.wrapping_add(1);
                    self.emit(r);
                }
            }
            _ => self.unreachable(p, &ip, 2),
        }
    }

    fn udp(&mut self, now: u64, p: &[u8], ip: &wire::Ipv4<'_>) {
        let Some(u) = wire::parse_udp(ip) else {
            self.n_bad = self.n_bad.wrapping_add(1);
            return;
        };
        let e = Ends {
            src: ip.dst,
            dst: ip.src,
            src_port: u.dst_port,
            dst_port: u.src_port,
        };
        if u.dst_port == wsp::PORT_CO || u.dst_port == wsp::PORT_CL {
            self.wap_in(now, &e, u.data);
            return;
        }
        let ms = self.ticks_ms();
        if let Some(svc) = self.poc.as_mut()
            && (u.dst_port == poc::PORT_SIP || u.dst_port == poc::PORT_STP)
        {
            let d = svc.input(now, ms, ip.src, u.src_port, u.dst_port, u.data);
            self.poc_done(d);
            return;
        }
        if let Some(st) = self.stream.as_deref_mut()
            && (u.dst_port == stream::SERVER_PORT || u.dst_port == stream::SERVER_PORT + 1)
        {
            st.heard(now, ip.src, u.dst_port);
            return;
        }
        if u.dst_port != PORT_DNS {
            self.unreachable(p, ip, 3);
            return;
        }
        let mut name = [0u8; dns::NAME_MAX + 1];
        let answer = match dns::parse_query(u.data, &mut name) {
            None => return,
            Some(Err((id, bad))) => Vec::from(&dns::error(id, bad)[..]),
            Some(Ok(q)) if self.inet.on && dns::lookup(&name[..q.name_len]) == dns::Lookup::NoSuchName => {
                // a name outside the zone: a kept resolution, or ask the host
                let n = &name[..q.name_len];
                match self.inet_dns(now, &e, u.data, &q, n) {
                    Some(a) => a,
                    None => return,
                }
            }
            Some(Ok(q)) => {
                let n = &name[..q.name_len];
                let found = dns::lookup(n);
                self.n_dns = self.n_dns.wrapping_add(1);
                if found == dns::Lookup::NoSuchName {
                    self.n_nxdomain = self.n_nxdomain.wrapping_add(1);
                }
                self.line(format_args!(
                    "DNS  {} type {} -> {}",
                    Text(n),
                    q.qtype,
                    match found {
                        dns::Lookup::Found(_) => "the operator's gateway",
                        dns::Lookup::NoSuchName => "no such name",
                    }
                ));
                dns::answer(&q, found)
            }
        };
        self.send_udp(&e, &answer);
    }

    fn tcp_in(&mut self, now: u64, ip: &wire::Ipv4<'_>) {
        let Some(t) = wire::parse_tcp(ip) else {
            self.n_bad = self.n_bad.wrapping_add(1);
            return;
        };
        let mut out = Vec::new();
        let mut id = self.ip_id;
        let fresh = t.flags & wire::flag::SYN != 0 && t.flags & wire::flag::ACK == 0;
        let (streams, mails) = (self.stream.is_some(), self.mail.is_some());
        let i = self.tcp.input(
            now,
            ip,
            &t,
            |port| {
                port == PORT_HTTP
                    || port == PORT_PROXY
                    || (streams && port == stream::PORT)
                    || (mails && mail::Proto::on(port) != mail::Proto::None)
            },
            &mut id,
            &mut out,
        );
        self.ip_id = id;
        if let Some(i) = i {
            if fresh
                && self.tcp.conns[i].state == tcp::State::SynRcvd
                && self.tcp.conns[i].snd_nxt == self.tcp.conns[i].snd_una
            {
                self.svc[i] = Service {
                    proxy: t.dst_port == PORT_PROXY,
                    answered: false,
                };
                let [a, b, c, d] = ip.src;
                self.line(format_args!(
                    "TCP  {a}.{b}.{c}.{d}:{} -> port {}: open",
                    t.src_port, t.dst_port
                ));
                if t.dst_port == stream::PORT {
                    self.note(format_args!(
                        "the operator's streaming server: a connection from {a}.{b}.{c}.{d}:{}",
                        t.src_port
                    ));
                }
                if let Some(m) = self.mail.as_deref_mut() {
                    m.open(i, t.dst_port);
                }
            }
            // a mail connection carries no HTTP for the internet port to take
            let mailed = mails && mail::Proto::on(self.tcp.conns[i].lport) != mail::Proto::None;
            let taken =
                !mailed && self.inet.on && !self.svc[i].answered && (self.tunnel_ask(now, i) || self.inet_http(now, i));
            if !taken {
                self.service(i, now);
            }
        }
        self.emit_all(out);
        self.poll(now);
    }

    /// A datagram to the WAP gateway.
    fn wap_in(&mut self, now: u64, e: &Ends, data: &[u8]) {
        // the internet port takes the methods for the internet, PDU by PDU in order, and leaves the rest to the gateway
        if self.inet.on {
            self.inet_wsp(now, e, data, e.src_port == wsp::PORT_CO);
        } else {
            self.wap_run(now, e, data);
        }
    }

    /// Runs the operator's WAP gateway on a datagram (or one PDU of a concatenated one).
    pub(crate) fn wap_run(&mut self, now: u64, e: &Ends, data: &[u8]) {
        let (mut ctx, wap, _) = self.gateway();
        let (out, dids) = if e.src_port == wsp::PORT_CO {
            wap.wtp(now, e, data, &mut ctx)
        } else {
            let (r, did) = wap.connectionless(data, &mut ctx);
            (r.into_iter().collect(), alloc::vec![did])
        };
        for did in dids {
            self.wap_said(e, did);
        }
        for d in out {
            self.send_udp(e, &d);
        }
    }

    /// Traces and notes what the WAP gateway did.
    fn wap_said(&mut self, e: &Ends, did: wsp::Did) {
        match did {
            wsp::Did::Quiet => {}
            wsp::Did::Connected(id, info) => {
                self.line(format_args!("WSP  session {id} connected (port {})", e.src_port));
                self.line(format_args!("WSP  connect: {info}"));
            }
            wsp::Did::Answered(uri, status, len, trace) => {
                self.n_http = self.n_http.wrapping_add(1);
                self.mms_said();
                self.sync_said();
                let method = trace.split(' ').next().unwrap_or("GET");
                self.note(format_args!(
                    "the operator's gateway: WSP {method} {} -> {status}",
                    Text(&uri)
                ));
                self.line(format_args!("WSP  {method} {}: {status}, {len} octets", Text(&uri)));
                self.line(format_args!("WSP  request: {trace}"));
            }
        }
    }

    /// Runs the service on connection `i` at tick `now`.
    fn service(&mut self, i: usize, now: u64) {
        let ms = self.ticks_ms();
        if self.tcp.conns[i].lport == stream::PORT
            && let Some(st) = self.stream.as_deref_mut()
        {
            let served = st.serve(&mut self.tcp.conns[i], now, ms);
            self.stream_said(served);
            return;
        }
        if mail::Proto::on(self.tcp.conns[i].lport) != mail::Proto::None
            && let Some(m) = self.mail.as_deref_mut()
        {
            m.serve(i, &mut self.tcp.conns[i]);
            self.mail_said();
            return;
        }
        if self.svc[i].answered {
            // the rest of a request refused at its head goes nowhere, and makes room for what follows
            let rest = &mut self.tcp.conns[i].recv;
            if rest.len() > http::HEAD_MAX {
                rest.clear();
            }
            return;
        }
        let proxy = self.svc[i].proxy;
        let (mut ctx, _, conns) = self.gateway();
        match http::serve(&mut conns[i], &mut ctx) {
            http::Served::Waiting => {}
            http::Served::Closed => self.svc[i].answered = true,
            http::Served::Answered(line, status, len, all) => {
                self.svc[i].answered = true;
                self.n_http = self.n_http.wrapping_add(1);
                self.mms_said();
                self.sync_said();
                if !all.is_empty() {
                    self.line(format_args!("HTTP head: {all}"));
                }
                let request = line.split(|&c| c == b'[').next().unwrap_or(&[]).trim_ascii_end();
                self.note(format_args!(
                    "the operator's gateway: HTTP {}{} -> {status}",
                    if proxy { "(proxy) " } else { "" },
                    Text(request)
                ));
                self.line(format_args!(
                    "HTTP {}{}: {status}, {len} octets",
                    if proxy { "(proxy) " } else { "" },
                    Text(&line)
                ));
            }
        }
    }

    /// Traces what the streaming server answered: each request whole, and a note for the host.
    fn stream_said(&mut self, served: stream::Served) {
        let all = match served {
            stream::Served::Answered(all) => all,
            stream::Served::Closed => {
                // the session's control is gone: its stream stops
                if let Some(st) = self.stream.as_deref_mut()
                    && st.session.id != 0
                {
                    st.end_session();
                    self.note(format_args!(
                        "the operator's streaming server: the phone closed its connection; the session ends"
                    ));
                }
                return;
            }
            stream::Served::Waiting => return,
        };
        for a in all {
            self.note(format_args!(
                "the operator's streaming server: {} -> {}{}",
                Text(a.request.as_bytes()),
                a.status,
                a.detail
            ));
            self.line(format_args!("RTSP {} -> {}", Text(a.request.as_bytes()), a.status));
            self.line(format_args!("RTSP head: {}", Text(a.headers.as_bytes())));
        }
    }

    /// Runs the timers at `now` and sends what TCP may.
    pub fn poll(&mut self, now: u64) {
        if self.inet.on {
            self.inet_poll(now);
        }
        let ms = self.ticks_ms();
        if let Some(svc) = self.poc.as_mut() {
            let d = svc.poll(now, ms);
            self.poc_done(d);
        }
        if self.relay.is_some() {
            self.relay_poll(now);
        }
        if let Some(st) = self.stream.as_deref_mut() {
            let done = st.poll(now, ms);
            for n in done.notes {
                self.note(format_args!("{n}"));
            }
            for o in done.out {
                let e = Ends {
                    src: GATEWAY,
                    dst: o.dst,
                    src_port: o.src_port,
                    dst_port: o.dst_port,
                };
                self.send_udp(&e, &o.data);
            }
        }
        if let Some(s) = self.sync.as_deref_mut() {
            s.poll(now, ms);
            self.sync_said();
        }
        self.poll_tcp(now);
        self.pictures_said();
        if let Some(m) = self.mail.as_deref_mut() {
            m.settle(&self.tcp.conns);
        }
        for (dst, port, d) in self.wap.poll(now, ms) {
            let e = Ends {
                src: GATEWAY,
                dst,
                src_port: wsp::PORT_CO,
                dst_port: port,
            };
            self.send_udp(&e, &d);
        }
    }

    /// Writes the counters' report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let open = self.tcp.conns.iter().filter(|c| c.state != tcp::State::Closed).count();
        writeln!(
            f,
            "ipnet: packets in={} (bad {}, unreachable {}) out-queued={} dropped={}  dns={} (no such name {})  tcp opened={} \
             open={} segments in={} out={} resets={} timeouts={}  http={} ping={}",
            self.n_in,
            self.n_bad,
            self.n_unreach,
            self.out.len(),
            self.n_drop,
            self.n_dns,
            self.n_nxdomain,
            self.tcp.n_open,
            open,
            self.tcp.n_in,
            self.tcp.n_out,
            self.tcp.n_rst,
            self.tcp.n_rto,
            self.n_http,
            self.n_ping
        )?;
        if let Some(st) = self.stream.as_deref() {
            let s = &st.session;
            writeln!(
                f,
                "ipnet: streaming sessions={} requests={}  session {:08X}: {} packets ({} octets) from frame {}, \
                 {} RTCP from the phone",
                st.sessions, st.requests, s.id, s.packets, s.octets, s.from, s.heard
            )?;
        }
        if let Some(m) = self.mail.as_deref() {
            writeln!(
                f,
                "ipnet: mail sessions={} in={} (held {}) fetched={} deleted={} sent={}",
                m.n_sessions,
                m.n_in,
                m.inbox.len(),
                m.n_fetched,
                m.n_deleted,
                m.n_sent
            )?;
        }
        Ok(())
    }
}

/// Octets as text for a trace line: printable ASCII as it is, anything else as `\xNN`.
pub struct Text<'a>(pub &'a [u8]);

impl core::fmt::Display for Text<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for &c in self.0 {
            if (0x20..0x7F).contains(&c) {
                core::fmt::Write::write_char(f, char::from(c))?;
            } else {
                write!(f, "\\x{c:02X}")?;
            }
        }
        Ok(())
    }
}
