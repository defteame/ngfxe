// SPDX-License-Identifier: MPL-2.0

//! The three servers by their RFCs' transcripts and the phones' measured commands; the bounds; the state.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::mailbox::Mailbox;
use ngfxe_emu_state::{load, save};
use ngfxe_media::mail::{Mail, Part, read};

use super::{
    BOX_MAX, BOX_OCTETS, INPUT_MAX, LINE_MAX, MAILBOX, MESSAGE_MAX, OUT_MAX, PORT_IMAP, PORT_POP3, PORT_SMTP, SECTION,
    SENT_MAX, Service, TO_MAX, YEAR_2000, flag,
};
use crate::tcp::{Conn, State};

/// Christmas 2026, 14:12:11, by the network's clock.
const NOW: u64 = 20_812 * 86_400 + 51_131;

fn part(content_type: &str, name: &str, data: &[u8]) -> Part {
    Part {
        content_type: String::from(content_type),
        name: String::from(name),
        content_id: String::new(),
        data: data.to_vec(),
    }
}

fn mail(subject: &str, parts: Vec<Part>) -> Mail {
    Mail {
        from: String::from("Ann Other <ann@example.org>"),
        subject: String::from(subject),
        parts,
        ..Mail::default()
    }
}

fn hello() -> Mail {
    mail("Lunch", alloc::vec![part("text/plain", "", b"At one?\n.\nAnn\n")])
}

/// A picture of 3,000 octets beside a text.
fn picture() -> Mail {
    let data: Vec<u8> = (0..3000u32).map(|i| (i * 7) as u8).collect();
    mail(
        "Picture",
        alloc::vec![
            part("text/plain", "", b"See this"),
            part("image/jpeg", "sun.jpg", &data)
        ],
    )
}

fn service(mails: &[Mail]) -> Service {
    let mut s = Service {
        clock: NOW,
        ..Service::default()
    };
    for m in mails {
        s.deliver(m).unwrap();
    }
    s
}

/// A phone's connection to a port of the service.
struct Line {
    i: usize,
    c: Conn,
}

impl Line {
    /// Connects and reads the greeting.
    fn new(s: &mut Service, i: usize, port: u16) -> (Line, String) {
        s.open(i, port);
        let mut l = Line {
            i,
            c: Conn {
                state: State::Established,
                lport: port,
                ..Conn::default()
            },
        };
        let greeting = l.say(s, "");
        (l, greeting)
    }

    fn send(&mut self, s: &mut Service, octets: &[u8]) -> Vec<u8> {
        self.c.recv.extend_from_slice(octets);
        let mut got = Vec::new();
        loop {
            s.serve(self.i, &mut self.c);
            if self.c.send.is_empty() {
                return got;
            }
            got.append(&mut self.c.send);
        }
    }

    fn say(&mut self, s: &mut Service, text: &str) -> String {
        String::from_utf8(self.send(s, text.as_bytes())).unwrap()
    }
}

fn pop3(s: &mut Service) -> Line {
    let mut l = Line::new(s, 0, PORT_POP3).0;
    l.say(s, "USER phone\r\n");
    assert!(l.say(s, "PASS phone\r\n").starts_with("+OK"));
    l
}

fn imap(s: &mut Service) -> Line {
    let mut l = Line::new(s, 1, PORT_IMAP).0;
    assert_eq!(l.say(s, "1 LOGIN phone phone\r\n"), "1 OK logged in\r\n");
    l
}

/// A whole send: the greeting, the extensions, a login, two recipients of whom one is the mailbox, a line that starts
/// with a dot, and the end.
#[test]
fn a_mail_is_sent_by_smtp() {
    let mut s = service(&[]);
    let (mut l, g) = Line::new(&mut s, 0, PORT_SMTP);
    assert_eq!(g, "220 mail.operator ESMTP ngfxe\r\n");
    assert_eq!(
        l.say(&mut s, "EHLO [10.64.1.5]\r\n"),
        "250-mail.operator\r\n250-SIZE 524288\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN CRAM-MD5\r\n"
    );
    assert_eq!(l.say(&mut s, "AUTH LOGIN\r\n"), "334 VXNlcm5hbWU6\r\n");
    assert_eq!(l.say(&mut s, "cGhvbmU=\r\n"), "334 UGFzc3dvcmQ6\r\n");
    assert_eq!(l.say(&mut s, "cGhvbmU=\r\n"), "235 2.7.0 logged in\r\n");
    assert_eq!(
        l.say(&mut s, "MAIL FROM:<phone@operator> SIZE=120\r\n"),
        "250 2.1.0 sender ok\r\n"
    );
    assert_eq!(l.say(&mut s, "DATA\r\n"), "503 5.5.1 RCPT first\r\n");
    assert_eq!(
        l.say(&mut s, "rcpt to: <bob@example.org>\r\n"),
        "250 2.1.5 recipient ok\r\n"
    );
    assert_eq!(
        l.say(&mut s, "RCPT TO:<phone@operator>\r\n"),
        "250 2.1.5 recipient ok\r\n"
    );
    assert_eq!(l.say(&mut s, "DATA\r\n"), "354 end with a line of one dot\r\n");
    let raw = "From: phone@operator\r\nTo: bob@example.org\r\nSubject: Hi\r\n\r\n.. two dots\r\n. one\r\n";
    // the message in two pieces, its end cut in the middle
    assert_eq!(l.say(&mut s, &alloc::format!("{raw}.")), "");
    assert_eq!(l.say(&mut s, "\r\n"), "250 2.0.0 taken as 1\r\n");
    assert_eq!(l.say(&mut s, "QUIT\r\n"), "221 2.0.0 mail.operator closes\r\n");
    assert!(l.c.fin_queued);
    let sent = s.take_sent();
    assert_eq!((sent.len(), s.sent.len(), s.inbox.len()), (1, 0, 1));
    assert_eq!(sent[0].from, MAILBOX);
    assert_eq!(sent[0].to, ["bob@example.org", MAILBOX]);
    assert_eq!(sent[0].date, NOW);
    let whole = "From: phone@operator\r\nTo: bob@example.org\r\nSubject: Hi\r\n\r\n. two dots\r\n one\r\n";
    assert_eq!(core::str::from_utf8(&sent[0].raw).unwrap(), whole);
    assert_eq!(s.inbox[0].raw, sent[0].raw);
    let notes = s.take_notes();
    assert!(
        notes.iter().any(|n| n
            == "the operator's mail service: the phone sent message 1 to bob@example.org, phone@operator: 1 part(s) \
                (text/plain), 76 octets"),
        "{notes:?}"
    );
}

