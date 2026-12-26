// SPDX-License-Identifier: MPL-2.0

//! IMAP4rev1's server (RFC 3501): one folder, `INBOX`; a message's unique identifier is its number in the mailbox.
//!
//! **A command** is read whole, its literals asked for one by one (§7.5), and answered at once. Its words are taken
//! apart by [`Tok`]; a fetch's items by [`Item`], and a message's parts are the places [`mail::entity`] gives.
//!
//! **What is told unasked**: at `NOOP`, `CHECK` and the end of a command that names messages by their unique
//! identifiers, a session hears of messages that went and came since it was last told (§7.4.1, §7.3.1).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::mail::{self, Entity, addresses, field, fields};

use super::{HOST, Held, INPUT_MAX, LINE_MAX, MESSAGE_MAX, OUT_FETCH, Service, Session, Step, flag};

/// The folder's name.
const INBOX: &str = "INBOX";
/// The folder's validity value (§2.3.1.1): always the same, as no number is given twice ([`Service::at`]).
const VALIDITY: u32 = 1;
/// The flags by their names, in the order they are written.
const FLAGS: [(&str, u8); 6] = [
    ("\\Seen", flag::SEEN),
    ("\\Answered", flag::ANSWERED),
    ("\\Flagged", flag::FLAGGED),
    ("\\Deleted", flag::DELETED),
    ("\\Draft", flag::DRAFT),
    ("\\Recent", flag::RECENT),
];
/// How deep a command's lists lie in others, at most \[S\].
const NEST_MAX: usize = 8;

/// A command's word.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Tok {
    /// An atom; what stands in `[]` is part of it, spaces too.
    Atom(String),
    /// A quoted string or a literal.
    Str(Vec<u8>),
    /// A parenthesized list.
    List(Vec<Tok>),
}

impl Tok {
    /// Its text, for an `astring`.
    fn text(&self) -> Option<String> {
        match self {
            Tok::Atom(a) => Some(a.clone()),
            Tok::Str(s) => Some(String::from_utf8_lossy(s).into_owned()),
            Tok::List(_) => None,
        }
    }

    /// An atom's text in capitals.
    fn word(&self) -> Option<String> {
        match self {
            Tok::Atom(a) => Some(a.to_ascii_uppercase()),
            _ => None,
        }
    }
}

/// How a line ends: with a literal of so many octets to come, sent without waiting where `now`.
fn literal(line: &[u8]) -> Option<(usize, bool)> {
    let open = line.strip_suffix(b"}")?.iter().rposition(|&b| b == b'{')?;
    let digits = core::str::from_utf8(&line[open + 1..line.len() - 1]).ok()?;
    let (digits, now) = digits.strip_suffix('+').map_or((digits, false), |d| (d, true));
    Some((digits.parse().ok()?, now))
}

/// Where the command in `input` ends: `Ok(Some(octets))` when it is whole, `Ok(None)` while it is not (the literal the
/// phone waits to send is counted in the second), `Err` when it is too long.
fn whole(input: &[u8]) -> Result<(Option<usize>, u32), ()> {
    let (mut at, mut waits, mut own) = (0usize, 0u32, 0usize);
    loop {
        let rest = input.get(at..).unwrap_or_default();
        let Some(n) = rest.iter().position(|&b| b == b'\n') else {
            return if own + rest.len() > LINE_MAX {
                Err(())
            } else {
                Ok((None, waits))
            };
        };
        let line = rest[..n].strip_suffix(b"\r").unwrap_or(&rest[..n]);
        own += n + 1;
        if own > LINE_MAX {
            return Err(());
        }
        let Some((size, now)) = literal(line) else {
            return Ok((Some(at + n + 1), waits));
        };
        if size > MESSAGE_MAX {
            return Err(());
        }
        waits += u32::from(!now);
        at += n + 1 + size;
        // the last line has room yet
        if at + LINE_MAX - own > INPUT_MAX {
            return Err(());
        }
        if at > input.len() {
            return Ok((None, waits));
        }
    }
}

