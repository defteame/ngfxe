// SPDX-License-Identifier: MPL-2.0

//! POP3's server (RFC 1939, CAPA by RFC 2449): the mailbox as it was at the login, `TOP` and `UIDL` with it; a
//! message's number for `UIDL` is its number in the mailbox.

use alloc::string::String;
use alloc::vec::Vec;

use super::{HOST, Service, Session, Step, command, put_stuffed, verb};

pub(super) fn step(svc: &mut Service, s: &mut Session) -> bool {
    if s.step == Step::Greet {
        // the time stamp APOP's answer is made from (RFC 1939 §7)
        s.say(format_args!("+OK {HOST} ngfxe <{}@{HOST}>", svc.n_sessions));
        s.step = Step::Start;
        return true;
    }
    let Some(line) = command(svc, s, "-ERR line too long") else {
        return false;
    };
    let line = String::from_utf8_lossy(&line).into_owned();
    let (v, rest) = verb(&line);
    match v.as_str() {
        "QUIT" => {
            if s.step == Step::In {
                svc.delete(&core::mem::take(&mut s.gone));
            }
            s.say(format_args!("+OK {HOST} closes"));
            s.closing = true;
        }
        "CAPA" => s.say(format_args!("+OK\r\nTOP\r\nUIDL\r\nUSER\r\n.")),
        "NOOP" => s.say(format_args!("+OK")),
        _ if s.step == Step::In => mailbox(svc, s, &v, rest),
        "USER" => s.say(format_args!("+OK a password")),
        "PASS" | "APOP" => {
            s.view = svc.inbox.iter().map(|h| h.uid).collect();
            s.step = Step::In;
            s.say(format_args!("+OK {} message(s)", s.view.len()));
        }
        "STLS" => s.say(format_args!("-ERR no TLS here")),
        _ => s.say(format_args!("-ERR log in first")),
    }
    true
}

/// The messages not marked, each with its number in the session, its number in the mailbox and its octets.
fn live(svc: &Service, s: &Session) -> Vec<(usize, u32, usize)> {
    let all = s.view.iter().enumerate().filter(|(_, uid)| !s.gone.contains(uid));
    all.filter_map(|(k, &uid)| svc.held(uid).map(|h| (k + 1, uid, h.raw.len())))
        .collect()
}

/// A command of a session that is logged in.
fn mailbox(svc: &mut Service, s: &mut Session, v: &str, rest: &str) {
    let all = live(svc, s);
    let mut words = rest.split_ascii_whitespace().map(str::parse::<usize>);
    let one = match words.next() {
        None => None,
        Some(n) => match n.ok().and_then(|n| all.iter().copied().find(|m| m.0 == n)) {
            Some(m) => Some(m),
            None => return s.say(format_args!("-ERR no such message")),
        },
    };
    match (v, one) {
        ("STAT", _) => s.say(format_args!(
            "+OK {} {}",
            all.len(),
            all.iter().map(|m| m.2).sum::<usize>()
        )),
        ("LIST", Some((n, _, size))) => s.say(format_args!("+OK {n} {size}")),
        ("UIDL", Some((n, uid, _))) => s.say(format_args!("+OK {n} {uid}")),
        ("LIST" | "UIDL", None) => {
            s.say(format_args!("+OK {} message(s)", all.len()));
            for (n, uid, size) in all {
                let x = if v == "LIST" { size } else { uid as usize };
                s.say(format_args!("{n} {x}"));
            }
            s.say(format_args!("."));
        }
        ("RETR", Some((_, uid, size))) => {
            s.say(format_args!("+OK {size} octets"));
            if let Some(h) = svc.held(uid) {
                put_stuffed(&mut s.out, &h.raw);
            }
            svc.fetched(uid);
        }
        ("TOP", Some((_, uid, _))) => {
            let Some(Ok(lines)) = words.next() else {
                return s.say(format_args!("-ERR TOP message lines"));
            };
            s.say(format_args!("+OK"));
            if let Some(h) = svc.held(uid) {
                put_stuffed(&mut s.out, top(&h.raw, lines));
            }
        }
        ("DELE", Some((n, uid, _))) => {
            s.gone.push(uid);
            s.say(format_args!("+OK message {n} marked"));
        }
        ("RSET", _) => {
            s.gone.clear();
            s.say(format_args!("+OK"));
        }
        ("RETR" | "TOP" | "DELE", None) => s.say(format_args!("-ERR which message?")),
        _ => s.say(format_args!("-ERR no such command")),
    }
}

/// A message's head and the first `lines` lines of its body.
fn top(raw: &[u8], lines: usize) -> &[u8] {
    let body = ngfxe_media::mail::fields(raw, 0).1;
    let ends = raw[body..].iter().enumerate().filter(|(_, b)| **b == b'\n');
    let end = match lines.checked_sub(1) {
        None => body,
        Some(k) => ends.map(|(at, _)| body + at + 1).nth(k).unwrap_or(raw.len()),
    };
    &raw[..end]
}
