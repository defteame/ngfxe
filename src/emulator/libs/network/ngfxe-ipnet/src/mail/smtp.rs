// SPDX-License-Identifier: MPL-2.0

//! SMTP's server (RFC 5321) with SIZE (RFC 1870), 8BITMIME (RFC 6152) and a login the phone may make (RFC 4954: PLAIN,
//! LOGIN, CRAM-MD5), which is not needed.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::mail::addresses;

use super::{HOST, LINE_MAX, MESSAGE_MAX, Service, Session, Step, TO_MAX, command, cut, verb};

/// `250` and the extensions offered.
const EXTENSIONS: &str = "250-8BITMIME\r\n250 AUTH PLAIN LOGIN CRAM-MD5";
/// CRAM-MD5's challenge, and LOGIN's two questions, in Base64: `<ngfxe@mail.operator>`, `Username:`, `Password:`.
const CHALLENGE: &str = "PG5nZnhlQG1haWwub3BlcmF0b3I+";
const USERNAME: &str = "VXNlcm5hbWU6";
const PASSWORD: &str = "UGFzc3dvcmQ6";

fn reset(s: &mut Session) {
    s.from = None;
    s.to.clear();
    s.data = Vec::new();
}

pub(super) fn step(svc: &mut Service, s: &mut Session) -> bool {
    match s.step {
        Step::Greet => {
            s.say(format_args!("220 {HOST} ESMTP ngfxe"));
            s.step = Step::Start;
            true
        }
        Step::Data => data(svc, s),
        Step::User | Step::Answer => {
            let Some((line, n)) = s.line().or_else(|| too_long(s)) else {
                return false;
            };
            s.input.drain(..n);
            if line == b"*" {
                s.step = Step::Start;
                s.say(format_args!("501 5.7.0 the login is given up"));
            } else if s.step == Step::User {
                s.step = Step::Answer;
                s.say(format_args!("334 {PASSWORD}"));
            } else {
                logged_in(s);
            }
            true
        }
        Step::Start | Step::In => {
            let Some(line) = command(svc, s, "500 5.5.2 line too long") else {
                return false;
            };
            answer(s, &String::from_utf8_lossy(&line));
            true
        }
    }
}

/// A line of a login past the bound is taken as it is.
fn too_long(s: &Session) -> Option<(Vec<u8>, usize)> {
    (s.input.len() > LINE_MAX).then(|| (Vec::new(), s.input.len()))
}

fn logged_in(s: &mut Session) {
    s.step = Step::In;
    s.say(format_args!("235 2.7.0 logged in"));
}

/// The address of `MAIL FROM:` or `RCPT TO:` after its keyword; `None` where the command is malformed.
fn path(rest: &str, keyword: &str) -> Option<String> {
    let head = rest.get(..keyword.len())?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let tail = rest.get(keyword.len()..)?.trim_start();
    let inside = tail.strip_prefix('<')?.split_once('>')?.0;
    // a source route is passed over (RFC 5321 Appendix C)
    let addr = inside
        .strip_prefix('@')
        .and_then(|r| r.split_once(':'))
        .map_or(inside, |r| r.1);
    Some(cut(&addresses(addr).into_iter().next().unwrap_or_default().addr()))
}

