// SPDX-License-Identifier: MPL-2.0

//! The link and network codecs: FBUS as the phone and as the PC receive it, and the GSM decoders (identities, BCD and
//! GSM 7-bit text, SMS addresses and SUBMIT, CSN.1, LLC, RLC/MAC, LAPDm); and the parser families that read bytes the
//! emulator does not control: the operator's gateway's content rules (live internet content under
//! `--net internet=host`), the operator's IP network (the handset's packets, its saved sections), the PC's readers (a
//! TCP socket under `ngfxe-pc-tcp`), what connects to a PC tool's port, a WebSocket client's frames (the hosted
//! gateway's relay, `ngfxe bridge`).

use ngfxe_emu_script::fbus::pc::ScriptedPc;
use ngfxe_gsm::csn1::CsnReader;
use ngfxe_gsm::lapdm::{L3_MAX, Lapdm};
use ngfxe_gsm::rlcmac::{self, BLOCK_BYTES};
use ngfxe_gsm::sms;
use ngfxe_gsm::{ie, llc};
use ngfxe_phonet::fbus::{self, Dialect, FbusEvent, FbusRx};

use crate::{pick, take_u64, text};

/// FBUS (`ngfxe_phonet`, the shared codec): its receiver, under the phone's device id, fed the whole stream event by event
/// — a good frame's block read and its ack encoded (the receiver's contract: the block is the frame just completed's),
/// the message so far read — the scripted PC end (`ngfxe_emu_script::fbus::pc`) fed it too, both dialects, and the frame
/// checksums. (The tools' sessions over the same codec are `pc_link`'s.)
pub fn fbus(data: &[u8]) {
    let (sel, rest) = pick(data);
    let mut rx = FbusRx::new(0x1E, 0x00, usize::from(sel) * 16 + 64);
    let mut at = rest;
    let mut ack = [0u8; fbus::MAX_FRAME];
    for _ in 0..rest.len() + 1 {
        if at.is_empty() {
            break;
        }
        let (used, ev) = rx.bytes(at);
        if matches!(ev, FbusEvent::Ack | FbusEvent::Fragment | FbusEvent::Message) {
            let _ = rx.block().len();
            let _ = rx.encode_ack_for(&mut ack);
        }
        let _ = rx.msg().len();
        let used = (used as usize).clamp(1, at.len());
        at = &at[used..];
    }
    let dialect = if sel & 1 == 0 { Dialect::Gnokii } else { Dialect::Gammu };
    let mut pc = ScriptedPc::new(0x0C, dialect);
    pc.from_phone(rest, &mut |_| {});
    let _ = fbus::checksum_ok(rest);
    let _ = fbus::checksum_ok_accum(rest);
    let _ = fbus::checksum(rest);
}

/// The GSM decoders (`ngfxe_gsm`), one per selector. `gsm7_unpack` is called within its documented contract (`inp`
/// holds the octets of `septets` septets).
pub fn gsm(data: &[u8]) {
    let (sel, rest) = pick(data);
    match sel % 9 {
        0 => {
            let mut digits = [0u8; 24];
            let mut tmsi = 0u32;
            let _ = ie::mi_decode(rest, Some(&mut digits), Some(&mut tmsi));
            let _ = ie::mi_decode(rest, None, None);
        }
        1 => {
            let mut digits = [0u8; 48];
            let _ = ie::bcd_decode(rest, &mut digits);
        }
        2 => {
            let septets = u32::try_from(rest.len() * 8 / 7).unwrap_or(0);
            let mut out = [0u8; 256];
            let _ = ie::gsm7_unpack(rest, 0, septets.min(u32::from(sel)), &mut out);
        }
        3 => {
            let mut num = [0u8; 48];
            let _ = sms::addr_decode(rest, sel & 0x10 != 0, &mut num);
        }
        4 => {
            let _ = sms::submit_decode(rest);
        }
        5 => {
            let _ = llc::parse_ui(rest);
        }
        6 => {
            let mut block = [0u8; BLOCK_BYTES];
            let n = rest.len().min(BLOCK_BYTES);
            block[..n].copy_from_slice(&rest[..n]);
            let _ = rlcmac::parse_ul_data(&block);
            let _ = rlcmac::parse_pdan(&block);
            let _ = rlcmac::ul_ctl_type(&block);
        }
        7 => {
            let mut l = Lapdm::new(0, 20);
            let mut l3 = [0u8; L3_MAX];
            for frame in rest.chunks(23).take(64) {
                let _ = l.rx(frame, &mut l3);
            }
        }
        _ => {
            let mut r = CsnReader::new(rest);
            for i in 0..rest.len() * 2 {
                let _ = r.get(1 + (i as u32 % 12));
                let _ = r.getH();
            }
        }
    }
}