/// A command's words from `at`, up to its end or its list's.
fn tokens(b: &[u8], at: &mut usize, depth: usize) -> Option<Vec<Tok>> {
    let mut all = Vec::new();
    while let Some(&c) = b.get(*at) {
        match c {
            b' ' | b'\r' | b'\n' => *at += 1,
            b')' if depth > 0 => {
                *at += 1;
                return Some(all);
            }
            b'(' if depth < NEST_MAX => {
                *at += 1;
                all.push(Tok::List(tokens(b, at, depth + 1)?));
            }
            b'"' => {
                let mut s = Vec::new();
                *at += 1;
                loop {
                    let c = *b.get(*at)?;
                    *at += 1;
                    match c {
                        b'"' => break,
                        b'\\' => {
                            s.push(*b.get(*at)?);
                            *at += 1;
                        }
                        c => s.push(c),
                    }
                }
                all.push(Tok::Str(s));
            }
            b'{' => {
                let n = b[*at..].iter().position(|&c| c == b'\n')?;
                let line = &b[*at..*at + n];
                let (size, _) = literal(line.strip_suffix(b"\r").unwrap_or(line))?;
                let from = *at + n + 1;
                all.push(Tok::Str(b.get(from..from + size)?.to_vec()));
                *at = from + size;
            }
            _ => {
                let from = *at;
                let mut inside = false;
                while let Some(&c) = b.get(*at) {
                    match c {
                        b'[' => inside = true,
                        b']' => inside = false,
                        b'\r' | b'\n' => break,
                        b' ' | b'(' | b')' | b'"' if !inside => break,
                        _ => {}
                    }
                    *at += 1;
                }
                if *at == from {
                    return None;
                }
                all.push(Tok::Atom(String::from_utf8_lossy(&b[from..*at]).into_owned()));
            }
        }
    }
    (depth == 0).then_some(all)
}

pub(super) fn step(svc: &mut Service, s: &mut Session) -> bool {
    if s.step == Step::Greet {
        s.say(format_args!("* OK {HOST} IMAP4rev1 ngfxe"));
        s.step = Step::Start;
        return true;
    }
    let end = match whole(&s.input) {
        Ok((Some(end), _)) => end,
        Ok((None, waits)) => {
            if waits > s.asked {
                s.asked = waits;
                s.say(format_args!("+ go on"));
            }
            return false;
        }
        Err(()) => {
            s.say(format_args!("* BYE the command is too long"));
            s.closing = true;
            return false;
        }
    };
    let command: Vec<u8> = s.input.drain(..end).collect();
    s.asked = 0;
    let line = command.split(|&b| b == b'\r' || b == b'\n').next().unwrap_or_default();
    svc.trace(s.proto, line);
    let mut all = tokens(&command, &mut 0, 0).unwrap_or_default().into_iter();
    let (tag, verb) = (all.next(), all.next());
    let (Some(Tok::Atom(tag)), Some(verb)) = (tag, verb.and_then(|v| v.word())) else {
        if !line.is_empty() {
            s.say(format_args!("* BAD a tag and a command"));
        }
        return true;
    };
    let args: Vec<Tok> = all.collect();
    match run(svc, s, &verb, &args) {
        Ok(done) => s.say(format_args!("{tag} OK {done}")),
        Err(No(why)) => s.say(format_args!("{tag} NO {why}")),
        Err(Wrong(why)) => s.say(format_args!("{tag} BAD {why}")),
    }
    true
}

/// Why a command is refused.
enum Bad {
    /// It cannot be done.
    No(&'static str),
    /// It is not understood.
    Bad(&'static str),
}

use Bad::{Bad as Wrong, No};

type Answer = Result<&'static str, Bad>;

fn run(svc: &mut Service, s: &mut Session, verb: &str, args: &[Tok]) -> Answer {
    match verb {
        "CAPABILITY" => {
            s.say(format_args!("* CAPABILITY IMAP4rev1"));
            Ok("done")
        }
        "NOOP" => {
            tell(svc, s);
            Ok("done")
        }
        "LOGOUT" => {
            if s.selected && !s.read_only {
                svc.unselect(&s.view);
            }
            s.selected = false;
            s.say(format_args!("* BYE {HOST} closes"));
            s.closing = true;
            Ok("done")
        }
        "STARTTLS" => Err(Wrong("no TLS here")),
        "AUTHENTICATE" => Err(No("LOGIN is the way in")),
        "LOGIN" if s.step == Step::In => Err(Wrong("logged in already")),
        "LOGIN" if args.len() == 2 => {
            s.step = Step::In;
            Ok("logged in")
        }
        "LOGIN" => Err(Wrong("LOGIN name password")),
        _ if s.step != Step::In => Err(No("log in first")),
        "SELECT" | "EXAMINE" => {
            close(svc, s);
            folder(args.first())?;
            open(svc, s, verb == "EXAMINE")
        }
        "LIST" | "LSUB" => {
            let pattern = args.get(1).and_then(Tok::text).ok_or(Wrong("a reference and a name"))?;
            if pattern.is_empty() {
                s.say(format_args!("* {verb} (\\Noselect) \"/\" \"\""));
            } else if matches(pattern.to_ascii_uppercase().as_bytes(), INBOX.as_bytes()) {
                s.say(format_args!("* {verb} (\\Noinferiors) \"/\" \"{INBOX}\""));
            }
            Ok("done")
        }
        "SUBSCRIBE" | "UNSUBSCRIBE" => folder(args.first()).map(|()| "done"),
        "CREATE" | "DELETE" | "RENAME" => Err(No("the mailbox has one folder")),
        "STATUS" => status(svc, s, args),
        "APPEND" => append(svc, s, args),
        _ if !s.selected => Err(No("select a folder first")),
        "CHECK" => {
            tell(svc, s);
            Ok("done")
        }
        "CLOSE" | "UNSELECT" => {
            if verb == "CLOSE" && !s.read_only {
                let gone = deleted(svc, s);
                svc.delete(&gone);
            }
            close(svc, s);
            Ok("done")
        }
        "EXPUNGE" if s.read_only => Err(No("the folder is open to look only")),
        "EXPUNGE" => {
            let gone = deleted(svc, s);
            svc.delete(&gone);
            tell(svc, s);
            Ok("done")
        }
        "FETCH" => fetch(svc, s, args, false),
        "STORE" => store(svc, s, args, false),
        "SEARCH" => search(svc, s, args, false),
        "COPY" => copy(svc, s, args, false),
        "UID" => {
            let what = args.first().and_then(Tok::word).unwrap_or_default();
            let args = args.get(1..).unwrap_or_default();
            let done = match what.as_str() {
                "FETCH" => fetch(svc, s, args, true),
                "STORE" => store(svc, s, args, true),
                "SEARCH" => search(svc, s, args, true),
                "COPY" => copy(svc, s, args, true),
                _ => Err(Wrong("UID FETCH, STORE, SEARCH or COPY")),
            };
            tell(svc, s);
            done
        }
        _ => Err(Wrong("no such command")),
    }
}

/// Whether the folder's name is `INBOX`, the only one.
fn folder(name: Option<&Tok>) -> Result<(), Bad> {
    let name = name.and_then(Tok::text).ok_or(Wrong("a folder's name"))?;
    if name.eq_ignore_ascii_case(INBOX) {
        Ok(())
    } else {
        Err(No("[TRYCREATE] no such folder: INBOX is the only one"))
    }
}

/// Whether `name` matches a pattern of `LIST` (§6.3.8): `*` stands for anything, `%` for anything without a `/`.
fn matches(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*' | b'%', rest)) => {
            // a run of them is one, so that no pattern takes more steps than the name has places
            let rest = &rest[rest.iter().take_while(|b| matches!(b, b'*' | b'%')).count()..];
            (0..=name.len()).any(|k| rest.is_empty() || matches(rest, &name[k..]))
        }
        Some((c, rest)) => name
            .split_first()
            .is_some_and(|(n, name)| n == c && matches(rest, name)),
    }
}