/// The other logins, the refusals, and that no login's secret is traced.
#[test]
fn smtp_logins_and_refusals() {
    let mut s = service(&[]);
    let mut l = Line::new(&mut s, 0, PORT_SMTP).0;
    assert_eq!(l.say(&mut s, "HELO phone\r\n"), "250 mail.operator\r\n");
    assert!(l.say(&mut s, "AUTH CRAM-MD5\r\n").starts_with("334 PG5nZnhl"));
    assert_eq!(l.say(&mut s, "*\r\n"), "501 5.7.0 the login is given up\r\n");
    assert_eq!(l.say(&mut s, "AUTH DIGEST-MD5\r\n"), "504 5.5.4 no such login\r\n");
    assert_eq!(l.say(&mut s, "STARTTLS\r\n"), "502 5.5.1 no TLS here\r\n");
    assert_eq!(l.say(&mut s, "RCPT TO:<a@b.c>\r\n"), "503 5.5.1 MAIL first\r\n");
    assert_eq!(l.say(&mut s, "MAIL phone\r\n"), "501 5.5.4 MAIL FROM:<address>\r\n");
    assert!(
        l.say(&mut s, "MAIL FROM:<a@b.c> SIZE=524289\r\n")
            .starts_with("552 5.3.4")
    );
    assert_eq!(
        l.say(&mut s, "AUTH PLAIN AHBob25lAHNlY3JldA==\r\n"),
        "235 2.7.0 logged in\r\n"
    );
    assert_eq!(l.say(&mut s, "XYZ\r\n"), "500 5.5.1 no such command\r\n");
    assert_eq!(l.say(&mut s, "MAIL FROM:<>\r\n"), "250 2.1.0 sender ok\r\n");
    for _ in 0..TO_MAX {
        assert!(l.say(&mut s, "RCPT TO:<a@b.c>\r\n").starts_with("250"));
    }
    assert!(l.say(&mut s, "RCPT TO:<a@b.c>\r\n").starts_with("452 4.5.3"));
    let lines = s.take_lines();
    assert!(lines.iter().any(|t| t == "SMTP AUTH "), "{lines:?}");
    assert!(!lines.iter().any(|t| t.contains("AHBob25l")), "{lines:?}");
}

/// The mailbox by POP3: its listings, a mail's head, the whole with its dots stuffed, and that a mail marked goes at
/// `QUIT` and not before.
#[test]
fn the_mailbox_by_pop3() {
    let mut s = service(&[hello(), picture()]);
    let sizes = [s.inbox[0].raw.len(), s.inbox[1].raw.len()];
    let (mut l, g) = Line::new(&mut s, 0, PORT_POP3);
    assert_eq!(g, "+OK mail.operator ngfxe <1@mail.operator>\r\n");
    assert_eq!(l.say(&mut s, "STAT\r\n"), "-ERR log in first\r\n");
    assert_eq!(l.say(&mut s, "CAPA\r\n"), "+OK\r\nTOP\r\nUIDL\r\nUSER\r\n.\r\n");
    assert_eq!(l.say(&mut s, "USER phone\r\n"), "+OK a password\r\n");
    assert_eq!(l.say(&mut s, "PASS secret\r\n"), "+OK 2 message(s)\r\n");
    assert_eq!(
        l.say(&mut s, "STAT\r\n"),
        alloc::format!("+OK 2 {}\r\n", sizes[0] + sizes[1])
    );
    assert_eq!(
        l.say(&mut s, "LIST\r\n"),
        alloc::format!("+OK 2 message(s)\r\n1 {}\r\n2 {}\r\n.\r\n", sizes[0], sizes[1])
    );
    assert_eq!(l.say(&mut s, "UIDL\r\n"), "+OK 2 message(s)\r\n1 1\r\n2 2\r\n.\r\n");
    assert_eq!(l.say(&mut s, "UIDL 2\r\n"), "+OK 2 2\r\n");
    assert_eq!(l.say(&mut s, "LIST 3\r\n"), "-ERR no such message\r\n");
    let head = l.say(&mut s, "TOP 1 0\r\n");
    assert!(
        head.starts_with("+OK\r\nDate: Fri, 25 Dec 2026 14:12:11 +0000\r\n"),
        "{head}"
    );
    assert!(head.ends_with("\r\n\r\n.\r\n") && !head.contains("At one?"), "{head}");
    let two = l.say(&mut s, "TOP 1 2\r\n");
    assert!(two.ends_with("At one?\r\n..\r\n.\r\n"), "{two}");
    let whole = l.say(&mut s, "RETR 1\r\n");
    let body = whole
        .strip_prefix(&alloc::format!("+OK {} octets\r\n", sizes[0]))
        .unwrap();
    assert_eq!(
        body.strip_suffix(".\r\n")
            .unwrap()
            .replace("\r\n..", "\r\n.")
            .as_bytes(),
        s.inbox[0].raw
    );
    assert_eq!(s.n_fetched, 1);
    assert_eq!(l.say(&mut s, "DELE 1\r\n"), "+OK message 1 marked\r\n");
    assert_eq!(l.say(&mut s, "RETR 1\r\n"), "-ERR no such message\r\n");
    assert_eq!(l.say(&mut s, "RSET\r\n"), "+OK\r\n");
    assert_eq!(l.say(&mut s, "DELE 2\r\n"), "+OK message 2 marked\r\n");
    assert_eq!(s.inbox.len(), 2);
    assert_eq!(l.say(&mut s, "QUIT\r\n"), "+OK mail.operator closes\r\n");
    assert_eq!(s.inbox.iter().map(|h| h.uid).collect::<Vec<_>>(), [1]);
    assert!(!s.take_lines().iter().any(|t| t.contains("secret")));
}