fn answer(s: &mut Session, line: &str) {
    let (v, rest) = verb(line);
    match v.as_str() {
        "EHLO" => {
            reset(s);
            s.say(format_args!("250-{HOST}\r\n250-SIZE {MESSAGE_MAX}\r\n{EXTENSIONS}"));
        }
        "HELO" => {
            reset(s);
            s.say(format_args!("250 {HOST}"));
        }
        "AUTH" => {
            let (method, first) = verb(rest);
            match (method.as_str(), first.is_empty()) {
                _ if s.step == Step::In => s.say(format_args!("503 5.5.1 already logged in")),
                ("PLAIN", false) => logged_in(s),
                ("PLAIN", true) => {
                    s.step = Step::Answer;
                    s.say(format_args!("334 "));
                }
                ("LOGIN", true) => {
                    s.step = Step::User;
                    s.say(format_args!("334 {USERNAME}"));
                }
                ("LOGIN", false) => {
                    s.step = Step::Answer;
                    s.say(format_args!("334 {PASSWORD}"));
                }
                ("CRAM-MD5", _) => {
                    s.step = Step::Answer;
                    s.say(format_args!("334 {CHALLENGE}"));
                }
                _ => s.say(format_args!("504 5.5.4 no such login")),
            }
        }
        "MAIL" => match path(rest, "FROM:") {
            _ if s.from.is_some() => s.say(format_args!("503 5.5.1 a sender is named already")),
            Some(from) if size(rest) <= MESSAGE_MAX => {
                s.from = Some(from);
                s.say(format_args!("250 2.1.0 sender ok"));
            }
            Some(_) => s.say(format_args!(
                "552 5.3.4 the message is too large: at most {MESSAGE_MAX} octets"
            )),
            None => s.say(format_args!("501 5.5.4 MAIL FROM:<address>")),
        },
        "RCPT" => match path(rest, "TO:") {
            _ if s.from.is_none() => s.say(format_args!("503 5.5.1 MAIL first")),
            _ if s.to.len() >= TO_MAX => s.say(format_args!("452 4.5.3 too many recipients: at most {TO_MAX}")),
            Some(to) if !to.is_empty() => {
                s.to.push(to);
                s.say(format_args!("250 2.1.5 recipient ok"));
            }
            _ => s.say(format_args!("501 5.5.4 RCPT TO:<address>")),
        },
        "DATA" if s.to.is_empty() => s.say(format_args!("503 5.5.1 RCPT first")),
        "DATA" => {
            s.step = Step::Data;
            s.say(format_args!("354 end with a line of one dot"));
        }
        "RSET" => {
            reset(s);
            s.say(format_args!("250 2.0.0 reset"));
        }
        "NOOP" => s.say(format_args!("250 2.0.0 ok")),
        "VRFY" => s.say(format_args!("252 2.1.5 not verified")),
        "QUIT" => {
            s.say(format_args!("221 2.0.0 {HOST} closes"));
            s.closing = true;
        }
        "STARTTLS" => s.say(format_args!("502 5.5.1 no TLS here")),
        _ => s.say(format_args!("500 5.5.1 no such command")),
    }
}

/// The size `MAIL` declares (`SIZE=`); 0 where it does not.
fn size(rest: &str) -> usize {
    rest.split(' ')
        .find_map(|p| p.get(..5).filter(|k| k.eq_ignore_ascii_case("SIZE=")).and(p.get(5..)))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Takes the message's lines as they come, each dot stuffed before one taken away; a bare LF ends a line too.
fn data(svc: &mut Service, s: &mut Session) -> bool {
    let mut at = 0;
    let mut done = false;
    while let Some(n) = s.input[at..].iter().position(|&b| b == b'\n') {
        let line = &s.input[at..at + n];
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        at += n + 1;
        if line == b"." {
            done = true;
            break;
        }
        // past the bound nothing more is kept; one octet over says so
        if s.data.len() <= MESSAGE_MAX {
            s.data.extend_from_slice(line.strip_prefix(b".").unwrap_or(line));
            s.data.extend_from_slice(b"\r\n");
        }
    }
    s.input.drain(..at);
    if !done {
        // a line without an end is as long as a message at most
        if s.input.len() > MESSAGE_MAX {
            s.say(format_args!("500 5.5.2 line too long"));
            s.closing = true;
        }
        return false;
    }
    s.step = Step::Start;
    let (from, to, raw) = (
        s.from.take().unwrap_or_default(),
        core::mem::take(&mut s.to),
        core::mem::take(&mut s.data),
    );
    if raw.len() > MESSAGE_MAX {
        s.say(format_args!(
            "552 5.3.4 the message is too large: at most {MESSAGE_MAX} octets"
        ));
        return true;
    }
    match svc.accept(from, to, raw) {
        Ok(id) => s.say(format_args!("250 2.0.0 taken as {id}")),
        Err(why) => s.say(format_args!("452 4.2.2 {why}")),
    }
    true
}
