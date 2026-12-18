// SPDX-License-Identifier: MPL-2.0

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::tcp::{Conn, State};

/// Ticks a millisecond at 26 MHz.
const MS: u64 = 26_000;
/// The phone's address and its connection's port.
const PHONE: [u8; 4] = [10, 64, 1, 5];

/// A server whose clip is two parts of 25 and 30 frames in `mode`, the first given (each frame's octets its index).
fn server(mode: Mode) -> Stream {
    let mut s = Stream {
        clip: Clip::new(mode, &[25, 30]),
        ..Stream::default()
    };
    let octets = mode.octets();
    let frames: Vec<u8> = (0..25u8).flat_map(|i| vec![i; octets]).collect();
    s.clip.give(0, Arc::from(frames));
    s
}

/// An open connection from the phone holding `requests`.
fn conn(requests: &str) -> Conn {
    Conn {
        state: State::Established,
        lport: PORT,
        remote: PHONE,
        rport: 1026,
        recv: requests.as_bytes().to_vec(),
        ..Conn::default()
    }
}

/// The answers queued on `c`, as text.
fn sent(c: &Conn) -> String {
    String::from_utf8_lossy(&c.send).into_owned()
}

/// A request with `CSeq` `n` and `headers`.
fn req(method: &str, uri: &str, n: u32, headers: &[&str]) -> String {
    let mut r = format!("{method} {uri} RTSP/1.0\r\nCSeq: {n}\r\n");
    for h in headers {
        r.push_str(h);
        r.push_str("\r\n");
    }
    r.push_str("\r\n");
    r
}

/// The phone's DESCRIBE, SETUP and PLAY as 05.50 sends them, answered at tick `at`; the session's number.
fn play(s: &mut Stream, at: u64) -> u32 {
    let mut c = conn(&req("DESCRIBE", "rtsp://operator", 1, &["Accept: application/sdp"]));
    s.serve(&mut c, at, MS);
    let transport = "Transport: RTP/AVP/UDP;unicast;client_port=1024-1025";
    c.recv = req("SETUP", "rtsp://operator/trackID=1", 2, &[transport]).into_bytes();
    s.serve(&mut c, at, MS);
    let id = s.session.id;
    let session = format!("Session: {id:08X}");
    c.recv = req("PLAY", "rtsp://operator/", 3, &[&session, "Range: npt=00.000-30.000"]).into_bytes();
    s.serve(&mut c, at, MS);
    id
}

/// The description: one AMR track, octet-aligned, its control, the clip's length and the mode's bandwidth.
#[test]
fn the_description_is_one_amr_track_the_clip_long() {
    let d = sdp(Mode::AMR_12_2, 1604);
    for line in [
        "m=audio 0 RTP/AVP 97",
        "a=rtpmap:97 AMR/8000/1",
        "a=fmtp:97 octet-align=1",
        "a=control:trackID=1",
        "a=control:*",
        "a=range:npt=0-32.080",
        "b=AS:13",
    ] {
        assert!(d.split("\r\n").any(|l| l == line), "{line} in\n{d}");
    }
    assert!(!d.contains("m=video"), "audio alone: 05.50 refuses audio with video");
    assert!(sdp(Mode::AMR_4_75, 50).contains("b=AS:5\r\n"));
    assert_eq!(
        [Mode::AMR_4_75, Mode::AMR_7_95, Mode::AMR_10_2, Mode::AMR_12_2].map(Mode::octets),
        [12, 20, 26, 31]
    );
}