fn close(svc: &mut Service, s: &mut Session) {
    if s.selected && !s.read_only {
        svc.unselect(&s.view);
    }
    s.selected = false;
    s.view.clear();
}

fn open(svc: &mut Service, s: &mut Session, look: bool) -> Answer {
    s.view = svc.inbox.iter().map(|h| h.uid).collect();
    (s.selected, s.read_only) = (true, look);
    let recent = svc.inbox.iter().filter(|h| h.flags & flag::RECENT != 0).count();
    s.say(format_args!(
        "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n* {} EXISTS\r\n* {recent} RECENT",
        s.view.len()
    ));
    if let Some(k) = svc.inbox.iter().position(|h| h.flags & flag::SEEN == 0) {
        s.say(format_args!("* OK [UNSEEN {}] the first not seen", k + 1));
    }
    s.say(format_args!(
        "* OK [PERMANENTFLAGS ({})] what is kept\r\n* OK [UIDVALIDITY {VALIDITY}] numbers hold\r\n\
         * OK [UIDNEXT {}] the next number",
        if look {
            ""
        } else {
            "\\Answered \\Flagged \\Deleted \\Seen \\Draft"
        },
        svc.next_uid
    ));
    Ok(if look { "[READ-ONLY] done" } else { "[READ-WRITE] done" })
}

/// Tells the session of messages gone and come since it was last told.
fn tell(svc: &Service, s: &mut Session) {
    if !s.selected {
        return;
    }
    let mut k = 0;
    while let Some(&uid) = s.view.get(k) {
        if svc.held(uid).is_some() {
            k += 1;
        } else {
            s.view.remove(k);
            s.say(format_args!("* {} EXPUNGE", k + 1));
        }
    }
    let last = s.view.last().copied().unwrap_or(0);
    let before = s.view.len();
    s.view.extend(svc.inbox.iter().map(|h| h.uid).filter(|&u| u > last));
    if s.view.len() != before {
        let recent = svc.inbox.iter().filter(|h| h.flags & flag::RECENT != 0).count();
        s.say(format_args!("* {} EXISTS\r\n* {recent} RECENT", s.view.len()));
    }
}

/// The messages of the session marked `\Deleted`.
fn deleted(svc: &Service, s: &Session) -> Vec<u32> {
    let marked = |uid: &u32| svc.held(*uid).is_some_and(|h| h.flags & flag::DELETED != 0);
    s.view.iter().copied().filter(marked).collect()
}