// ---- what the emulator does not control: the internet's content, the handset's packets, the PC's wire ----------

/// The content types [`gateway`] hands the content rules (a selector's bits pick one): what sites answer with.
const CONTENT_TYPES: [&str; 10] = [
    "text/html; charset=utf-8",
    "application/xhtml+xml",
    "application/vnd.wap.xhtml+xml; charset=iso-8859-1",
    "text/vnd.wap.wml",
    "text/plain; charset=windows-1251",
    "image/gif",
    "image/png",
    "image/jpeg",
    "image/vnd.wap.wbmp",
    "application/octet-stream",
];

/// The phones' browsers a profile is made from: an XHTML browser, a WAP 1.x one over WSP, a WML one.
const PROFILES: [(bool, &str); 3] = [
    (
        false,
        "application/vnd.wap.xhtml+xml, image/gif, image/jpeg, text/vnd.wap.wml",
    ),
    (true, "application/vnd.wap.wmlc, image/gif, image/vnd.wap.wbmp"),
    (false, "text/vnd.wap.wml"),
];

/// The sites [`gateway`]'s cookie jar is set from and asked for.
const SITES: [&str; 4] = [
    "https://ex.org/a/b?c=d",
    "http://ex.org/",
    "http://sub.ex.org/x/",
    "https://other.example/",
];

/// The operator's gateway's content rules (`ngfxe_transcode`), which read live internet content under
/// `--net internet=host`, by selector: a page or a picture as a site answers it through `for_phone` for each browser,
/// on two pages, and through `as_served` (the content as served, a deck compiled for the WSP browser), gzipped when the
/// selector's top bit says (0; the content type by its bits 2–5); the pictures' sniffing, decoders and fitting (1); the
/// gateway's cookie jar (`ngfxe_ipnet::cookie`), each NUL-separated line a `Set-Cookie` of a site and every site's
/// `Cookie` asked (2); URLs, the form encoding, the pages' numbering, charsets and entities over two NUL-separated
/// strings (3). A page always comes back with a status the phone takes (at least 200).
pub fn gateway(data: &[u8]) {
    use ngfxe_ipnet::cookie::Jar;
    use ngfxe_transcode::{Profile, Upstream, as_served, charset, entity, for_phone, image, url};
    let (sel, rest) = pick(data);
    match sel & 3 {
        0 => {
            let content_type = CONTENT_TYPES[usize::from(sel >> 2) % CONTENT_TYPES.len()];
            let encoding = if sel & 0x80 != 0 { "gzip" } else { "" };
            for (wsp, accept) in PROFILES {
                let p = Profile::of(wsp, accept);
                for page in [0u16, 1] {
                    let up = Upstream {
                        url: SITES[0],
                        status: 200,
                        content_type,
                        encoding,
                        location: "",
                        body: rest,
                    };
                    let a = for_phone(&up, page, &p);
                    assert!(a.status >= 200, "a page answered {}", a.status);
                    let a = as_served(&up, &p);
                    assert!(a.status >= 200, "a page as served answered {}", a.status);
                }
            }
        }
        1 => {
            let _ = image::sniff(rest);
            let _ = image::decode(rest);
            for (wsp, accept) in PROFILES {
                let _ = image::adapt(rest, &Profile::of(wsp, accept).pictures);
            }
        }
        2 => {
            let t = text(rest);
            let mut jar = Jar::default();
            for (i, line) in t.split('\0').take(64).enumerate() {
                jar.set(SITES[i % SITES.len()], line);
            }
            for to in SITES {
                let _ = jar.header(to);
            }
        }
        _ => {
            let (a, b) = crate::split_nul(rest);
            let (base, rel) = (text(a), text(b));
            let _ = url::parse(&base).map(|p| p.host());
            let _ = url::resolve(&base, &rel);
            let _ = url::for_phone(&rel);
            let _ = url::encode_unsafe(&rel);
            let mut form = String::new();
            url::form_encode(&mut form, &rel);
            let _ = url::form_decode(&rel);
            let _ = url::form_pairs(&rel);
            let (u, n) = url::take_page(&base);
            let _ = url::with_page(&u, n.wrapping_add(1));
            let _ = charset::of_content_type(&base);
            let _ = charset::of_meta(b);
            for label in [
                None,
                Some("utf-8"),
                Some("windows-1251"),
                Some("iso-8859-1"),
                Some("x-unknown"),
            ] {
                let _ = charset::decode(b, label);
            }
            let _ = charset::fold(&rel);
            let _ = charset::utf8_xml(&rel);
            let _ = entity::decode(&rel, sel & 4 != 0);
        }
    }
}