/// The phone's requests in order: the description with its base, the track set up with the server's ports and a
/// session, the play with its range and the track's first sequence number and timestamp.
#[test]
fn describe_setup_and_play_are_answered_as_05_50_asks() {
    let mut s = server(Mode::AMR_12_2);
    let mut c = conn(&req("DESCRIBE", "rtsp://operator", 1, &["Accept: application/sdp"]));
    let Served::Answered(a) = s.serve(&mut c, 0, MS) else {
        panic!("answered")
    };
    assert_eq!((a.len(), a[0].status), (1, 200));
    let t = sent(&c);
    assert!(t.starts_with("RTSP/1.0 200 OK\r\nCSeq: 1\r\n"), "{t}");
    assert!(t.contains("Content-Base: rtsp://operator/\r\n"), "{t}");
    assert!(t.contains("a=range:npt=0-1.100\r\n"), "{t}");
    assert!(
        s.wanted(),
        "the phone has asked: the network asks for the clip's sounds"
    );
    c.send.clear();
    let transport = "Transport: RTP/AVP/UDP;unicast;client_port=1024-1025";
    c.recv = req("SETUP", "rtsp://operator/trackID=1", 2, &[transport]).into_bytes();
    s.serve(&mut c, 0, MS);
    let t = sent(&c);
    assert!(
        t.contains("Transport: RTP/AVP/UDP;unicast;client_port=1024-1025;server_port=6970-6971;ssrc=5EED0001\r\n"),
        "{t}"
    );
    assert!(t.contains("Session: 5EED0001;timeout=60\r\n"), "{t}");
    assert_eq!((s.session.phone, s.session.rtp_port), (PHONE, 1024));
    c.send.clear();
    c.recv = req(
        "PLAY",
        "rtsp://operator/",
        3,
        &["Session: 5EED0001", "Range: npt=00.000-30.000"],
    )
    .into_bytes();
    s.serve(&mut c, 100, MS);
    let t = sent(&c);
    assert!(
        t.contains("Range: npt=0.000-1.100\r\n"),
        "the clip's end, not the asked one past it: {t}"
    );
    assert!(
        t.contains("RTP-Info: url=rtsp://operator/trackID=1;seq=1000;rtptime=1000000\r\n"),
        "{t}"
    );
    assert!(s.session.playing && s.session.play_at == 100);
}

/// Requests out of place: another track, a transport over TCP, a session not open; an unknown method.
#[test]
fn requests_out_of_place_are_refused() {
    let mut s = server(Mode::AMR_12_2);
    let mut c = conn(&req(
        "SETUP",
        "rtsp://operator/trackID=2",
        1,
        &["Transport: RTP/AVP;unicast;client_port=9-10"],
    ));
    s.serve(&mut c, 0, MS);
    assert!(sent(&c).starts_with("RTSP/1.0 404 "), "{}", sent(&c));
    c.send.clear();
    c.recv = req(
        "SETUP",
        "rtsp://operator/trackID=1",
        2,
        &["Transport: RTP/AVP/TCP;interleaved=0-1"],
    )
    .into_bytes();
    s.serve(&mut c, 0, MS);
    assert!(sent(&c).starts_with("RTSP/1.0 461 "), "{}", sent(&c));
    c.send.clear();
    c.recv = req("PLAY", "rtsp://operator/", 3, &["Session: 5EED0009"]).into_bytes();
    s.serve(&mut c, 0, MS);
    assert!(sent(&c).starts_with("RTSP/1.0 454 "), "{}", sent(&c));
    c.send.clear();
    c.recv = req("RECORD", "rtsp://operator/", 4, &[]).into_bytes();
    s.serve(&mut c, 0, MS);
    assert!(sent(&c).starts_with("RTSP/1.0 501 "), "{}", sent(&c));
    assert_eq!(s.session.id, 0, "no session opened");
}

/// RTP on guest time: 20 frames a packet, the packet with frame k at the play's tick plus k × 20 ms; RFC 4867's
/// octet-aligned payload (no mode request, a table-of-contents octet a frame, the bits); the part not given yet as
/// NO_DATA; the marker on the play's first packet alone.
#[test]
fn the_clip_goes_in_rtp_on_guest_time() {
    let mut s = server(Mode::AMR_12_2);
    play(&mut s, 1_000);
    let at = |frames: u64| 1_000 + frames * FRAME_MS * MS;
    let first = s.poll(at(0), MS);
    assert_eq!(first.out.len(), 1, "one packet at the play");
    let p = &first.out[0];
    assert_eq!((p.dst, p.src_port, p.dst_port), (PHONE, SERVER_PORT, 1024));
    let d = &p.data;
    assert_eq!(&d[..2], &[0x80, 0x80 | PAYLOAD_TYPE], "version 2, the marker, type 97");
    assert_eq!(u16::from_be_bytes([d[2], d[3]]), 1000);
    assert_eq!(
        u32::from_be_bytes([d[4], d[5], d[6], d[7]]),
        1_000_000,
        "frame 0's timestamp"
    );
    assert_eq!(u32::from_be_bytes([d[8], d[9], d[10], d[11]]), 0x5EED_0001);
    assert_eq!(d[12], 0xF0, "no codec mode request");
    assert!(
        d[13..32].iter().all(|&t| t == 0xBC),
        "frames 1 to 19: more follow, 12.2, quality"
    );
    assert_eq!(d[32], 0x3C, "the last: none follows");
    assert_eq!(d.len(), 13 + 20 + 20 * 31);
    assert_eq!(&d[33..33 + 31], &[0u8; 31], "frame 0's bits");
    assert_eq!(&d[33 + 31 * 19..33 + 31 * 20], &[19u8; 31], "frame 19's bits");
    assert_eq!(
        s.poll(at(19), MS).out.len(),
        0,
        "the next packet waits for frame 20's time"
    );
    let second = s.poll(at(20), MS);
    let d = &second.out[0].data;
    assert_eq!(d[1], PAYLOAD_TYPE, "no marker after the first");
    assert_eq!(u32::from_be_bytes([d[4], d[5], d[6], d[7]]), 1_000_000 + 20 * 160);
    // frames 20 to 24 given, 25 to 39 not: NO_DATA, no bits
    assert!(d[13..18].iter().all(|&t| t == 0xBC));
    assert!(d[18..32].iter().all(|&t| t == 0xFC), "NO_DATA, more follow");
    assert_eq!(d[32], 0x7C, "the last NO_DATA");
    assert_eq!(d.len(), 13 + 20 + 5 * 31);
}