/// The messages a sequence set (§9) names, each its number in the session and its unique identifier. `uid`: the set
/// holds unique identifiers, and one that names none is passed over.
fn set(s: &Session, text: &str, uid: bool) -> Result<Vec<(usize, u32)>, Bad> {
    let bad = || Wrong("a set of messages");
    let last = if uid {
        s.view.last().copied().unwrap_or(0)
    } else {
        s.view.len() as u32
    };
    let number = |t: &str| -> Result<u32, Bad> {
        if t == "*" {
            return Ok(last);
        }
        t.parse().ok().filter(|&n| n > 0).ok_or_else(bad)
    };
    let mut ranges = Vec::new();
    for part in text.split(',') {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        let (a, b) = (number(a)?, number(b)?);
        let (a, b) = (a.min(b), a.max(b));
        if !uid && b > last {
            return Err(Wrong("no such message"));
        }
        ranges.push(a..=b);
    }
    let all = s.view.iter().enumerate().map(|(k, &u)| (k + 1, u));
    Ok(all
        .filter(|&(k, u)| {
            let x = if uid { u } else { k as u32 };
            ranges.iter().any(|r| r.contains(&x))
        })
        .collect())
}

/// A command's first argument as a sequence set.
fn named(s: &Session, args: &[Tok], uid: bool) -> Result<Vec<(usize, u32)>, Bad> {
    let text = args.first().and_then(Tok::word).ok_or(Wrong("a set of messages"))?;
    set(s, &text, uid)
}

fn flags_text(flags: u8) -> String {
    let all: Vec<&str> = FLAGS.iter().filter(|(_, b)| flags & b != 0).map(|(n, _)| *n).collect();
    alloc::format!("({})", all.join(" "))
}

/// The flags of a list or of one flag; keywords are passed over, and `\Recent` is not the phone's to change.
fn flags_of(t: Option<&Tok>) -> Result<u8, Bad> {
    let one = |t: &Tok| {
        let name = t.text().unwrap_or_default();
        let found = FLAGS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name));
        found.map_or(0, |(_, b)| b & !flag::RECENT)
    };
    Ok(match t.ok_or(Wrong("flags"))? {
        Tok::List(all) => all.iter().fold(0, |f, t| f | one(t)),
        t => one(t),
    })
}

fn status(svc: &Service, s: &mut Session, args: &[Tok]) -> Answer {
    folder(args.first())?;
    let Some(Tok::List(items)) = args.get(1) else {
        return Err(Wrong("the items to say"));
    };
    let count = |f: &dyn Fn(&Held) -> bool| svc.inbox.iter().filter(|h| f(h)).count();
    let mut out = Vec::new();
    for i in items {
        let i = i.word().unwrap_or_default();
        let n = match i.as_str() {
            "MESSAGES" => svc.inbox.len(),
            "RECENT" => count(&|h| h.flags & flag::RECENT != 0),
            "UNSEEN" => count(&|h| h.flags & flag::SEEN == 0),
            "UIDNEXT" => svc.next_uid as usize,
            "UIDVALIDITY" => VALIDITY as usize,
            _ => return Err(Wrong("no such item")),
        };
        out.push(alloc::format!("{i} {n}"));
    }
    s.say(format_args!("* STATUS \"{INBOX}\" ({})", out.join(" ")));
    Ok("done")
}

fn append(svc: &mut Service, s: &mut Session, args: &[Tok]) -> Answer {
    folder(args.first())?;
    let (Some(Tok::Str(raw)), [_, between @ .., _]) = (args.last(), args) else {
        return Err(Wrong("APPEND folder (flags) message"));
    };
    let flags = match between.first() {
        Some(l @ Tok::List(_)) => flags_of(Some(l))?,
        _ => 0,
    };
    let from = mail::read(raw).from;
    let uid = svc
        .keep(&from, raw.clone())
        .map_err(|_| No("the mailbox has no room for it"))?;
    if let Some(h) = svc.inbox.iter_mut().find(|h| h.uid == uid) {
        h.flags |= flags;
    }
    tell(svc, s);
    Ok("done")
}

fn copy(svc: &mut Service, s: &mut Session, args: &[Tok], uid: bool) -> Answer {
    let all = named(s, args, uid)?;
    folder(args.get(1))?;
    for (_, u) in all {
        let Some((raw, flags)) = svc.held(u).map(|h| (h.raw.clone(), h.flags)) else {
            continue;
        };
        let from = mail::read(&raw).from;
        let new = svc.keep(&from, raw).map_err(|_| No("the mailbox has no room for it"))?;
        if let Some(h) = svc.inbox.iter_mut().find(|h| h.uid == new) {
            h.flags |= flags;
        }
    }
    Ok("done")
}