/// The phone switched off and on: the mails of the later start have numbers past those of the earlier one, by IMAP4 and
/// by POP3, and so have their Message-IDs; the host and the log count each start's mails from 1.
#[test]
fn a_later_start_gives_no_number_again() {
    let start = |at: u64| {
        let mut s = Service::default();
        s.at(at);
        assert!(status(&mut s).contains(&alloc::format!("UIDNEXT {}", at - YEAR_2000)));
        s.at(at + 60); // the clock runs on: the next number stays until a mail comes
        assert_eq!([s.deliver(&hello()), s.deliver(&picture())], [Ok(1), Ok(2)]);
        let mut l = pop3(&mut s);
        let uidl = l.say(&mut s, "UIDL\r\n");
        l.say(&mut s, "RETR 2\r\n");
        let notes = s.take_notes().join("\n");
        assert!(
            notes.contains("message 2 for the phone from ann@example.org"),
            "{notes}"
        );
        assert!(notes.contains("the phone fetched message 2"), "{notes}");
        let ids: Vec<String> = s
            .inbox
            .iter()
            .map(|h| {
                String::from_utf8_lossy(&h.raw)
                    .lines()
                    .nth(1)
                    .map(String::from)
                    .unwrap()
            })
            .collect();
        assert_eq!(
            ids[1],
            alloc::format!("Message-ID: <{}.in@mail.operator>", s.inbox[1].uid)
        );
        let uids: Vec<u32> = s.inbox.iter().map(|h| h.uid).collect();
        assert_eq!(
            uidl,
            alloc::format!("+OK 2 message(s)\r\n1 {}\r\n2 {}\r\n.\r\n", uids[0], uids[1])
        );
        assert!(status(&mut s).contains(&alloc::format!("UIDNEXT {}", uids[1] + 1)));
        uids
    };
    let (first, later) = (start(NOW), start(NOW + 40));
    assert_eq!(first[0], (NOW - YEAR_2000) as u32);
    assert!(later[0] > first[1], "{first:?} {later:?}");
    // a clock from before 2000 leaves the numbers from 1
    let mut s = Service::default();
    s.at(5);
    s.deliver(&hello()).unwrap();
    assert_eq!(s.inbox[0].uid, 1);
}

/// What IMAP4 says of the folder's numbers.
fn status(s: &mut Service) -> String {
    let mut l = imap(s);
    l.say(s, "2 STATUS INBOX (UIDNEXT UIDVALIDITY)\r\n")
}

/// A connection lost before `QUIT` deletes nothing (RFC 1939 §6), and frees its slot.
#[test]
fn a_connection_lost_deletes_nothing() {
    let mut s = service(&[hello()]);
    let mut l = pop3(&mut s);
    l.say(&mut s, "DELE 1\r\n");
    s.settle(&core::array::from_fn(|_| Conn::default()));
    assert_eq!((s.inbox.len(), &s.sessions[0]), (1, &super::Session::default()));
}