/// The machine's clock (26 MHz) and a millisecond of it, as the operator's network counts time.
const HZ: u64 = 26_000_000;
const MS: u64 = HZ / 1000;

/// The handset's address on the operator's network.
const PHONE: [u8; 4] = [10, 64, 1, 5];

/// The network's ports a datagram or a segment goes to (a chunk's byte picks one): DNS, the site, the proxy, WSP
/// connectionless and connection-oriented, and a port nobody serves.
const PORTS: [u16; 6] = [53, 80, 8080, 9200, 9201, 4000];

/// The mail service's ports, where the operator has one: to send, and to fetch by POP3 and by IMAP4.
const MAIL_PORTS: [u16; 3] = [
    ngfxe_ipnet::mail::PORT_SMTP,
    ngfxe_ipnet::mail::PORT_POP3,
    ngfxe_ipnet::mail::PORT_IMAP,
];

/// The operator's IP network (`ngfxe_ipnet`) driven by `data` as [`ipnet`] says; the network as it is after.
#[must_use]
pub(crate) fn ipnet_driven(data: &[u8]) -> ngfxe_ipnet::Network {
    use ngfxe_ipnet::inet::{Answer, Ask, Outcome};
    use ngfxe_ipnet::wire::{self, Ends, SegHead, flag};
    use ngfxe_ipnet::{GATEWAY, Network, Services};
    let (sel, mut at) = pick(data);
    let mut n = Network::new(
        HZ,
        b"Fuzz Net",
        Services {
            internet: sel & 0x08 != 0,
            content: if sel & 0x10 != 0 {
                ngfxe_emu_core::net_options::Content::Served
            } else {
                ngfxe_emu_core::net_options::Content::Adapted
            },
            mail: sel & 0x20 != 0,
            ..Services::default()
        },
    );
    // a mail waits in the phone's mailbox, a picture attached
    if let Some(m) = n.mail_mut() {
        m.deliver(&crate::seeds::a_mail()).expect("a mail waits");
    }
    let mode = sel % 8;
    let (mut now, mut id) = (0u64, 1u16);
    // the scripted handset's TCP: its next sequence number and what it acknowledges
    let (mut seq, mut ack) = (1000u32, 0u32);
    while !at.is_empty() {
        let (len, r) = take_u64(at, 1);
        let len = usize::try_from(len).unwrap_or(0).min(r.len());
        let (chunk, r) = r.split_at(len);
        at = r;
        let ports: &[u16] = if sel & 0x20 != 0 { &MAIL_PORTS } else { &PORTS };
        let port = |k: Option<&u8>| ports[usize::from(k.copied().unwrap_or(0)) % ports.len()];
        let packet = match mode {
            1 | 2 => {
                let e = Ends {
                    src: PHONE,
                    dst: GATEWAY,
                    src_port: 1026,
                    dst_port: port(chunk.first()),
                };
                wire::udp_packet(&e, id, chunk.get(1..).unwrap_or(&[]))
            }
            3..=5 => {
                let flags = chunk.first().map_or(flag::ACK, |f| f & 0x3F);
                let e = Ends {
                    src: PHONE,
                    dst: GATEWAY,
                    src_port: 1026,
                    dst_port: port(chunk.get(1)),
                };
                let body = chunk.get(2..).unwrap_or(&[]);
                let h = SegHead {
                    seq,
                    ack,
                    flags,
                    window: 8192,
                    mss: (flags & flag::SYN != 0).then_some(1460),
                };
                let used = u32::try_from(body.len()).unwrap_or(0)
                    + u32::from(flags & flag::SYN != 0)
                    + u32::from(flags & flag::FIN != 0);
                seq = seq.wrapping_add(used);
                wire::tcp_packet(&e, id, h, body)
            }
            _ => chunk.to_vec(),
        };
        id = id.wrapping_add(1);
        n.input(now, &packet);
        // the internet's answers: a page of the input's own bytes, a name that exists
        for r in n.take_requests() {
            let outcome = match r.ask {
                Ask::Fetch { url, .. } => Outcome::Page {
                    status: 200,
                    url,
                    content_type: CONTENT_TYPES[usize::from(id) % CONTENT_TYPES.len()].as_bytes().to_vec(),
                    body: chunk.to_vec(),
                    set_cookies: vec![b"s=1; Path=/".to_vec()],
                },
                Ask::Resolve { .. } => Outcome::Resolved,
                Ask::Lookup { .. } => Outcome::Address { addr: [1, 2, 3, 4] },
            };
            let _ = n.internet_answer(now, &Answer { id: r.id, outcome });
        }
        now += 50 * MS;
        if n.next_due().is_some_and(|d| d <= now) {
            n.poll(now);
        }
        // what the network sends the handset: its TCP's numbers acknowledged
        while let Some(p) = n.pop() {
            if let Ok(ip) = wire::parse_ipv4(&p)
                && let Some(t) = wire::parse_tcp(&ip)
            {
                let len = u32::try_from(t.data.len()).unwrap_or(0)
                    + u32::from(t.flags & flag::SYN != 0)
                    + u32::from(t.flags & flag::FIN != 0);
                ack = t.seq.wrapping_add(len);
            }
        }
    }
    // the timers run out
    for _ in 0..16 {
        let Some(d) = n.next_due() else { break };
        now = now.max(d);
        n.poll(now);
        while n.pop().is_some() {}
    }
    n
}