fn store(svc: &mut Service, s: &mut Session, args: &[Tok], uid: bool) -> Answer {
    let all = named(s, args, uid)?;
    let how = args
        .get(1)
        .and_then(Tok::word)
        .ok_or(Wrong("FLAGS, +FLAGS or -FLAGS"))?;
    // the flags may stand without a list
    let given = match args.get(2..) {
        Some([one]) => flags_of(Some(one))?,
        Some(many) if !many.is_empty() => flags_of(Some(&Tok::List(many.to_vec())))?,
        _ => return Err(Wrong("flags")),
    };
    if s.read_only {
        return Err(No("the folder is open to look only"));
    }
    let (how, silent) = how.strip_suffix(".SILENT").map_or((how.as_str(), false), |h| (h, true));
    for (k, u) in all {
        let Some(h) = svc.inbox.iter_mut().find(|h| h.uid == u) else {
            continue;
        };
        h.flags = match how {
            "FLAGS" => (h.flags & (flag::RECENT | flag::FETCHED)) | given,
            "+FLAGS" => h.flags | given,
            "-FLAGS" => h.flags & !given,
            _ => return Err(Wrong("FLAGS, +FLAGS or -FLAGS")),
        };
        if !silent {
            let f = flags_text(h.flags);
            let u = if uid { alloc::format!(" UID {u}") } else { String::new() };
            s.say(format_args!("* {k} FETCH (FLAGS {f}{u})"));
        }
    }
    Ok("done")
}

/// The search keys served (§6.4.4): the sets, the flags, sizes, words in the head, the text or the body, and `NOT`.
fn search(svc: &Service, s: &mut Session, args: &[Tok], uid: bool) -> Answer {
    let args = match args {
        [c, _, rest @ ..] if c.word().as_deref() == Some("CHARSET") => rest,
        all => all,
    };
    if args.is_empty() {
        return Err(Wrong("what to search for"));
    }
    let mut found: Vec<(usize, u32)> = s.view.iter().enumerate().map(|(k, &u)| (k + 1, u)).collect();
    found.retain(|&(_, u)| svc.held(u).is_some());
    let mut keys = args.iter();
    while keys.len() > 0 {
        let hit = key(svc, s, &mut keys)?;
        found.retain(|m| hit.contains(m));
    }
    let numbers: Vec<String> = found
        .into_iter()
        .map(|(k, u)| alloc::format!(" {}", if uid { u as usize } else { k }))
        .collect();
    s.say(format_args!("* SEARCH{}", numbers.concat()));
    Ok("done")
}

/// The messages one search key finds.
fn key(svc: &Service, s: &Session, keys: &mut core::slice::Iter<'_, Tok>) -> Result<Vec<(usize, u32)>, Bad> {
    let every = || s.view.iter().enumerate().map(|(k, &u)| (k + 1, u));
    let by = |f: &dyn Fn(&Held) -> bool| -> Vec<(usize, u32)> {
        every().filter(|(_, u)| svc.held(*u).is_some_and(f)).collect()
    };
    let k = match keys.next() {
        Some(Tok::List(all)) => {
            let mut inner = all.iter();
            let mut found: Vec<(usize, u32)> = every().collect();
            while inner.len() > 0 {
                let hit = key(svc, s, &mut inner)?;
                found.retain(|m| hit.contains(m));
            }
            return Ok(found);
        }
        Some(t) => t.word().ok_or(Wrong("a search key"))?,
        None => return Err(Wrong("a search key")),
    };
    let on = |b: u8| by(&|h| h.flags & b != 0);
    let off = |b: u8| by(&|h| h.flags & b == 0);
    Ok(match k.as_str() {
        "ALL" => every().collect(),
        "SEEN" => on(flag::SEEN),
        "UNSEEN" => off(flag::SEEN),
        "ANSWERED" => on(flag::ANSWERED),
        "UNANSWERED" => off(flag::ANSWERED),
        "FLAGGED" => on(flag::FLAGGED),
        "UNFLAGGED" => off(flag::FLAGGED),
        "DELETED" => on(flag::DELETED),
        "UNDELETED" => off(flag::DELETED),
        "DRAFT" => on(flag::DRAFT),
        "UNDRAFT" => off(flag::DRAFT),
        "RECENT" => on(flag::RECENT),
        "OLD" => off(flag::RECENT),
        "NEW" => by(&|h| h.flags & (flag::RECENT | flag::SEEN) == flag::RECENT),
        "NOT" => {
            let hit = key(svc, s, keys)?;
            every().filter(|m| !hit.contains(m)).collect()
        }
        "UID" => {
            let text = keys.next().and_then(Tok::word).ok_or(Wrong("a set of messages"))?;
            set(s, &text, true)?
        }
        "LARGER" | "SMALLER" => {
            let n: usize = keys
                .next()
                .and_then(Tok::text)
                .and_then(|t| t.parse().ok())
                .ok_or(Wrong("a size"))?;
            by(&|h| {
                if k == "LARGER" {
                    h.raw.len() > n
                } else {
                    h.raw.len() < n
                }
            })
        }
        "FROM" | "TO" | "CC" | "SUBJECT" | "HEADER" | "BODY" | "TEXT" => {
            let name = if k == "HEADER" {
                keys.next().and_then(Tok::text).ok_or(Wrong("a header field's name"))?
            } else {
                k.clone()
            };
            let word = keys.next().and_then(Tok::text).ok_or(Wrong("what to look for"))?;
            let word = word.to_lowercase();
            by(&|h| says(&h.raw, &name, &word))
        }
        set_text => set(s, set_text, false).map_err(|_| Wrong("no such search key"))?,
    })
}