/// The folder by IMAP4 as a phone reads it: the folders, the selection, the flags and envelopes, a mail's structure, a
/// part by pieces, the flags stored, and the mail expunged.
#[test]
fn the_folder_by_imap4() {
    let mut s = service(&[hello(), picture()]);
    let (mut l, g) = Line::new(&mut s, 1, PORT_IMAP);
    assert_eq!(g, "* OK mail.operator IMAP4rev1 ngfxe\r\n");
    assert_eq!(
        l.say(&mut s, "a1 CAPABILITY\r\n"),
        "* CAPABILITY IMAP4rev1\r\na1 OK done\r\n"
    );
    assert_eq!(l.say(&mut s, "a2 SELECT INBOX\r\n"), "a2 NO log in first\r\n");
    assert_eq!(
        l.say(&mut s, "a3 LOGIN \"phone\" \"p\\\"w\"\r\n"),
        "a3 OK logged in\r\n"
    );
    let inbox = "* LIST (\\Noinferiors) \"/\" \"INBOX\"\r\na4 OK done\r\n";
    assert_eq!(l.say(&mut s, "a4 LIST \"\" \"%\"\r\n"), inbox);
    assert_eq!(l.say(&mut s, "a4 LIST \"\" \"in*\"\r\n"), inbox);
    assert_eq!(l.say(&mut s, "a4 LIST \"\" \"INBOX/%\"\r\n"), "a4 OK done\r\n");
    assert_eq!(
        l.say(&mut s, "a4 LIST \"\" \"\"\r\n"),
        "* LIST (\\Noselect) \"/\" \"\"\r\na4 OK done\r\n"
    );
    assert_eq!(
        l.say(&mut s, "a5 SELECT inbox\r\n"),
        "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n* 2 EXISTS\r\n* 2 RECENT\r\n\
         * OK [UNSEEN 1] the first not seen\r\n\
         * OK [PERMANENTFLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)] what is kept\r\n\
         * OK [UIDVALIDITY 1] numbers hold\r\n* OK [UIDNEXT 3] the next number\r\n\
         a5 OK [READ-WRITE] done\r\n"
    );
    assert_eq!(
        l.say(&mut s, "a6 FETCH 1 (UID FLAGS INTERNALDATE ENVELOPE)\r\n"),
        "* 1 FETCH (UID 1 FLAGS (\\Recent) INTERNALDATE \"25-Dec-2026 14:12:11 +0000\" ENVELOPE \
         (\"Fri, 25 Dec 2026 14:12:11 +0000\" \"Lunch\" ((\"Ann Other\" NIL \"ann\" \"example.org\")) \
         ((\"Ann Other\" NIL \"ann\" \"example.org\")) ((\"Ann Other\" NIL \"ann\" \"example.org\")) \
         ((NIL NIL \"phone\" \"operator\")) NIL NIL NIL \"<1.in@mail.operator>\"))\r\na6 OK done\r\n"
    );
    let b = l.say(&mut s, "a7 UID FETCH 2:* (BODYSTRUCTURE)\r\n");
    assert!(
        b.starts_with("* 2 FETCH (UID 2 BODYSTRUCTURE ((\"TEXT\" \"PLAIN\" "),
        "{b}"
    );
    assert!(
        b.contains("(\"IMAGE\" \"JPEG\" (\"NAME\" \"sun.jpg\") NIL NIL \"BASE64\" "),
        "{b}"
    );
    assert!(b.contains("(\"attachment\" (\"FILENAME\" \"sun.jpg\"))"), "{b}");
    // the picture by pieces of 1,000 octets: together the part as it lies in the mail
    let want = {
        let m = read(&s.inbox[1].raw);
        m.parts[1].data.clone()
    };
    let mut got = Vec::new();
    for at in (0..).step_by(1000) {
        let a = l.say(&mut s, &alloc::format!("b UID FETCH 2 BODY.PEEK[2]<{at}.1000>\r\n"));
        let (head, rest) = a.split_once("}\r\n").unwrap();
        let n: usize = head
            .strip_prefix(&alloc::format!("* 2 FETCH (UID 2 BODY[2]<{at}> {{"))
            .unwrap()
            .parse()
            .unwrap();
        got.extend_from_slice(&rest.as_bytes()[..n]);
        assert_eq!(&rest[n..], ")\r\nb OK done\r\n");
        if n < 1000 {
            break;
        }
    }
    let text: String = String::from_utf8(got).unwrap().replace("\r\n", "");
    assert_eq!(unbase64(&text), want);
    // nothing looked at with PEEK is seen, though the service knows that the phone has it; a body read is, and the answer
    // says so
    assert_eq!(s.inbox[1].flags, flag::RECENT | flag::FETCHED);
    assert_eq!(
        l.say(&mut s, "c1 FETCH 1 BODY[TEXT]\r\n"),
        "* 1 FETCH (BODY[TEXT] {17}\r\nAt one?\r\n.\r\nAnn\r\n FLAGS (\\Seen \\Recent))\r\nc1 OK done\r\n"
    );
    assert_eq!(
        l.say(&mut s, "c2 FETCH 1 BODY.PEEK[HEADER.FIELDS (SUBJECT \"From\")]\r\n"),
        "* 1 FETCH (BODY[HEADER.FIELDS (SUBJECT \"FROM\")] {55}\r\n\
         From: \"Ann Other\" <ann@example.org>\r\nSubject: Lunch\r\n\r\n)\r\nc2 OK done\r\n"
    );
    assert_eq!(
        l.say(&mut s, "c3 UID STORE 1 +FLAGS (\\Deleted \\Answered)\r\n"),
        "* 1 FETCH (FLAGS (\\Seen \\Answered \\Deleted \\Recent) UID 1)\r\nc3 OK done\r\n"
    );
    assert_eq!(
        l.say(&mut s, "c4 STORE 1 -FLAGS.SILENT \\Answered\r\n"),
        "c4 OK done\r\n"
    );
    assert_eq!(l.say(&mut s, "c5 SEARCH DELETED\r\n"), "* SEARCH 1\r\nc5 OK done\r\n");
    assert_eq!(l.say(&mut s, "c6 EXPUNGE\r\n"), "* 1 EXPUNGE\r\nc6 OK done\r\n");
    assert_eq!(l.say(&mut s, "c7 UID SEARCH 1:*\r\n"), "* SEARCH 2\r\nc7 OK done\r\n");
    assert_eq!(l.say(&mut s, "c8 CLOSE\r\n"), "c8 OK done\r\n");
    assert_eq!(s.inbox[0].flags & flag::RECENT, 0);
    assert_eq!(l.say(&mut s, "c9 FETCH 1 FLAGS\r\n"), "c9 NO select a folder first\r\n");
    assert_eq!(
        l.say(&mut s, "d1 LOGOUT\r\n"),
        "* BYE mail.operator closes\r\nd1 OK done\r\n"
    );
    assert!(l.c.fin_queued);
}