/// The clip's end: the last packet with what is left, then at the clip's end a sender report and a BYE; the next
/// PLAY with no range starts where it stopped.
#[test]
fn the_clip_ends_with_a_report_and_a_bye() {
    let mut s = server(Mode::AMR_4_75);
    let id = play(&mut s, 0);
    let at = |frames: u64| frames * FRAME_MS * MS;
    let mut packets = Vec::new();
    for f in [0, 20, 40] {
        packets.extend(s.poll(at(f), MS).out);
    }
    assert_eq!(packets.len(), 3);
    let last = &packets[2].data;
    assert_eq!(
        last.len(),
        13 + 15,
        "frames 40 to 54, the part not given: 15 NO_DATA entries, no bits"
    );
    assert!(last[13..27].iter().all(|&t| t == 0xFC) && last[27] == 0x7C);
    assert!(s.session.playing);
    let end = s.poll(at(55), MS);
    assert_eq!(end.out.len(), 1);
    let r = &end.out[0];
    assert_eq!((r.src_port, r.dst_port), (SERVER_PORT + 1, 1025));
    let d = &r.data;
    assert_eq!(&d[..4], &[0x80, 200, 0, 6], "a sender report, 28 octets");
    assert_eq!(
        u32::from_be_bytes([d[20], d[21], d[22], d[23]]),
        3,
        "three packets sent"
    );
    let sdes = &d[28..];
    assert_eq!(&sdes[..2], &[0x81, 202]);
    let len = 4 * (usize::from(u16::from_be_bytes([sdes[2], sdes[3]])) + 1);
    assert_eq!(&sdes[10..10 + CNAME.len()], CNAME.as_bytes());
    assert_eq!(&sdes[len..len + 4], &[0x81, 203, 0, 1], "the BYE");
    assert!(!s.session.playing && s.session.from == 55);
    assert!(
        end.notes[0].contains("played to 1.100 s (3 packets)"),
        "{:?}",
        end.notes
    );
    // PLAY again, no range: from the end (nothing left), so the end at once
    let mut c = conn(&req("PLAY", "rtsp://operator/", 9, &[&format!("Session: {id:08X}")]));
    s.serve(&mut c, at(60), MS);
    assert!(sent(&c).contains("Range: npt=1.100-1.100"), "{}", sent(&c));
}

/// PAUSE keeps the place; PLAY without a range resumes there; a range seeks.
#[test]
fn pause_and_play_resume_or_seek() {
    let mut s = server(Mode::AMR_7_95);
    let id = play(&mut s, 0);
    s.poll(0, MS);
    let session = format!("Session: {id:08X}");
    let mut c = conn(&req("PAUSE", "rtsp://operator/", 4, &[&session]));
    s.serve(&mut c, 5 * MS, MS);
    assert!(!s.session.playing && s.session.from == 20);
    assert!(s.poll(1_000 * MS, MS).out.is_empty(), "paused: nothing goes");
    c.recv = req("PLAY", "rtsp://operator/", 5, &[&session]).into_bytes();
    s.serve(&mut c, 1_000 * MS, MS);
    assert!(sent(&c).contains("Range: npt=0.400-1.100"), "{}", sent(&c));
    assert!(sent(&c).contains("seq=1001;rtptime=1003200"), "{}", sent(&c));
    c.send.clear();
    c.recv = req("PLAY", "rtsp://operator/", 6, &[&session, "Range: npt=0.5-"]).into_bytes();
    s.serve(&mut c, 1_000 * MS, MS);
    assert_eq!(s.session.from, 25, "0.5 s: frame 25");
}