/// Whether a message's field `name`, its texts (`BODY`) or both (`TEXT`) hold `word`, in lower case.
fn says(raw: &[u8], name: &str, word: &str) -> bool {
    let (head, _) = fields(raw, 0);
    let in_text = || {
        let texts = mail::read(raw).parts;
        texts
            .iter()
            .filter(|p| p.media().starts_with("text/"))
            .any(|p| String::from_utf8_lossy(&p.data).to_lowercase().contains(word))
    };
    let holds = |f: &mail::Field| mail::decode_words(&f.value).to_lowercase().contains(word);
    match name {
        "BODY" => in_text(),
        "TEXT" => head.iter().any(holds) || in_text(),
        _ => head.iter().any(|f| f.name.eq_ignore_ascii_case(name) && holds(f)),
    }
}

/// What a fetch asks of each message (§6.4.5).
#[derive(Clone, PartialEq, Eq, Debug)]
enum Item {
    Flags,
    Uid,
    Size,
    Date,
    Envelope,
    /// `BODY`, or with its extensions `BODYSTRUCTURE`.
    Structure(bool),
    /// Octets of the message: the name the answer gives them, the section, the range asked, and whether the message is
    /// seen by it.
    Octets {
        name: String,
        section: String,
        range: Option<(usize, usize)>,
        sees: bool,
    },
}

/// Takes a fetch's item apart.
fn item(t: &str) -> Result<Vec<Item>, Bad> {
    let whole = |name: &str, section: &str, sees| Item::Octets {
        name: String::from(name),
        section: String::from(section),
        range: None,
        sees,
    };
    let fast = || alloc::vec![Item::Flags, Item::Date, Item::Size];
    let up = t.to_ascii_uppercase();
    Ok(match up.as_str() {
        "FLAGS" => alloc::vec![Item::Flags],
        "UID" => alloc::vec![Item::Uid],
        "RFC822.SIZE" => alloc::vec![Item::Size],
        "INTERNALDATE" => alloc::vec![Item::Date],
        "ENVELOPE" => alloc::vec![Item::Envelope],
        "BODY" => alloc::vec![Item::Structure(false)],
        "BODYSTRUCTURE" => alloc::vec![Item::Structure(true)],
        "RFC822" => alloc::vec![whole("RFC822", "", true)],
        "RFC822.HEADER" => alloc::vec![whole("RFC822.HEADER", "HEADER", false)],
        "RFC822.TEXT" => alloc::vec![whole("RFC822.TEXT", "TEXT", true)],
        "FAST" => fast(),
        "ALL" => [fast(), alloc::vec![Item::Envelope]].concat(),
        "FULL" => [fast(), alloc::vec![Item::Envelope, Item::Structure(false)]].concat(),
        _ => {
            let bad = || Wrong("no such item");
            let (rest, sees) = match (up.strip_prefix("BODY["), up.strip_prefix("BODY.PEEK[")) {
                (Some(r), _) => (r, true),
                (_, Some(r)) => (r, false),
                _ => return Err(bad()),
            };
            let (section, after) = rest.rsplit_once(']').ok_or_else(bad)?;
            let range = if after.is_empty() {
                None
            } else {
                let r = after
                    .strip_prefix('<')
                    .and_then(|r| r.strip_suffix('>'))
                    .ok_or_else(bad)?;
                let (from, n) = r.split_once('.').ok_or_else(bad)?;
                Some((from.parse().map_err(|_| bad())?, n.parse().map_err(|_| bad())?))
            };
            let name = match range {
                Some((from, _)) => alloc::format!("BODY[{section}]<{from}>"),
                None => alloc::format!("BODY[{section}]"),
            };
            alloc::vec![Item::Octets {
                name,
                section: String::from(section),
                range,
                sees,
            }]
        }
    })
}