fn unbase64(text: &str) -> Vec<u8> {
    let raw = alloc::format!("Content-Type: image/jpeg\r\nContent-Transfer-Encoding: base64\r\n\r\n{text}\r\n");
    read(raw.as_bytes()).parts[0].data.clone()
}

/// Literals: a synchronizing one is asked for once, one with a `+` is not, and a mail appended keeps its flags.
#[test]
fn imap4_literals() {
    let mut s = service(&[]);
    let mut l = Line::new(&mut s, 1, PORT_IMAP).0;
    assert_eq!(l.say(&mut s, "1 LOGIN {5}\r\n"), "+ go on\r\n");
    assert_eq!(l.say(&mut s, "pho"), "");
    assert_eq!(l.say(&mut s, "ne {4+}\r\na b\"\r\n"), "1 OK logged in\r\n");
    l.say(&mut s, "2 SELECT INBOX\r\n");
    let raw = "Subject: Draft\r\n\r\nText\r\n";
    assert_eq!(
        l.say(
            &mut s,
            &alloc::format!(
                "3 APPEND INBOX (\\Seen \\Draft) \"25-Dec-2026 14:00:00 +0000\" {{{}}}\r\n",
                raw.len()
            )
        ),
        "+ go on\r\n"
    );
    assert_eq!(
        l.say(&mut s, &alloc::format!("{raw}\r\n")),
        "* 1 EXISTS\r\n* 1 RECENT\r\n3 OK done\r\n"
    );
    assert_eq!(s.inbox[0].raw, raw.as_bytes());
    assert_eq!(s.inbox[0].flags, flag::SEEN | flag::DRAFT | flag::RECENT);
}

/// What came and went is told at `NOOP`; a folder opened to look is not changed.
#[test]
fn imap4_tells_the_changes() {
    let mut s = service(&[hello(), hello()]);
    let mut l = imap(&mut s);
    assert!(
        l.say(&mut s, "2 EXAMINE INBOX\r\n")
            .ends_with("2 OK [READ-ONLY] done\r\n")
    );
    s.deliver(&picture()).unwrap();
    let mut p = pop3(&mut s);
    p.say(&mut s, "DELE 1\r\n");
    p.say(&mut s, "QUIT\r\n");
    assert_eq!(
        l.say(&mut s, "3 NOOP\r\n"),
        "* 1 EXPUNGE\r\n* 2 EXISTS\r\n* 2 RECENT\r\n3 OK done\r\n"
    );
    assert_eq!(l.say(&mut s, "4 NOOP\r\n"), "4 OK done\r\n");
    l.say(&mut s, "5 FETCH 1:2 (RFC822)\r\n");
    assert!(s.inbox.iter().all(|h| h.flags & flag::SEEN == 0));
    assert_eq!(
        l.say(&mut s, "6 STORE 1 FLAGS (\\Seen)\r\n"),
        "6 NO the folder is open to look only\r\n"
    );
    assert_eq!(
        l.say(&mut s, "7 STATUS INBOX (MESSAGES UNSEEN UIDNEXT)\r\n"),
        "* STATUS \"INBOX\" (MESSAGES 2 UNSEEN 2 UIDNEXT 4)\r\n7 OK done\r\n"
    );
}

/// The searches: sets, flags, sizes, words, `NOT` and lists.
#[test]
fn imap4_searches() {
    let mut s = service(&[hello(), picture(), hello()]);
    let mut l = imap(&mut s);
    l.say(&mut s, "2 SELECT INBOX\r\n");
    l.say(&mut s, "3 STORE 3 +FLAGS.SILENT (\\Seen \\Flagged)\r\n");
    for (keys, found) in [
        ("ALL", " 1 2 3"),
        ("UNSEEN", " 1 2"),
        ("FLAGGED SEEN", " 3"),
        ("NOT FLAGGED", " 1 2"),
        ("SUBJECT lunch", " 1 3"),
        ("HEADER From \"ann other\" UNSEEN", " 1 2"),
        ("BODY \"at ONE\"", " 1 3"),
        ("TEXT picture", " 2"),
        ("(UNSEEN SUBJECT Lunch)", " 1"),
        ("LARGER 2000", " 2"),
        ("SMALLER 2000 2:3", " 3"),
        ("CHARSET UTF-8 UID 2:9", " 2 3"),
        ("SUBJECT nothing", ""),
    ] {
        let a = l.say(&mut s, &alloc::format!("x SEARCH {keys}\r\n"));
        assert_eq!(a, alloc::format!("* SEARCH{found}\r\nx OK done\r\n"), "{keys}");
    }
    assert_eq!(l.say(&mut s, "x SEARCH COLOUR red\r\n"), "x BAD no such search key\r\n");
    assert_eq!(l.say(&mut s, "x SEARCH NOT\r\n"), "x BAD a search key\r\n");
}