/// The operator's IP network (`ngfxe_ipnet`), which reads the handset's packets and restores `net.ip` and `net.inet`,
/// by selector (its low three bits): the input's packets as they come, each a byte's length of the input (0); each
/// carried in a UDP datagram to a port the chunk's first byte picks (1, 2: DNS, WSP); each a segment of a scripted
/// handset's TCP — its first byte the flags, its second the port, the rest the data, the handshake's numbers kept (3–5:
/// HTTP to the site and the proxy); the head, header, DNS and packet parsers alone (6); a saved `net.ip` section and a
/// saved `net.inet` one loaded and the network run on (7). Bit 3 turns the internet port on: what the network asks the
/// host is answered with a page of the input's own bytes; bit 4 has the gateway hand it over as served, not adapted;
/// bit 5 has the operator run its mail service, the ports its own. After every packet the answers are drained and the
/// timers run; the network's report is written; what it holds saves, loads and saves the same.
pub fn ipnet(data: &[u8]) {
    use ngfxe_ipnet::{Network, Services, http, wsph};
    use ngfxe_tcpip::{dns, wire};
    let (sel, rest) = pick(data);
    match sel % 8 {
        6 => {
            let _ = http::parse_request(rest);
            let _ = http::head_end(rest);
            let _ = http::headers(rest);
            let _ = wsph::read(rest);
            let _ = wsph::read_caps(rest);
            let mut k = 0;
            while k < rest.len() && ngfxe_media::wsp::uintvar(rest, &mut k).is_some() {}
            let mut name = [0u8; 256];
            let _ = dns::parse_query(rest, &mut name);
            if let Ok(ip) = wire::parse_ipv4(rest) {
                let _ = wire::parse_udp(&ip);
                let _ = wire::parse_tcp(&ip);
                let _ = wire::icmp_echo_reply(&ip, 1);
            }
        }
        7 => {
            let mut n = Network::new(HZ, b"Fuzz Net", Services::default());
            let (a, b) = crate::split_nul(rest);
            let ip = ngfxe_emu_state::load("net.ip", &mut n, a).is_ok();
            let inet = ngfxe_emu_state::load("net.inet", &mut n.inet, b).is_ok();
            if ip || inet {
                for k in 0..8 {
                    let now = n.next_due().unwrap_or(k * 100 * MS);
                    n.poll(now);
                    while n.pop().is_some() {}
                }
                let mut report = String::new();
                let _ = n.report(&mut report);
            }
        }
        _ => {
            let mut n = ipnet_driven(data);
            let mut report = String::new();
            let _ = n.report(&mut report);
            let saved = ngfxe_emu_state::save("net.ip", &mut n).expect("a network saves");
            let mut twin = Network::new(HZ, b"Fuzz Net", Services::default());
            ngfxe_emu_state::load("net.ip", &mut twin, &saved).expect("what a network saved loads");
            let again = ngfxe_emu_state::save("net.ip", &mut twin).expect("a network saves");
            assert_eq!(saved, again, "a loaded network saves what it was loaded from");
        }
    }
}

