// SPDX-License-Identifier: MPL-2.0

//! The service against the dialogue and message forms of 3.17's client \[C:run\].

use super::*;

const PHONE: [u8; 4] = [10, 64, 1, 5];
/// A millisecond in ticks.
const MS: u64 = 1000;

fn register(expires: u32) -> String {
    let body = "v=0\r\no=me 0 0 IN IP4 10.64.1.5\r\ns=logon\r\nc=IN IP4 10.64.1.5\r\nt=0 0\r\n\
                m=audio 49154 RTP/AVP 105\r\nm=control 49154 RTP/POC 104\r\n";
    alloc::format!(
        "REGISTER sip:operator SIP/2.0\r\nVia: SIP/2.0/UDP 10.64.1.5;branch=z9hG4bKdddccc\r\n\
         To: me <sip:me@operator>\r\nFrom: me <sip:me@operator>;tag=444433\r\nMax-Forwards: 70\r\n\
         Call-ID: 2222222222222222@10.64.1.5\r\nCSeq: 2 REGISTER\r\nContact: me <sip:me@10.64.1.5>\r\n\
         Expires: {expires}\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn invite(user: &str, call: &str) -> String {
    let body = "v=0\r\no=me 0 0 IN IP4 10.64.1.5\r\ns=group attachment\r\nc=IN IP4 10.64.1.5\r\nt=0 0\r\n\
                m=audio 49154 RTP/AVP 105\r\nm=control 49154 RTP/POC 104\r\n";
    alloc::format!(
        "INVITE sip:{user}@operator SIP/2.0\r\nVia: SIP/2.0/UDP 10.64.1.5;branch=z9hG4bK211111\r\n\
         To: sip:{user}@operator\r\nFrom: me <sip:me@operator>;tag=vvvvuu\r\nMax-Forwards: 70\r\n\
         Call-ID: {call}@10.64.1.5\r\nCSeq: 39 INVITE\r\nContact: me <sip:me@10.64.1.5>\r\n\
         Content-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn sip(s: &mut Service, now: u64, m: &str) -> Done {
    s.input(now, MS, PHONE, PORT_SIP, PORT_SIP, m.as_bytes())
}

fn registered() -> Service {
    let mut s = Service::default();
    let d = sip(&mut s, 0, &register(EXPIRES_S));
    assert_eq!(d.out.len(), 1);
    s
}

#[test]
fn a_registration_is_answered_with_the_services_description() {
    let mut s = Service::default();
    let d = sip(&mut s, 0, &register(EXPIRES_S));
    let r = sip::parse(&d.out[0].data).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(d.out[0].dst_port, PORT_SIP);
    assert_eq!(sip::sdp_port(r.body), Some(PORT_STP));
    assert_eq!(sip::sdp_name(r.body), "logon");
    assert!(r.body.contains("a=poc-rtpmode:STP"));
    assert_eq!(s.phone.as_ref().map(|p| p.media_port), Some(49154));
    assert_eq!(d.notes, ["PoC: me@operator registered from 10.64.1.5"]);
    // switched off: forgotten, answered without a description
    let d = sip(&mut s, 0, &register(0));
    assert!(s.phone.is_none());
    assert_eq!(sip::parse(&d.out[0].data).unwrap().body, "");
}

#[test]
fn the_registrations_subscription_is_notified() {
    let mut s = registered();
    let sub = "SUBSCRIBE sip:me@operator SIP/2.0\r\nVia: SIP/2.0/UDP 10.64.1.5;branch=z9hG4bKdccccc\r\n\
               To: me <sip:me@operator>\r\nFrom: me <sip:me@operator>;tag=iiiiii\r\nCall-ID: 9999@10.64.1.5\r\n\
               CSeq: 4 SUBSCRIBE\r\nContact: me <sip:me@10.64.1.5>\r\nExpires: 2147483647\r\n\
               Accept: application/reginfo+xml\r\nEvent: reg\r\nContent-Length: 0\r\n\r\n";
    let d = sip(&mut s, 0, sub);
    assert_eq!(d.out.len(), 2);
    assert_eq!(sip::parse(&d.out[0].data).unwrap().status, 200);
    let n = sip::parse(&d.out[1].data).unwrap();
    assert_eq!(n.method, "NOTIFY");
    assert_eq!(n.header("Event"), Some("reg"));
    assert_eq!(n.header("To"), Some("<sip:me@operator>;tag=iiiiii"));
    assert!(n.body.contains("state=\"active\""), "{}", n.body);
    // the phone's 200 for it gets no reply
    let d = sip(&mut s, 0, "SIP/2.0 200 OK\r\nCSeq: 1 NOTIFY\r\n\r\n");
    assert!(d.out.is_empty());
}

#[test]
fn a_group_joined_hears_the_talker_and_then_the_echo() {
    let mut s = registered();
    let d = sip(&mut s, 0, &invite("team&me", "1111"));
    let r = sip::parse(&d.out[0].data).unwrap();
    assert_eq!((r.status, sip::sdp_name(r.body)), (200, "group attachment"));
    assert!(r.header("Contact").is_some());
    assert_eq!(d.notes, ["PoC: joined the group sip:team&me@operator"]);
    // the talker: nothing before its delay, then a packet every ptime and three ends
    assert!(s.poll(TALKER_DELAY_MS * MS - 1, MS).out.is_empty());
    let mut sent = Vec::new();
    let mut t = TALKER_DELAY_MS * MS;
    while let Some(due) = s.next_due() {
        assert_eq!(due, t);
        let d = s.poll(due, MS);
        sent.extend(d.out);
        t += PTIME_MS * MS;
    }
    assert_eq!(sent.len(), TALKER_PACKETS + usize::from(END_COPIES));
    assert_eq!((sent[0].data[0], sent[0].data[1]), (VOICE_FIRST, 1));
    assert_eq!(sent[0].data.len(), 2 + 110);
    assert_eq!((sent[5].data[0], sent[5].data[1]), (VOICE, 6));
    assert_eq!(sent[TALKER_PACKETS].data, [END, TALKER_PACKETS as u8 + 1, END_CODE]);
    assert!(sent.iter().all(|o| o.dst_port == 49154 && o.src_port == PORT_STP));
    // the phone talks three packets: the echo plays them back a second after the end
    let now = 20_000 * MS;
    for k in 1u8..=3 {
        let mut p = alloc::vec![if k <= 2 { VOICE_FIRST } else { VOICE }, k];
        p.extend_from_slice(&[k; 110]);
        assert!(s.input(now, MS, PHONE, 49154, PORT_STP, &p).out.is_empty());
    }
    let d = s.input(now, MS, PHONE, 49154, PORT_STP, &[END, 4, END_CODE]);
    assert_eq!(
        d.notes,
        ["PoC: a burst from the phone in sip:team&me@operator: 3 packets"]
    );
    assert!(
        s.input(now, MS, PHONE, 49154, PORT_STP, &[END, 4, END_CODE])
            .notes
            .is_empty()
    );
    assert_eq!(s.next_due(), Some(now + ECHO_DELAY_MS * MS));
    let d = s.poll(now + ECHO_DELAY_MS * MS, MS);
    assert_eq!(d.out[0].data[2..], [1; 110]);
    assert_eq!(d.notes, ["PoC: the echo plays in sip:team&me@operator: 3 packets"]);
    assert_eq!(s.n_bursts, 1);
}

#[test]
fn a_peer_called_one_to_one_answers_as_itself() {
    let mut s = registered();
    sip(&mut s, 0, &invite("echo", "2222"));
    assert_eq!(s.sessions[0].peer, Peer::Echo);
    assert!(s.next_due().is_none(), "the echo waits for the phone");
    sip(&mut s, 0, &invite("talker", "3333"));
    assert_eq!(s.sessions[1].peer, Peer::Talker);
    assert!(s.next_due().is_some());
    let bye = "BYE sip:poc@10.64.0.1 SIP/2.0\r\nVia: SIP/2.0/UDP 10.64.1.5;branch=z9hG4bKb\r\n\
               From: me <sip:me@operator>;tag=vvvvuu\r\nTo: <sip:talker@operator>;tag=x\r\n\
               Call-ID: 3333@10.64.1.5\r\nCSeq: 40 BYE\r\nContent-Length: 0\r\n\r\n";
    let d = sip(&mut s, 0, bye);
    assert_eq!(sip::parse(&d.out[0].data).unwrap().status, 200);
    assert_eq!(s.sessions.len(), 1);
    assert!(s.next_due().is_none(), "the talker's burst went with its call");
}

#[test]
fn the_state_round_trips() {
    let mut s = registered();
    sip(&mut s, 0, &invite("team&me", "1111"));
    s.input(0, MS, PHONE, 49154, PORT_STP, &[VOICE_FIRST, 1, 9, 9, 9]);
    let a = ngfxe_emu_state::save(SECTION.name, &mut s).unwrap();
    let mut t = Service::default();
    ngfxe_emu_state::load(SECTION.name, &mut t, &a).unwrap();
    assert_eq!(s, t);
    assert_eq!(ngfxe_emu_state::save(SECTION.name, &mut t).unwrap(), a);
}

#[test]
fn the_talkers_programme_is_eight_frames_of_its_mode() {
    let p = programme();
    assert_eq!(p.len(), 110);
    // mode request 1, then the first entry: another frame follows, mode 1, good
    assert_eq!(p[0] >> 4, 1);
    assert_eq!((p[0] & 0x0F, p[1] >> 6), (0b1000, 0b11));
}

// --- two phones over the link -----------------------------------------------------------------------------------------

/// A service whose phone `user` registered.
fn registered_as(user: &str) -> Service {
    let mut s = Service::default();
    sip(
        &mut s,
        0,
        &register(EXPIRES_S).replace("sip:me@", &alloc::format!("sip:{user}@")),
    );
    assert_eq!(
        s.phone.as_ref().map(|p| p.user.clone()),
        Some(Vec::from(user.as_bytes()))
    );
    s
}

/// The far side's hello, as the host passes it in.
fn hello(user: &str) -> Vec<u8> {
    link::Frame::Hello {
        version: link::VERSION,
        user: user.as_bytes(),
    }
    .encode()
}

/// Passes `from`'s link frames to `to` at `now`; returns `to`'s notes.
fn deliver(from: &mut Service, to: &mut Service, now: u64) -> Vec<String> {
    let mut notes = Vec::new();
    for f in from.take_frames() {
        notes.extend(to.frame_in(now, MS, &f).notes);
    }
    notes
}

/// Two phones, `me` and `bob`, linked, both in `me`'s group `team`.
fn linked() -> (Service, Service) {
    let mut a = registered_as("me");
    let mut b = registered_as("bob");
    sip(&mut a, 0, &invite("team&me", "1111"));
    assert_eq!(a.frame_in(0, MS, &hello("bob")).notes, ["PoC: linked to bob's service"]);
    b.frame_in(0, MS, &hello("me"));
    assert_eq!(
        deliver(&mut a, &mut b, 0),
        ["PoC: me joined team&me@operator over the link"]
    );
    sip(&mut b, 0, &invite("team&me", "2222"));
    assert_eq!(
        deliver(&mut b, &mut a, 0),
        ["PoC: bob joined team&me@operator over the link"]
    );
    (a, b)
}

/// A voice packet from the phone: header `head`, sequence `k`, a payload of `k`s.
fn voice(head: u8, k: u8) -> Vec<u8> {
    let mut p = alloc::vec![head, k];
    p.extend_from_slice(&[k; 110]);
    p
}

/// The phone's burst of `n` packets and its end, into `s` from `now`.
fn burst(s: &mut Service, now: u64, n: u8) -> Vec<Out> {
    let mut out = Vec::new();
    for k in 1..=n {
        let p = voice(if k <= 5 { VOICE_FIRST } else { VOICE }, k);
        out.extend(
            s.input(now + u64::from(k) * PTIME_MS * MS, MS, PHONE, 49154, PORT_STP, &p)
                .out,
        );
    }
    let end = now + u64::from(n + 1) * PTIME_MS * MS;
    out.extend(s.input(end, MS, PHONE, 49154, PORT_STP, &[END, n + 1, END_CODE]).out);
    out
}

/// Everything `s` sends its phone from `now` until it has nothing due.
fn played(s: &mut Service, now: u64) -> Vec<Out> {
    let mut out = Vec::new();
    while let Some(due) = s.next_due() {
        out.extend(s.poll(due.max(now), MS).out);
    }
    out
}

#[test]
fn nothing_goes_on_the_link_before_the_far_sides_hello() {
    let mut s = registered();
    sip(&mut s, 0, &invite("team&me", "1111"));
    burst(&mut s, 20_000 * MS, 3);
    assert!(s.take_frames().is_empty());
    assert_eq!((s.n_frames_out, s.far_user.as_ref()), (0, None));
}

#[test]
fn a_hello_has_every_group_told_again() {
    let (mut a, _) = linked();
    a.frame_in(0, MS, &hello("bob"));
    assert!(a.far.is_empty(), "the far side tells its own again");
    let f = a.take_frames();
    assert_eq!(
        f,
        [link::Frame::Join {
            group: b"team&me@operator",
            user: b"me"
        }
        .encode()]
    );
    // a hello of another version is not read
    let mut h = hello("bob");
    h[1] = 2;
    assert_eq!(a.frame_in(0, MS, &h).lines.len(), 1);
}

#[test]
fn two_phones_in_one_group_hear_each_other_and_the_test_peers_keep_quiet() {
    let (mut a, mut b) = linked();
    // the talker's bursts, queued as each phone joined, are not played: a far user is in the group
    assert!(played(&mut a, 0).is_empty());
    assert!(played(&mut b, 0).is_empty());
    // me talks: no echo on its side, the burst goes on the link
    let now = 20_000 * MS;
    assert!(burst(&mut a, now, 7).is_empty());
    assert!(a.next_due().is_none(), "no echo");
    let frames = a.take_frames();
    let kinds: Vec<u8> = frames.iter().map(|f| f[0]).collect();
    assert_eq!(kinds, b"SVVVVVVVE");
    assert_eq!(
        link::Frame::decode(&frames[0]),
        Some(link::Frame::Start {
            to: b"team&me@operator",
            talker: b"me"
        })
    );
    // bob hears it after the far delay, in the client's burst form
    let mut notes = Vec::new();
    for (k, f) in frames.iter().enumerate() {
        notes.extend(b.frame_in(now + (k as u64 + 1) * PTIME_MS * MS, MS, f).notes);
    }
    assert_eq!(notes, ["PoC: me talks in team&me@operator over the link"]);
    assert_eq!(b.next_due(), Some(now + PTIME_MS * MS + FAR_DELAY_MS * MS));
    let out = played(&mut b, now);
    assert_eq!(out.len(), 7 + usize::from(END_COPIES));
    for (k, o) in out[..7].iter().enumerate() {
        let k = k as u8 + 1;
        assert_eq!(o.data[..2], [if k <= 5 { VOICE_FIRST } else { VOICE }, k]);
        assert_eq!(o.data[2..], [k; 110]);
        assert_eq!((o.src_port, o.dst_port), (PORT_STP, 49154));
    }
    assert_eq!(out[7].data, [END, 8, END_CODE]);
    assert!(b.plays.is_empty());
}

#[test]
fn the_floor_is_busy_while_a_far_user_talks() {
    let (mut a, mut b) = linked();
    played(&mut a, 0);
    played(&mut b, 0);
    let now = 20_000 * MS;
    // me's burst starts on bob's side, without its end
    a.input(now, MS, PHONE, 49154, PORT_STP, &voice(VOICE_FIRST, 1));
    deliver(&mut a, &mut b, now);
    // bob presses the key: the floor is busy, its voice goes nowhere
    let d = b.input(now, MS, PHONE, 49154, PORT_STP, &[REQUEST, 0, TALK_CODE]);
    assert_eq!(d.out.len(), 1);
    assert_eq!(
        (d.out[0].data.as_slice(), d.out[0].dst_port),
        (&[REQUEST, 0, FLOOR_BUSY][..], 49154)
    );
    assert_eq!(
        d.notes,
        ["PoC: the floor is busy in sip:team&me@operator: the phone waits"]
    );
    // asked again while waiting (`48`): busy again, noted once
    let d = b.input(now, MS, PHONE, 49154, PORT_STP, &[REQUEST | HEARTBEAT, 0, TALK_CODE]);
    assert_eq!((d.out[0].data[2], d.notes.len()), (FLOOR_BUSY, 0));
    b.input(now, MS, PHONE, 49154, PORT_STP, &voice(0x4A, 1));
    assert!(b.heard.is_empty() && b.take_frames().is_empty());
    // me's burst ends and plays out: the floor is free, so bob's request goes unanswered
    a.input(now, MS, PHONE, 49154, PORT_STP, &[END, 2, END_CODE]);
    deliver(&mut a, &mut b, now);
    played(&mut b, now);
    assert!(!b.denied);
    assert!(
        b.input(now, MS, PHONE, 49154, PORT_STP, &[REQUEST, 0, TALK_CODE])
            .out
            .is_empty()
    );
    assert_eq!(b.n_denied, 2);
}

#[test]
fn a_far_burst_that_stops_coming_ends_and_one_over_the_phone_is_not_played() {
    let (mut a, mut b) = linked();
    played(&mut a, 0);
    played(&mut b, 0);
    let now = 20_000 * MS;
    let s = link::Frame::Start {
        to: b"team&me@operator",
        talker: b"me",
    }
    .encode();
    let v = link::Frame::Voice {
        seq: 1,
        payload: &[1; 110],
    }
    .encode();
    b.frame_in(now, MS, &s);
    b.frame_in(now, MS, &v);
    let mut lines = Vec::new();
    let mut out = Vec::new();
    while let Some(due) = b.next_due() {
        let d = b.poll(due, MS);
        out.extend(d.out);
        lines.extend(d.lines);
    }
    assert_eq!(out.len(), 1 + usize::from(END_COPIES));
    assert_eq!(lines, ["PoC  a far burst ended: its packets stopped coming"]);
    // bob talks; me's burst arriving meanwhile is not played
    b.input(now, MS, PHONE, 49154, PORT_STP, &voice(VOICE_FIRST, 1));
    assert_eq!(
        b.frame_in(now, MS, &s).notes,
        ["PoC: a burst from me in team&me@operator came while the phone talked: not played"]
    );
    assert!(b.plays.is_empty());
    // a burst in a group bob is not in
    let other = link::Frame::Start {
        to: b"other&me@operator",
        talker: b"me",
    }
    .encode();
    assert_eq!(b.frame_in(now, MS, &other).lines.len(), 1);
}

#[test]
fn leaving_is_told_and_the_linked_state_round_trips() {
    let (mut a, mut b) = linked();
    let bye = "BYE sip:poc@10.64.0.1 SIP/2.0\r\nVia: SIP/2.0/UDP 10.64.1.5;branch=z9hG4bKb\r\n\
               From: bob <sip:bob@operator>;tag=vvvvuu\r\nTo: <sip:team&me@operator>;tag=x\r\n\
               Call-ID: 2222@10.64.1.5\r\nCSeq: 40 BYE\r\nContent-Length: 0\r\n\r\n";
    // the link's state mid-burst, saved and loaded
    a.input(0, MS, PHONE, 49154, PORT_STP, &voice(VOICE_FIRST, 1));
    let x = ngfxe_emu_state::save(SECTION.name, &mut a).unwrap();
    let mut t = Service::default();
    ngfxe_emu_state::load(SECTION.name, &mut t, &x).unwrap();
    assert_eq!(a, t);
    assert!(t.relaying && t.far_user.is_some() && t.far.len() == 1 && t.link_out.len() == 2);
    sip(&mut b, 0, bye);
    assert_eq!(
        deliver(&mut b, &mut a, 0),
        ["PoC: bob left team&me@operator over the link"]
    );
    assert!(a.far.is_empty());
    // switched off: every group left
    sip(&mut a, 0, &register(0));
    assert_eq!(
        a.take_frames().last().cloned(),
        Some(
            link::Frame::Leave {
                group: b"team&me@operator",
                user: b"me"
            }
            .encode()
        )
    );
}