/// A mail in a mail, by its parts' numbers (RFC 3501 §6.4.5).
#[test]
fn imap4_parts_of_a_mail_in_a_mail() {
    let mut s = service(&[]);
    let raw = b"Content-Type: multipart/mixed; boundary=x\r\nSubject: outer\r\n\r\n--x\r\n\r\nfirst\r\n--x\r\n\
                Content-Type: message/rfc822\r\n\r\nSubject: inner\r\nContent-Type: multipart/mixed; boundary=y\r\n\r\n\
                --y\r\n\r\nin one\r\n--y\r\nContent-Type: text/html\r\n\r\n<p>in two\r\n--y--\r\n\r\n--x--\r\n";
    s.keep("a@b.c", raw.to_vec()).unwrap();
    let mut l = imap(&mut s);
    l.say(&mut s, "2 EXAMINE INBOX\r\n");
    for (section, want) in [
        ("1", Some("first")),
        (
            "2.HEADER",
            Some("Subject: inner\r\nContent-Type: multipart/mixed; boundary=y\r\n\r\n"),
        ),
        ("2.1", Some("in one")),
        ("2.2", Some("<p>in two")),
        ("2.2.MIME", Some("Content-Type: text/html\r\n\r\n")),
        ("2.HEADER.FIELDS (SUBJECT)", Some("Subject: inner\r\n\r\n")),
        ("HEADER.FIELDS.NOT (CONTENT-TYPE)", Some("Subject: outer\r\n\r\n")),
        ("3", None),
        ("1.HEADER", None),
        ("2.3", None),
    ] {
        let a = l.say(&mut s, &alloc::format!("x FETCH 1 BODY[{section}]\r\n"));
        let want = want.map_or(String::from("NIL"), |w| alloc::format!("{{{}}}\r\n{w}", w.len()));
        assert_eq!(a, alloc::format!("* 1 FETCH (BODY[{section}] {want})\r\nx OK done\r\n"));
    }
    let b = l.say(&mut s, "x FETCH 1 BODY\r\n");
    assert!(
        b.contains("(\"MESSAGE\" \"RFC822\" NIL NIL NIL \"7BIT\" ")
            && b.contains("(NIL \"inner\" NIL NIL NIL NIL NIL NIL NIL NIL) ((\"TEXT\" \"PLAIN\" "),
        "{b}"
    );
}

/// The bounds: a mailbox full, a mail too large, commands too long, literals too large, and a fetch asking for the same
/// octets over and over.
#[test]
fn the_bounds_hold() {
    let mut s = service(&[]);
    let big = |n: usize| {
        mail(
            "Big",
            alloc::vec![part("application/octet-stream", "b", &alloc::vec![7u8; n])],
        )
    };
    assert!(s.deliver(&big(MESSAGE_MAX)).unwrap_err().contains("at most"));
    let one = big(MESSAGE_MAX * 7 / 10);
    for _ in 0..8 {
        s.deliver(&one).unwrap();
    }
    let octets: usize = s.inbox.iter().map(|h| h.raw.len()).sum();
    assert_eq!(s.inbox.iter().map(|h| h.uid).collect::<Vec<_>>(), [5, 6, 7, 8]);
    assert!(octets <= BOX_OCTETS, "{octets}");
    let mut l = imap(&mut s);
    l.say(&mut s, "2 SELECT INBOX\r\n");
    let many = alloc::vec!["BODY[]"; 1000].join(" ");
    l.c.recv
        .extend_from_slice(alloc::format!("3 FETCH 1:* ({many})\r\n").as_bytes());
    s.serve(1, &mut l.c);
    assert!(s.sessions[1].out.len() <= OUT_MAX);
    let a = l.send(&mut s, b"");
    assert!(a.ends_with(b"3 NO too much for one fetch\r\n"));
    // literals past a message's octets
    let a = l.say(&mut s, &alloc::format!("4 APPEND INBOX {{{}}}\r\n", MESSAGE_MAX + 1));
    assert!(a.starts_with("* BYE") && l.c.fin_queued, "{a}");
    let mut l = Line::new(&mut s, 1, PORT_IMAP).0;
    let a = l.send(&mut s, &alloc::vec![b'a'; LINE_MAX + 1]);
    assert!(a.starts_with(b"* BYE"));
    let mut l = Line::new(&mut s, 0, PORT_POP3).0;
    assert_eq!(
        l.send(&mut s, &alloc::vec![b'a'; LINE_MAX + 1]),
        b"-ERR line too long\r\n"
    );

    let mut s = service(&[]);
    for _ in 0..=BOX_MAX {
        s.deliver(&hello()).unwrap();
    }
    assert_eq!(s.inbox.len(), BOX_MAX);
    // SMTP: a mail too large is refused at its end, and the next is taken
    let mut l = Line::new(&mut s, 2, PORT_SMTP).0;
    for round in 0..SENT_MAX + 2 {
        l.say(&mut s, "MAIL FROM:<a@b.c>\r\nRCPT TO:<d@e.f>\r\nDATA\r\n");
        if round == 0 {
            let line = [&[b'x'; 998][..], b"\r\n"].concat();
            for _ in 0..530 {
                assert!(l.send(&mut s, &line).is_empty());
                assert!(s.sessions[2].input.len() <= INPUT_MAX);
            }
        }
        let a = l.say(&mut s, "x\r\n.\r\n");
        assert!(a.starts_with(if round == 0 { "552 " } else { "250 " }), "{a}");
    }
    assert_eq!(
        s.sent.iter().map(|m| m.id).collect::<Vec<_>>(),
        (2..=SENT_MAX as u32 + 1).collect::<Vec<_>>()
    );
}