/// The operator's Sync service (`ngfxe_syncml`, `ngfxe_ipnet::sync`): the input's messages, each after its length in two
/// octets, posted one after another to a service with a contact and an appointment. Every answer is a message itself,
/// no longer than the phone takes by much, and what the service holds after them saves, loads and saves the same.
pub fn syncml(data: &[u8]) {
    use ngfxe_ipnet::sync::{SECTION, Sync};
    let mut s = Sync::default();
    for (kind, entry) in crate::seeds::SYNC_ENTRIES {
        s.service.put(&[(kind, entry)]).expect("room for an entry");
    }
    let mut rest = data;
    while let Some((n, more)) = rest.split_first_chunk::<2>() {
        let (m, more) = more.split_at(usize::from(u16::from_be_bytes(*n)).min(more.len()));
        if let Ok(a) = s.service.answer(m) {
            assert!(ngfxe_syncml::message::read(&a).is_some(), "an answer is a message");
        }
        let _ = s.service.take_told();
        rest = more;
    }
    let saved = ngfxe_emu_state::save(SECTION.name, &mut s).expect("the service saves");
    let mut twin = Sync::default();
    ngfxe_emu_state::load(SECTION.name, &mut twin, &saved).expect("what the service saved loads");
    let again = ngfxe_emu_state::save(SECTION.name, &mut twin).expect("the service saves");
    assert_eq!(saved, again, "a loaded service saves what it was loaded from");
}