fn fetch(svc: &mut Service, s: &mut Session, args: &[Tok], uid: bool) -> Answer {
    let all = named(s, args, uid)?;
    let mut items = Vec::new();
    let asked = match args.get(1..) {
        Some([Tok::List(many)]) => many.as_slice(),
        Some([one]) => core::slice::from_ref(one),
        _ => return Err(Wrong("FETCH messages items")),
    };
    for t in asked {
        items.extend(item(&t.text().ok_or(Wrong("no such item"))?)?);
    }
    if uid && !items.contains(&Item::Uid) {
        items.insert(0, Item::Uid);
    }
    let sees = !s.read_only && items.iter().any(|i| matches!(i, Item::Octets { sees: true, .. }));
    let takes = |i: &Item| match i {
        Item::Octets { section, .. } => !section.contains("HEADER") && !section.ends_with("MIME"),
        _ => false,
    };
    for (k, u) in all {
        let Some(h) = svc.inbox.iter_mut().find(|h| h.uid == u) else {
            continue;
        };
        // a message seen by this fetch says its new flags too (§6.4.5)
        let mut now = items.clone();
        if sees && h.flags & flag::SEEN == 0 {
            h.flags |= flag::SEEN;
            if !now.contains(&Item::Flags) {
                now.push(Item::Flags);
            }
        }
        let e = mail::entity(&h.raw);
        let mut out = alloc::format!("* {k} FETCH (").into_bytes();
        for (n, i) in now.iter().enumerate() {
            if s.out.len() + out.len() > OUT_FETCH {
                return Err(No("too much for one fetch"));
            }
            if n > 0 {
                out.push(b' ');
            }
            put_item(&mut out, h, &e, i);
        }
        out.extend_from_slice(b")\r\n");
        s.out.extend_from_slice(&out);
        if items.iter().any(takes) {
            svc.fetched(u);
        }
    }
    Ok("done")
}

fn put(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(text.as_bytes());
}

/// Appends an item of message `h`, whose structure is `e`.
fn put_item(out: &mut Vec<u8>, h: &Held, e: &Entity, i: &Item) {
    match i {
        Item::Flags => put(out, &alloc::format!("FLAGS {}", flags_text(h.flags))),
        Item::Uid => put(out, &alloc::format!("UID {}", h.uid)),
        Item::Size => put(out, &alloc::format!("RFC822.SIZE {}", h.raw.len())),
        Item::Date => put(out, &alloc::format!("INTERNALDATE \"{}\"", mail::internal_date(h.date))),
        Item::Envelope => {
            put(out, "ENVELOPE ");
            put_envelope(out, &h.raw, e);
        }
        Item::Structure(more) => {
            put(out, if *more { "BODYSTRUCTURE " } else { "BODY " });
            put_structure(out, &h.raw, e, *more);
        }
        Item::Octets {
            name, section, range, ..
        } => {
            put(out, name);
            let Some(b) = octets(&h.raw, e, section) else {
                put(out, " NIL");
                return;
            };
            let b = match *range {
                Some((from, n)) => {
                    let from = from.min(b.len());
                    &b[from..from.saturating_add(n).min(b.len())]
                }
                None => &b[..],
            };
            put(out, &alloc::format!(" {{{}}}\r\n", b.len()));
            out.extend_from_slice(b);
        }
    }
}

/// The part of a message a section's numbers name (§6.4.5): a message that is no multipart has itself as part 1.
fn part<'a>(message: &'a Entity, numbers: &[usize]) -> Option<&'a Entity> {
    let (mut at, mut top) = (message, true);
    for &n in numbers {
        // a message's parts are those of the message it holds
        let holder = if !top && at.media == "message/rfc822" {
            at.parts.first()?
        } else {
            at
        };
        at = if holder.multipart() {
            holder.parts.get(n.checked_sub(1)?)?
        } else if n == 1 && (top || at.media == "message/rfc822") {
            holder
        } else {
            return None;
        };
        top = false;
    }
    Some(at)
}

/// The octets a section names; `None` where the message has no such part.
fn octets<'a>(raw: &'a [u8], message: &Entity, section: &str) -> Option<alloc::borrow::Cow<'a, [u8]>> {
    let mut rest = section;
    let mut numbers = Vec::new();
    while rest.starts_with(|c: char| c.is_ascii_digit()) {
        let (n, tail) = rest.split_once('.').unwrap_or((rest, ""));
        numbers.push(n.parse().ok()?);
        rest = tail;
    }
    let at = part(message, &numbers)?;
    // HEADER and TEXT are a message's: the whole one's, or the one a part holds
    let own = |e: &'a [u8]| alloc::borrow::Cow::Borrowed(e);
    let held = || {
        if numbers.is_empty() {
            Some(message)
        } else if at.media == "message/rfc822" {
            at.parts.first()
        } else {
            None
        }
    };
    Some(match rest {
        "" if numbers.is_empty() => own(raw),
        "" => own(raw.get(at.body.clone())?),
        "MIME" if !numbers.is_empty() => own(raw.get(at.head.clone())?),
        "HEADER" => own(raw.get(held()?.head.clone())?),
        "TEXT" => own(raw.get(held()?.body.clone())?),
        _ => {
            let (not, list) = match (
                rest.strip_prefix("HEADER.FIELDS.NOT"),
                rest.strip_prefix("HEADER.FIELDS"),
            ) {
                (Some(l), _) => (true, l),
                (_, Some(l)) => (false, l),
                _ => return None,
            };
            let list = list.trim().strip_prefix('(')?.strip_suffix(')')?;
            let names: Vec<&str> = list.split_ascii_whitespace().map(|n| n.trim_matches('"')).collect();
            let mut out = Vec::new();
            for f in fields(raw, held()?.head.start).0 {
                if names.iter().any(|n| n.eq_ignore_ascii_case(&f.name)) != not {
                    out.extend_from_slice(raw.get(f.at.clone())?);
                }
            }
            out.extend_from_slice(b"\r\n");
            alloc::borrow::Cow::Owned(out)
        }
    })
}