/// The numbers in the mailbox.
fn uids(s: &Service) -> Vec<u32> {
    s.inbox.iter().map(|h| h.uid).collect()
}

/// A full mailbox takes a new mail: the oldest the phone has fetched goes, by POP3 or by IMAP4, and one it hasn't only
/// where no other is left. A phone that sets the flags anew doesn't make a mail unfetched.
#[test]
fn a_full_mailbox_lets_the_fetched_go_first() {
    let mut s = service(&alloc::vec![hello(); BOX_MAX]);
    let mut l = pop3(&mut s);
    l.say(&mut s, "RETR 4\r\n");
    l.say(&mut s, "TOP 2 0\r\n"); // a header alone is no mail fetched
    let mut l = imap(&mut s);
    l.say(&mut s, "2 SELECT INBOX\r\n");
    l.say(&mut s, "3 FETCH 3 (BODY[])\r\n");
    l.say(&mut s, "4 STORE 3 FLAGS ()\r\n");
    let told = l.say(&mut s, "5 FETCH 3:4 (FLAGS)\r\n");
    assert_eq!(
        told, "* 3 FETCH (FLAGS (\\Recent))\r\n* 4 FETCH (FLAGS (\\Recent))\r\n5 OK done\r\n",
        "what was fetched is the service's own to know"
    );
    s.take_notes();
    s.deliver(&hello()).unwrap();
    assert_eq!(uids(&s)[..4], [1, 2, 4, 5]);
    s.deliver(&hello()).unwrap();
    assert_eq!(uids(&s)[..4], [1, 2, 5, 6]);
    s.deliver(&hello()).unwrap();
    assert_eq!((uids(&s)[..2].to_vec(), s.inbox.len()), (alloc::vec![2, 5], BOX_MAX));
    let notes = s.take_notes().join("\n");
    assert!(
        notes.contains("the mailbox is full: message 4, fetched, makes room"),
        "{notes}"
    );
    assert!(
        notes.contains("the mailbox is full: message 1, never fetched, makes room"),
        "{notes}"
    );
}

/// The mailbox kept over a start: the mails are back with their numbers, flags and dates, the phone finds them as it
/// left them, one it deleted stays gone, and a new one's number comes after theirs, whatever the clock says.
#[test]
fn the_mailbox_comes_back_after_a_start() {
    let mut s = Service::default();
    s.at(NOW);
    assert_eq!(
        s.take_box(),
        Some(Mailbox {
            next: (NOW - YEAR_2000) as u32,
            mails: Vec::new()
        })
    );
    for m in [hello(), picture(), hello()] {
        s.deliver(&m).unwrap();
    }
    let first = uids(&s);
    let mut kept = s.take_box().unwrap();
    assert_eq!(kept.mails.iter().map(|m| m.number).collect::<Vec<_>>(), first);
    assert!(kept.mails.iter().all(|m| m.message.is_some()));
    assert_eq!(s.take_box(), None, "told once");
    // the phone reads the second and deletes the third: the mails are told without their texts
    let mut l = imap(&mut s);
    l.say(&mut s, "2 SELECT INBOX\r\n");
    l.say(&mut s, "3 FETCH 2 (BODY[])\r\n");
    l.say(&mut s, "4 STORE 3 +FLAGS (\\Deleted)\r\n");
    l.say(&mut s, "5 EXPUNGE\r\n");
    let now = s.take_box().unwrap();
    assert_eq!((now.next, now.mails.len()), (first[2] + 1, 2));
    assert!(now.mails.iter().all(|m| m.message.is_none()));
    assert_eq!(
        now.mails[1].flags & (flag::SEEN | flag::FETCHED),
        flag::SEEN | flag::FETCHED
    );
    kept.mails.pop();
    for (k, n) in kept.mails.iter_mut().zip(&now.mails) {
        k.flags = n.flags;
    }
    // the later start, its clock set back
    let mut t = Service::default();
    t.at(NOW - 86_400);
    t.put_back(&kept).unwrap();
    assert_eq!(t.inbox, s.inbox);
    assert_eq!(t.deliver(&hello()), Ok(1), "this start's first");
    assert_eq!(uids(&t), [first[0], first[1], first[2] + 1]);
    let told = t.take_box().unwrap();
    assert_eq!(
        told.mails.iter().map(|m| m.message.is_some()).collect::<Vec<_>>(),
        [false, false, true],
        "the host has the others"
    );
    let mut l = pop3(&mut t);
    l.say(&mut t, "RETR 1\r\n");
    let notes = t.take_notes().join("\n");
    assert!(
        notes.contains("2 message(s) of earlier starts are back in the mailbox"),
        "{notes}"
    );
    assert!(
        notes.contains("the phone fetched a message of an earlier start"),
        "{notes}"
    );
    // a loaded service tells its host everything again
    let saved = save(SECTION.name, &mut t).unwrap();
    load(SECTION.name, &mut t, &saved).unwrap();
    assert!(t.take_box().unwrap().mails.iter().all(|m| m.message.is_some()));
}