/// A sender report goes every five seconds of a play.
#[test]
fn a_report_goes_every_five_seconds_of_a_play() {
    let mut s = Stream {
        clip: Clip::new(Mode::AMR_12_2, &[400]),
        ..Stream::default()
    };
    play(&mut s, 0);
    let mut reports = Vec::new();
    let mut t = 0;
    while t <= 7_900 * MS {
        for o in s.poll(t, MS).out {
            if o.src_port == SERVER_PORT + 1 {
                reports.push((t, o.data.len()));
            }
        }
        t += 100 * MS;
    }
    assert_eq!(
        reports,
        [(5_000 * MS, 28 + 28)],
        "one at 5 s: the report (28 octets) and the CNAME (28), no BYE"
    );
    assert!(s.session.playing, "the 8 s clip still plays");
}

/// The session ends at TEARDOWN, and after a minute with no word from the phone (its RTCP counts as a word).
#[test]
fn a_session_ends_at_teardown_or_a_minute_unheard() {
    let mut s = server(Mode::AMR_12_2);
    let id = play(&mut s, 0);
    let mut reports = 0;
    let mut t = 0;
    while t <= 6_000 * MS {
        reports += s
            .poll(t, MS)
            .out
            .iter()
            .filter(|o| o.src_port == SERVER_PORT + 1)
            .count();
        t += 100 * MS;
    }
    assert_eq!(reports, 1, "the clip's end at 1.1 s: its report and BYE, none after");
    s.heard(50_000 * MS, PHONE, SERVER_PORT + 1);
    assert_eq!(s.session.heard, 1);
    assert_eq!(s.next_due(MS), Some(110_000 * MS), "a minute after the phone's report");
    assert_eq!(s.poll(109_999 * MS, MS).notes.len(), 0);
    let gone = s.poll(110_000 * MS, MS);
    assert!(gone.notes[0].contains("timed out"), "{:?}", gone.notes);
    assert_eq!(s.session.id, 0);
    // TEARDOWN of a fresh session
    let id2 = play(&mut s, 0);
    assert_ne!(id2, id);
    let mut c = conn(&req(
        "TEARDOWN",
        "rtsp://operator/",
        7,
        &[&format!("Session: {id2:08X}")],
    ));
    s.serve(&mut c, 0, MS);
    assert!(sent(&c).starts_with("RTSP/1.0 200 OK"));
    assert_eq!((s.session.id, s.sessions), (0, 2));
    assert_eq!(s.next_due(MS), None);
}

/// A range's start and end, in seconds or hours, minutes and seconds; `now` and none take the place the session is at.
#[test]
fn ranges_read_as_frames() {
    assert_eq!(npt_start("npt=00.000-30.000"), Some(0));
    assert_eq!(npt_start("npt=12.5-"), Some(625));
    assert_eq!(npt_start("npt=0:00:01.020-"), Some(51));
    assert_eq!(npt_start("npt=now-"), None);
    assert_eq!(npt_start("clock=19961108T143720.25Z-"), None);
    assert_eq!(npt_end("npt=0-30.000"), Some(1500));
    assert_eq!(npt_end("npt=5-"), None);
    assert_eq!(client_port("RTP/AVP/UDP;unicast;client_port=1024-1025"), Some(1024));
    assert_eq!(client_port("RTP/AVP;unicast;client_port=49170"), Some(49170));
    assert_eq!(client_port("RTP/AVP/TCP;unicast;interleaved=0-1"), None);
    assert_eq!(Npt(1604).to_string(), "32.080");
}

/// The clip's parts: given once, at their length; a frame of a part not given is none.
#[test]
fn the_clip_takes_each_part_once_at_its_length() {
    let mut c = Clip::new(Mode::AMR_4_75, &[2, 3]);
    assert_eq!(c.frames(), 5);
    c.give(1, Arc::from(vec![7u8; 2 * 12]));
    assert!(!c.given(1), "the wrong length");
    c.give(1, Arc::from(vec![7u8; 3 * 12]));
    c.give(1, Arc::from(vec![8u8; 3 * 12]));
    assert!(c.given(1) && !c.given(0));
    assert_eq!(c.frame(0), None);
    assert_eq!(c.frame(2), Some(&[7u8; 12][..]), "given once");
    assert_eq!(c.frame(5), None);
}