/// A string or `NIL` (§4.3): quoted where it can be, else a literal.
fn put_string(out: &mut Vec<u8>, s: Option<&str>) {
    let Some(s) = s else {
        return put(out, "NIL");
    };
    if s.bytes().all(|b| (0x20..0x7F).contains(&b)) {
        out.push(b'"');
        for b in s.bytes() {
            if matches!(b, b'"' | b'\\') {
                out.push(b'\\');
            }
            out.push(b);
        }
        out.push(b'"');
    } else {
        put(out, &alloc::format!("{{{}}}\r\n{s}", s.len()));
    }
}

fn put_addresses(out: &mut Vec<u8>, list: Option<&str>) {
    let all = list.map(addresses).unwrap_or_default();
    if all.is_empty() {
        return put(out, "NIL");
    }
    out.push(b'(');
    for a in all {
        out.push(b'(');
        put_string(out, Some(a.name.as_str()).filter(|n| !n.is_empty()));
        put(out, " NIL ");
        put_string(out, Some(&a.mailbox));
        out.push(b' ');
        put_string(out, Some(&a.host));
        out.push(b')');
    }
    out.push(b')');
}

/// A message's envelope (§7.4.2): a sender or a reply address not said is the author's.
fn put_envelope(out: &mut Vec<u8>, raw: &[u8], e: &Entity) {
    let (head, _) = fields(raw, e.head.start);
    let f = |n: &str| field(&head, n);
    out.push(b'(');
    put_string(out, f("Date"));
    out.push(b' ');
    put_string(out, f("Subject"));
    for n in ["From", "Sender", "Reply-To", "To", "Cc", "Bcc"] {
        out.push(b' ');
        let own = f(n);
        put_addresses(
            out,
            if matches!(n, "Sender" | "Reply-To") {
                own.or(f("From"))
            } else {
                own
            },
        );
    }
    out.push(b' ');
    put_string(out, f("In-Reply-To"));
    out.push(b' ');
    put_string(out, f("Message-ID"));
    out.push(b')');
}

fn put_params(out: &mut Vec<u8>, params: &[(String, String)]) {
    if params.is_empty() {
        return put(out, "NIL");
    }
    for (n, (k, v)) in params.iter().enumerate() {
        out.push(if n == 0 { b'(' } else { b' ' });
        put_string(out, Some(&k.to_ascii_uppercase()));
        out.push(b' ');
        put_string(out, Some(v));
    }
    out.push(b')');
}

/// A part's structure (§7.4.2), with its extension data where `more`.
fn put_structure(out: &mut Vec<u8>, raw: &[u8], e: &Entity, more: bool) {
    let (kind, sub) = e.media.split_once('/').unwrap_or(("text", "plain"));
    let (kind, sub) = (kind.to_ascii_uppercase(), sub.to_ascii_uppercase());
    out.push(b'(');
    if e.multipart() {
        for p in &e.parts {
            put_structure(out, raw, p, more);
        }
        out.push(b' ');
        put_string(out, Some(&sub));
        if more {
            out.push(b' ');
            put_params(out, &e.params);
        }
    } else {
        let body = raw.get(e.body.clone()).unwrap_or_default();
        // a multipart without a part is one that cannot be read
        let (kind, sub) = if kind == "MULTIPART" {
            ("APPLICATION", "OCTET-STREAM")
        } else {
            (kind.as_str(), sub.as_str())
        };
        put_string(out, Some(kind));
        out.push(b' ');
        put_string(out, Some(sub));
        out.push(b' ');
        put_params(out, &e.params);
        for s in [&e.id, &e.description] {
            out.push(b' ');
            put_string(out, s.as_deref());
        }
        out.push(b' ');
        put_string(out, Some(&e.encoding.to_ascii_uppercase()));
        put(out, &alloc::format!(" {}", body.len()));
        let lines = body.iter().filter(|&&b| b == b'\n').count();
        if let Some(m) = e.parts.first() {
            out.push(b' ');
            put_envelope(out, raw, m);
            out.push(b' ');
            put_structure(out, raw, m, more);
            put(out, &alloc::format!(" {lines}"));
        } else if kind == "TEXT" {
            put(out, &alloc::format!(" {lines}"));
        }
        if more {
            // the body's MD5
            put(out, " NIL");
        }
    }
    if more {
        out.push(b' ');
        match &e.disposition {
            Some((d, params)) => {
                out.push(b'(');
                put_string(out, Some(d));
                out.push(b' ');
                put_params(out, params);
                out.push(b')');
            }
            None => put(out, "NIL"),
        }
        // the languages
        put(out, " NIL");
    }
    out.push(b')');
}