/// The PC's readers (`ngfxe_pc`), what arrives on a TCP socket under `ngfxe-pc-tcp` or from the phone in process, by
/// selector: the FBUS scan and a link's frames, acknowledgements and messages (gnokii's dialect 0, Gammu's 1), every
/// message's payload and the input itself through the answer decoders; the IrDA layers' readers — SIR unwrapped, each
/// frame's name and QoS, IrOBEX's stream and headers (2); a listening PC's receive flow (3) and a PC finding the
/// phone and opening OBEX with it (4) over SIR frames of the input's own bytes, each a byte's length of it, on the
/// guest clock until the flow ends; a Symbian phone's login (`ngfxe_pc::mrouter`), from PPP frames whose protocol's
/// number and body are the input's, each a byte's length of it (5), and from the input as the line's bytes (6).
pub fn pc_link(data: &[u8]) {
    use core::time::Duration;
    use ngfxe_pc::Io;
    use ngfxe_pc::fbus::Link;
    use ngfxe_pc::fbus::decode;
    use ngfxe_pc::fbus::frame::Scan;
    use ngfxe_pc::io::Task;
    use ngfxe_pc::irda::{self, Options, Peer, lap, sir};
    use ngfxe_pc::mrouter::Router;
    use ngfxe_pc::obex;
    use ngfxe_pc::ppp::frame::{self as ppp, Unwrap};
    let (sel, rest) = pick(data);
    let decoders = |payload: &[u8]| {
        let _ = decode::parse_sms(payload);
        let _ = decode::parse_phonebook(payload);
        let _ = decode::common_message(payload);
        let _ = decode::version_lines(payload);
        let _ = decode::decode_ucs2(payload);
        let _ = decode::gsm_number(payload);
        let _ = decode::unpack_gsm7(payload, payload.len() * 8 / 7);
    };
    match sel % 7 {
        0 | 1 => {
            let mut scan = Scan::default();
            scan.push(rest);
            while let Some(f) = scan.next_frame() {
                decoders(&f.block);
            }
            let io = Io::new(Duration::ZERO);
            let dialect = if sel % 7 == 0 { Dialect::Gnokii } else { Dialect::Gammu };
            let mut link = Link::new(io.clone(), dialect);
            for (k, chunk) in rest.chunks(37).enumerate() {
                io.input(Duration::from_millis(k as u64), chunk);
                link.take();
                let _ = io.output();
            }
            for m in &link.messages {
                let _ = m.msgid();
                decoders(&m.payload);
            }
            decoders(rest);
        }
        2 => {
            let mut un = sir::SirUnwrap::new();
            for f in un.feed(rest) {
                let _ = lap::name_of(f[0], f[1]);
                let _ = lap::qos_decode(&f[2..]);
            }
            let _ = lap::qos_decode(rest);
            let mut stream = obex::ObexStream::new();
            for p in stream.feed(rest) {
                let _ = obex::headers(p.get(3..).unwrap_or(&[]));
            }
            let _ = obex::headers(rest);
        }
        k @ (5 | 6) => {
            let mut t = Duration::ZERO;
            let mut router = Router::new(1, t);
            let mut heard = Unwrap::default();
            let mut at = rest;
            while !at.is_empty() {
                let (len, r) = take_u64(at, 1);
                let len = usize::try_from(len).unwrap_or(0).min(r.len());
                let (piece, r) = r.split_at(len);
                at = r;
                let mut line = Vec::new();
                match piece.split_first_chunk::<2>() {
                    Some((protocol, body)) if k == 5 => {
                        ppp::wrap(&mut line, u16::from_be_bytes(*protocol), body, ppp::Style::PLAIN);
                    }
                    _ => line.extend_from_slice(piece),
                }
                t += Duration::from_millis(20);
                router.input(t, &line);
                // what goes out is whole frames
                let out = router.output();
                assert_eq!(out.last(), out.first(), "a frame begins and ends with a flag");
                let _ = heard.feed(&out);
                let _ = router.notes();
            }
            // what is owed goes out, again and again, and comes to an end
            let mut turns = 0;
            while let Some(due) = router.next_due() {
                t = due.max(t);
                router.input(t, &[]);
                let _ = heard.feed(&router.output());
                turns += 1;
                assert!(turns < 1_000, "a line that went quiet is given up");
            }
            assert_eq!(heard.bad, 0, "this end's own frames are good");
        }
        k => {
            let io = Io::new(Duration::ZERO);
            let peer = Peer::new(
                io.clone(),
                Options {
                    seed: 1,
                    log: None,
                    raw: false,
                },
            );
            let receive = k == 3;
            let mut task = Task::new(async move {
                let mut p = peer;
                if receive {
                    let mut keep = |_: &str, b: &[u8]| Ok::<String, String>(format!("{} bytes", b.len()));
                    irda::receive(&mut p, Duration::from_secs(5), &mut keep).await.is_ok()
                } else {
                    irda::connect_obex(&mut p, Duration::from_secs(5)).await.is_ok()
                }
            });
            let mut t = Duration::ZERO;
            let _ = task.poll(&io);
            let mut at = rest;
            while !at.is_empty() && task.running() {
                let (len, r) = take_u64(at, 1);
                let len = usize::try_from(len).unwrap_or(0).min(r.len());
                let (frame, r) = r.split_at(len);
                at = r;
                t += Duration::from_millis(20);
                io.input(t, &sir::sir_wrap(frame, 0));
                let _ = task.poll(&io);
                let _ = io.output();
            }
            // the flow's own timeouts end it
            for _ in 0..4_000 {
                if !task.running() {
                    break;
                }
                t = io.deadline().map_or(t + Duration::from_millis(50), |d| d.max(t));
                io.tick(t);
                let _ = task.poll(&io);
                let _ = io.output();
            }
        }
    }
}