/// A mailbox the service can't have held is refused whole, and so is one that comes too late.
#[test]
fn a_mailbox_none_could_have_held_is_refused() {
    let mut s = service(&alloc::vec![hello(); 3]);
    let kept = s.take_box().unwrap();
    assert!(s.put_back(&kept).unwrap_err().contains("in use"));
    type Fault = fn(&mut Mailbox);
    let faults: [Fault; 4] = [
        |k| k.mails.swap(0, 1),
        |k| k.mails[1].message = None,
        |k| k.mails[2].message = Some(alloc::vec![b'x'; MESSAGE_MAX + 1]),
        |k| {
            let last = k.mails[2].clone();
            for i in 0..BOX_MAX as u32 {
                k.mails.push(ngfxe_emu_core::mailbox::KeptMail {
                    number: 4 + i,
                    ..last.clone()
                });
            }
        },
    ];
    for fault in faults {
        let mut k = kept.clone();
        fault(&mut k);
        let mut t = service(&[]);
        assert!(t.put_back(&k).is_err());
        assert_eq!((t.inbox.len(), t.next_uid), (0, 1));
        assert_eq!(t.put_back(&kept), Ok(()));
    }
}

/// Commands sent ahead are answered in order, and a phone that reads slowly gets every octet.
#[test]
fn commands_ahead_and_a_slow_reader() {
    let mut s = service(&[picture()]);
    let whole = {
        let mut l = pop3(&mut s);
        l.send(&mut s, b"RETR 1\r\n")
    };
    let mut l = pop3(&mut s);
    l.c.recv.extend_from_slice("RETR 1\r\n".repeat(40).as_bytes());
    let mut got = Vec::new();
    loop {
        s.serve(0, &mut l.c);
        assert!(l.c.send.len() <= super::FEED);
        if l.c.send.is_empty() {
            break;
        }
        let k = l.c.send.len().min(700);
        got.extend(l.c.send.drain(..k));
    }
    assert_eq!(got, whole.repeat(40));
}

/// Any octets on any port: no panic, and the session's buffers within their bounds.
#[test]
fn any_octets_are_borne() {
    let words: [&[u8]; 24] = [
        b"a ",
        b"FETCH ",
        b"UID ",
        b"1:* ",
        b"(",
        b")",
        b"BODY[",
        b"]",
        b"<0.9>",
        b"{3}\r\n",
        b"{3+}\r\n",
        b"\"",
        b"\\",
        b"\r\n",
        b"\n",
        b"SEARCH ",
        b"STORE ",
        b"+FLAGS ",
        b"RETR 1",
        b"TOP 1 ",
        b"MAIL FROM:<",
        b">",
        b"\0\xFF",
        b"NOT ",
    ];
    let mut x = 1u32;
    for port in [PORT_SMTP, PORT_POP3, PORT_IMAP] {
        let mut s = service(&[picture()]);
        let mut l = Line::new(&mut s, 0, port).0;
        l.send(
            &mut s,
            b"1 LOGIN a b\r\n2 SELECT INBOX\r\nUSER a\r\nPASS b\r\nMAIL FROM:<>\r\n",
        );
        for _ in 0..20_000 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            l.send(&mut s, words[(x >> 16) as usize % words.len()]);
            if l.c.fin_queued {
                l = Line::new(&mut s, 0, port).0;
                l.send(&mut s, b"1 LOGIN a b\r\n2 SELECT INBOX\r\nUSER a\r\nPASS b\r\n");
            }
        }
        assert!(s.inbox.len() <= BOX_MAX);
    }
}

/// The section round-trips in the middle of a mail coming, a command half sent and an answer half read, and the loaded
/// service goes on as the saved one does.
#[test]
fn the_state_round_trips() {
    let mut s = service(&[hello(), picture()]);
    let mut a = Line::new(&mut s, 0, PORT_SMTP).0;
    a.say(
        &mut s,
        "MAIL FROM:<>\r\nRCPT TO:<phone@operator>\r\nDATA\r\nSubject: x\r\n\r\nhal",
    );
    let mut b = pop3_at(&mut s, 2);
    b.say(&mut s, "DELE 1\r\nRETR");
    let mut c = imap(&mut s);
    c.say(&mut s, "2 SELECT INBOX\r\n3 LOGIN {9}\r\n");
    let mut d = pop3_at(&mut s, 3);
    d.c.recv.extend_from_slice(b"RETR 2\r\nRETR 2\r\nRETR 2\r\n");
    s.serve(3, &mut d.c);
    assert!(!s.sessions[3].out.is_empty() && s.sessions[1].asked == 1 && s.sessions[2].gone == [1]);
    s.take_notes();
    s.take_lines();
    let saved = save(SECTION.name, &mut s).unwrap();
    let mut t = service(&[]);
    load(SECTION.name, &mut t, &saved).unwrap();
    assert_eq!(t, s);
    for x in [&mut s, &mut t] {
        let mut a = Line { i: 0, c: a.c.clone() };
        assert_eq!(a.say(x, "f\r\n.\r\n"), "250 2.0.0 taken as 1\r\n");
        let mut b = Line { i: 2, c: b.c.clone() };
        assert!(b.say(x, " 1\r\nQUIT\r\n").starts_with("-ERR no such message\r\n+OK"));
        assert_eq!(x.inbox.iter().map(|h| h.uid).collect::<Vec<_>>(), [2, 3]);
    }
    assert_eq!(t, s);
    // a list past its bound is refused before it is read
    s.sessions[0].to = alloc::vec![String::new(); TO_MAX + 1];
    assert!(save(SECTION.name, &mut s).is_err());
}

fn pop3_at(s: &mut Service, i: usize) -> Line {
    let mut l = Line::new(s, i, PORT_POP3).0;
    l.say(s, "USER phone\r\nPASS phone\r\n");
    l
}