/// The guard on a PC tool's port (`ngfxe_hostlink::guard`), given the bytes whole and in pieces whose sizes the selector
/// picks: a connection that is refused has given the phone nothing, and one that passes has given it every byte, in order.
pub fn link_guard(data: &[u8]) {
    use ngfxe_hostlink::guard::{Guard, Taken};
    let (sel, rest) = pick(data);
    for size in [rest.len().max(1), usize::from(sel % 16) + 1] {
        let mut guard = Guard::default();
        let mut passed = Vec::new();
        let mut refused = false;
        for piece in rest.chunks(size) {
            match guard.take(piece) {
                Taken::Held => assert!(passed.is_empty(), "a byte held after others passed"),
                Taken::Pass(b) => passed.extend(b),
                Taken::Refused => {
                    refused = true;
                    break;
                }
            }
        }
        if refused {
            assert!(passed.is_empty(), "a refused connection reached the phone");
        } else {
            assert!(passed.is_empty() || passed == rest, "a tool's bytes changed on the way");
        }
    }
}

/// A WebSocket client's frames (`ngfxe_ws`), which the hosted gateway's relay and `ngfxe bridge` read off the network,
/// under a bound the selector's low bit picks (125 octets or [`ngfxe_ws::MESSAGE_MAX`]): the core over the buffer, frame
/// by frame, joined into messages (a frame that reads, written again as a client writes it, reads back to its opcode
/// and payload); the blocking reader over the same bytes, its answers written; a server's frames read as a client reads
/// them; the handshake's key.
pub fn ws(data: &[u8]) {
    let (sel, rest) = pick(data);
    let max = if sel & 1 == 0 { 125 } else { ngfxe_ws::MESSAGE_MAX };
    let mut joined = ngfxe_ws::Reassembler::new(max);
    let mut at = rest;
    while let Ok(Some((h, payload))) = ngfxe_ws::parse_frame(at, max) {
        let again = ngfxe_ws::client_frame(h.opcode, &payload, h.mask);
        assert!(
            matches!(ngfxe_ws::parse_frame(&again, max), Ok(Some((b, p))) if b.opcode == h.opcode && p == payload),
            "a frame that read, written again, did not read back to itself"
        );
        at = at.get(h.header_len + h.len..).unwrap_or_default();
        if joined.push(h.fin, h.opcode, payload).is_err() {
            break;
        }
    }
    let mut r = std::io::Cursor::new(rest);
    let mut w = Vec::new();
    while let Ok(ngfxe_ws::Message::Data(..)) = ngfxe_ws::recv(&mut r, &mut w) {}
    let mut r = std::io::Cursor::new(rest);
    while ngfxe_ws::read_frame(&mut r, max).is_ok() {}
    let _ = ngfxe_ws::accept_key(&text(rest));
}
