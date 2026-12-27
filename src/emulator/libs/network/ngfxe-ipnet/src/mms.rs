// SPDX-License-Identifier: MPL-2.0

//! The operator's MMSC, a deterministic store and forward at [`URL`]. The measured phones reach it \[C:run\] by HTTP
//! through the proxy (6220, 3220, 5140) or by WSP through the WAP gateway (6610i, 7250i).
//!
//! | The phone | The MMSC |
//! |---|---|
//! | POSTs `m-send-req` (MMS 1.0) | keeps it for the host ([`Mmsc::take_sent`]), answers `m-send-conf`; echoes it back with [`Mmsc::echo`] |
//! | asks for a delivery report in an `m-send-req` | the network pushes it an `m-delivery-ind` from each recipient with a number, [`REPORT_DELAY_S`] later |
//! | — | keeps a message from the host ([`Mmsc::deliver`]); the network pushes its `m-notification-ind` by SMS (WAP Push, MMS user agent application id 4) |
//! | loses the notification while it starts | sends it once more ([`Mmsc::again`]) |
//! | GETs `X-Mms-Content-Location` | answers `m-retrieve-conf` |
//! | POSTs `m-notifyresp-ind` or `m-acknowledge-ind` | drops the message (Deferred keeps it) |
//!
//! A message for the phone without SMIL, an echo included, gets a SMIL part (a slide for each picture or video, its
//! text below it, its sound with it) and goes as `multipart.related`, which the 6220, 3220 and 5140 send and every
//! measured phone takes.
//!
//! **Delivery reports.** A message from the phone has reached its recipients once the MMSC has it, as a text has: the
//! host shows it, and nobody there can refuse it. So each report says Retrieved, with the time the message was taken. A
//! recipient with an e-mail address sends none: mail has no such answer, and the 7610's and 6600's user guides say so
//! too. A report has no answer from the phone (WAP-209 §6.5) and goes once: one for a phone that is off waits until its
//! first minute on the network is over ([`Mmsc::hold_reports`]). The phone's own word on a message it got
//! (`X-Mms-Report-Allowed`, *Deny report sending*) changes nothing here, as no sender asks for one.
//!
//! **A message's number** ([`Message::id`]) names it to the phone, in its transaction, its address and its `Message-ID`.
//! It is never given twice, not after another start of the phone either: a phone keeps the names of what it had, and
//! doesn't fetch a message with one of them again (5140, 6220, 6610i, 7250i, 3100 \[C:run\]). So the numbers begin at
//! the clock given for the run ([`Mmsc::clock_given`]); a run without one, each the same, counts from 1. The log and the
//! host count the messages of this start from 1.
//!
//! **State**: the section `net.mms` ([`SECTION`]), beside `net.ip` only on a GPRS cell with the operator's internet on.
//! No host access, no randomness.

mod state;

pub use state::{SECTION, STATE_VERSION};
#[cfg(test)]
mod tests;

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::mms as pdu;
pub use ngfxe_media::mms::Part;
use ngfxe_media::{Hint, length_ms, sniff};

use ngfxe_transcode::image::{self, Format, Formats, Image, Policy};

use crate::gate;

/// Seconds from 1970-01-01 to 2000-01-01, both 00:00 UTC.
const YEAR_2000: u64 = 946_684_800;
/// The MMSC's host name (in [`crate::dns::ZONE`]).
pub const HOST: &str = "mms.operator";
/// The MMSC's address in the MMS settings (client provisioning `w4` `ADDR`, OTA `MMSURL`) \[C:run\].
pub const URL: &str = "http://mms.operator/";
/// Most messages kept for the phone \[S\].
pub const INBOX_MAX: usize = 8;
/// Most sent messages kept until the host takes them (at every stop) \[S\].
pub const SENT_MAX: usize = 8;
/// Most notifications waiting.
pub const PUSH_MAX: usize = INBOX_MAX;
/// Largest notification, octets.
pub const PUSH_PDU_MAX: usize = 1_024;
/// Largest message, octets of part data \[S\]: three times the most a measured phone takes (6220: 63.5 KB, not 107 KB;
/// 6610i: 37.6 KB, not 63.5 KB; the manuals say 100 kB).
pub const MESSAGE_MAX: usize = 300 * 1024;
/// Most parts in a message \[S\].
pub const PARTS_MAX: usize = 16;
/// Longest address, subject, name or content type, octets \[S\].
pub const TEXT_MAX: usize = 256;
/// Most recipients \[S\].
pub const TO_MAX: usize = 8;
/// A notification's relative `X-Mms-Expiry`, seconds \[S\].
pub const EXPIRY_S: u32 = 7 * 86_400;
/// Sender of an echo when the phone named no recipient.
pub const ECHO_FROM: &str = "+15550100";
/// Seconds from a send to its echo's notification \[S\], so the person can leave the editor: with the editor or a menu
/// open the 6220 defers the fetch (04.08: about six minutes) or refuses it (06.34); at the idle screen every measured
/// phone fetches at once \[C:run\].
pub const ECHO_DELAY_S: u64 = 60;
/// Seconds from a send to its delivery reports \[S\]: the phone knows a report by the `Message-ID` its `m-send-conf`
/// gives, so that has to be there first.
pub const REPORT_DELAY_S: u64 = 10;
/// How the MMSC adapts a picture from the host \[S\]: GIF, JPEG, PNG or WBMP passes when it fits, else it is brought
/// within 160 × 120 and 30,000 octets, which every measured phone draws (6610i: 37.6 KB message taken, 63.5 KB
/// refused; 6220: 63.5 KB taken \[C:run\]).
pub const PICTURE: Policy = Policy {
    formats: Formats::ALL,
    max_w: 160,
    max_h: 120,
    max_bytes: 30_000,
    two_tone: false,
};

/// A multimedia message, sent by the phone or kept for it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Message {
    /// Its number, never given twice; for the host ([`Mmsc::take_sent`]) which of this start's it is, from 1.
    pub id: u32,
    /// Sender: a number (`+15551234`) or an e-mail address; empty for the phone.
    pub from: String,
    /// Recipients' addresses.
    pub to: Vec<String>,
    /// The subject.
    pub subject: String,
    /// When the MMSC took it, by the network's clock ([`Mmsc::clock`]).
    pub date: u64,
    /// The parts, in order.
    pub parts: Vec<Part>,
}

impl Message {
    /// Total octets of the parts' data.
    #[must_use]
    pub fn octets(&self) -> usize {
        self.parts.iter().map(|p| p.data.len()).sum()
    }

    /// The parts' media types, comma-separated, for log lines.
    #[must_use]
    pub fn types(&self) -> String {
        let t: Vec<String> = self.parts.iter().map(Part::media).collect();
        t.join(", ")
    }
}

/// A message kept for the phone.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Waiting {
    /// The message.
    pub msg: Message,
    /// Times the phone fetched it.
    pub fetched: u32,
}

/// A message the phone would not take, as the phone itself said.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Refused {
    /// The message's number.
    pub id: u32,
    /// Its parts' octets.
    pub octets: u32,
    /// The phone did not know what it was asked to fetch (Unrecognised), where it otherwise rejected the message.
    pub unknown: bool,
}

/// A notification or a delivery report waiting for the network.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Push {
    /// Due time by the network's clock; [`ECHO_DELAY_S`] after the send for an echo, [`REPORT_DELAY_S`] for a delivery
    /// report, later for one that goes again ([`Mmsc::again`]) or waits ([`Mmsc::hold_reports`]).
    pub due: u64,
    /// The `m-notification-ind`, or the `m-delivery-ind`.
    pub pdu: Vec<u8>,
}

/// The operator's MMSC.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Mmsc {
    /// Send each message the phone sends back to it (a test of both directions).
    pub echo: bool,
    /// The next message's number; 0 until the first.
    pub next_id: u32,
    /// Messages for the phone, oldest first.
    pub inbox: Vec<Waiting>,
    /// Messages the phone sent, oldest first, until the host takes them.
    pub sent: Vec<Message>,
    /// Notifications and delivery reports for the network to push, oldest first.
    pub pushes: Vec<Push>,
    /// Messages taken for the phone.
    pub n_in: u32,
    /// Messages the phone sent.
    pub n_sent: u32,
    /// Fetches answered.
    pub n_fetched: u32,
    /// Messages the phone reported retrieved (or acknowledged).
    pub n_retrieved: u32,
    /// Messages the phone rejected (or did not recognise).
    pub n_rejected: u32,
    /// The network's clock, seconds since 1970-01-01 (wiring, not state: the network sets it before each call).
    pub clock: u64,
    /// [`Mmsc::clock`] was given for the run, so another start of the phone has a later one (wiring, as the clock).
    pub clock_given: bool,
    /// Messages the phone would not take, until the host is told (not state: told at the stop that follows).
    pub refused: Vec<Refused>,
    /// Log lines for the host, taken by the network (not state).
    pub notes: Vec<String>,
}

/// A media type's file name extension, for a part with no name.
fn extension(media: &str) -> &'static str {
    match media {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/png" => "png",
        "image/vnd.wap.wbmp" => "wbmp",
        "image/bmp" => "bmp",
        "audio/amr" => "amr",
        "audio/amr-wb" => "awb",
        "audio/midi" | "audio/mid" | "audio/sp-midi" => "mid",
        "audio/mpeg" => "mp3",
        "video/3gpp" => "3gp",
        "video/mp4" => "mp4",
        "text/plain" => "txt",
        pdu::SMIL => "smil",
        _ => "bin",
    }
}

/// How long a slide is shown, ms, unless its sound or video plays longer \[S\].
const SLIDE_MS: u32 = 8_000;

/// How long a part plays, by its octets.
fn plays_ms(p: &Part) -> u32 {
    let kind = sniff(&p.data, Hint::name(&p.name)).kind;
    length_ms(&p.data, kind).unwrap_or(0)
}

/// The slides of a message without a presentation, as SMIL's `par` elements: each takes the next picture or video, the
/// next text and the next sound, until all are shown. A video has a sound of its own, so a slide with one takes no
/// other (the MMS conformance document's rule for one slide). A slide lasts as long as what plays on it.
fn slides(parts: &[Part]) -> String {
    let of = |kinds: &'static [&'static str]| {
        parts
            .iter()
            .filter(move |p| kinds.iter().any(|k| p.media().starts_with(k)))
    };
    let (mut seen, mut texts, mut sounds) = (
        of(&["image/", "video/"]),
        of(&["text/plain"]),
        of(&["audio/"]).peekable(),
    );
    let mut out = String::new();
    loop {
        let (picture, text) = (seen.next(), texts.next());
        let video = picture.is_some_and(|p| p.media().starts_with("video/"));
        let sound = if video { None } else { sounds.next() };
        // a message of other parts alone has one empty slide
        if picture.is_none() && text.is_none() && sound.is_none() && !out.is_empty() {
            return out;
        }
        let mut body = String::new();
        if let Some(p) = picture {
            let tag = if video { "video" } else { "img" };
            body.push_str(&alloc::format!(
                "<{tag} src=\"cid:{}\" region=\"Image\"/>",
                p.content_id
            ));
        }
        if let Some(p) = text {
            body.push_str(&alloc::format!("<text src=\"cid:{}\" region=\"Text\"/>", p.content_id));
        }
        if let Some(p) = sound {
            body.push_str(&alloc::format!("<audio src=\"cid:{}\"/>", p.content_id));
        }
        let played = if video { picture } else { sound };
        let dur = played.map_or(0, plays_ms).max(SLIDE_MS);
        out.push_str(&alloc::format!("<par dur=\"{dur}ms\">{body}</par>"));
    }
}

/// The parts as the phone gets them: each named and given a `Content-ID`, with a SMIL part first if there is none (its
/// [`slides`], picture above text: the regions of the 6220's own messages \[C:run\]).
fn for_phone(mut parts: Vec<Part>) -> Vec<Part> {
    for (i, p) in parts.iter_mut().enumerate() {
        if p.name.is_empty() {
            p.name = alloc::format!("part{}.{}", i + 1, extension(&p.media()));
        }
        if p.content_id.is_empty() {
            p.content_id = alloc::format!("p{}", i + 1);
        }
    }
    if parts.iter().any(|p| p.media() == pdu::SMIL) {
        return parts;
    }
    let body = slides(&parts);
    let smil = alloc::format!(
        "<smil><head><layout><root-layout width=\"122\" height=\"96\"/><region id=\"Image\" width=\"100%\" \
         height=\"67%\" left=\"0%\" top=\"0%\" fit=\"meet\"/><region id=\"Text\" width=\"100%\" height=\"33%\" \
         left=\"0%\" top=\"67%\" fit=\"scroll\"/></layout></head><body>{body}</body></smil>"
    );
    let mut out = alloc::vec![Part {
        content_type: alloc::format!("{}; charset=utf-8", pdu::SMIL),
        name: String::from("mms.smil"),
        content_id: String::from("smil"),
        data: smil.into_bytes(),
    }];
    out.extend(parts);
    out
}

/// The pixels of a binary PPM (Netpbm `P6`, 8-bit samples), as `ngfxe-scenarios` writes; `None` for anything else.
fn ppm(b: &[u8]) -> Option<Image> {
    let mut fields = Vec::new();
    let mut k = 2usize;
    if b.get(..2) != Some(b"P6") {
        return None;
    }
    while fields.len() < 3 {
        while b.get(k).is_some_and(u8::is_ascii_whitespace) {
            k += 1;
        }
        if b.get(k) == Some(&b'#') {
            while b.get(k).is_some_and(|&c| c != b'\n') {
                k += 1;
            }
            continue;
        }
        let s = k;
        while b.get(k).is_some_and(u8::is_ascii_digit) {
            k += 1;
        }
        fields.push(core::str::from_utf8(b.get(s..k)?).ok()?.parse::<u32>().ok()?);
    }
    let (w, h, max) = (fields[0], fields[1], fields[2]);
    if w == 0 || h == 0 || max == 0 || max > 255 || u64::from(w) * u64::from(h) > u64::from(image::MAX_PX) {
        return None;
    }
    let px = b.get(k + 1..k + 1 + (w * h * 3) as usize)?;
    let mut img = Image::new(w, h);
    for (o, c) in img.px.iter_mut().zip(px.chunks_exact(3)) {
        *o = [c[0], c[1], c[2], 255];
    }
    Some(img)
}

/// A picture from the host fitted to [`PICTURE`]: passed when it fits, else scaled and re-encoded (a PPM as JPEG).
/// `Err` when the MMSC cannot read it.
fn fit_picture(p: Part) -> Result<Part, String> {
    let out = match ppm(&p.data) {
        Some(img) => {
            let (w, h) = image::fit(img.w, img.h, PICTURE.max_w, PICTURE.max_h);
            let s = image::scale(&img, w, h);
            let mut q = 80u8;
            loop {
                let b = image::jpeg::encode(&s, q);
                if b.len() <= PICTURE.max_bytes || q <= 20 {
                    break image::Out {
                        format: Format::Jpeg,
                        bytes: b,
                        w,
                        h,
                        passed: false,
                    };
                }
                q -= 20;
            }
        }
        None => image::adapt(&p.data, &PICTURE).ok_or_else(|| {
            alloc::format!(
                "{}: not a picture the MMSC reads (GIF, PNG, JPEG, WBMP, or a binary PPM)",
                if p.name.is_empty() {
                    "a picture"
                } else {
                    p.name.as_str()
                }
            )
        })?,
    };
    if out.passed {
        return Ok(p);
    }
    let ext = extension(out.format.content_type());
    let stem = p.name.rsplit_once('.').map_or(p.name.as_str(), |(s, _)| s);
    Ok(Part {
        content_type: String::from(out.format.content_type()),
        name: if stem.is_empty() {
            String::new()
        } else {
            alloc::format!("{stem}.{ext}")
        },
        content_id: p.content_id,
        data: out.bytes,
    })
}

/// The transaction id of message `id`'s notification, which the phone's `m-notifyresp-ind` names.
fn tid_of(id: u32) -> String {
    alloc::format!("mms{id}")
}

/// Message `id`'s `Message-ID`, by which the phone knows a delivery report on it.
fn message_id(id: u32) -> String {
    alloc::format!("{id}@{HOST}")
}

/// Message `id`'s address at the MMSC (its notification's `X-Mms-Content-Location`).
#[must_use]
pub fn location(id: u32) -> String {
    alloc::format!("{URL}m/{id}")
}

impl Push {
    /// Whether it is a delivery report.
    fn reports(&self) -> bool {
        pdu::kind(&self.pdu) == Some(pdu::ty::DELIVERY_IND)
    }

    /// Whether it is of message `id`.
    fn names(&self, id: u32) -> bool {
        pdu::read(&self.pdu, PARTS_MAX).is_some_and(|n| n.tid == tid_of(id))
    }
}

impl Mmsc {
    /// The number of the message taken now. The first is 1, or with a clock given that clock's seconds since 2000: past
    /// all those of an earlier start, which counted on by one a message from an earlier second.
    fn number(&mut self) -> u32 {
        if self.next_id == 0 && self.clock_given {
            self.next_id = u32::try_from(self.clock.saturating_sub(YEAR_2000)).unwrap_or(1);
        }
        let id = self.next_id.max(1);
        self.next_id = id.wrapping_add(1);
        id
    }

    /// Which message of this start the one numbered `id` is, from 1, both ways together.
    fn order(&self, id: u32) -> u32 {
        // the numbers of a start follow one another, and the next is `next_id`
        let taken = self.n_in.wrapping_add(self.n_sent);
        taken.wrapping_sub(self.next_id.wrapping_sub(id)).wrapping_add(1)
    }

    fn note(&mut self, f: core::fmt::Arguments<'_>) {
        self.notes.push(alloc::format!("{f}"));
    }

    /// The notes since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// Keeps a message from `from` for the phone, its pictures fitted ([`PICTURE`]), and queues its notification;
    /// returns which of this start's it is, from 1.
    ///
    /// # Errors
    ///
    /// Why it was refused: no part, too many parts, too large, a text too long, a picture the MMSC cannot read, or the
    /// MMSC full.
    pub fn deliver(&mut self, from: &str, subject: &str, parts: Vec<Part>) -> Result<u32, String> {
        self.deliver_as(from, subject, parts, true, 0)
    }

    /// [`Mmsc::deliver`], fitting pictures only when `fit` (an echo's go as sent), the notification due `delay`
    /// seconds from now.
    fn deliver_as(
        &mut self,
        from: &str,
        subject: &str,
        parts: Vec<Part>,
        fit: bool,
        delay: u64,
    ) -> Result<u32, String> {
        if parts.is_empty() {
            return Err(String::from("a message needs a part"));
        }
        if parts.len() > PARTS_MAX - 1 {
            return Err(alloc::format!("a message takes {} parts at most", PARTS_MAX - 1));
        }
        let octets: usize = parts.iter().map(|p| p.data.len()).sum();
        if octets > MESSAGE_MAX - 4_096 {
            return Err(alloc::format!(
                "a message of {octets} octets: the MMSC takes {} at most",
                MESSAGE_MAX - 4_096
            ));
        }
        let long = |s: &str| s.len() > TEXT_MAX;
        if long(from)
            || long(subject)
            || parts
                .iter()
                .any(|p| long(&p.content_type) || long(&p.name) || long(&p.content_id))
        {
            return Err(alloc::format!("an address, subject or name past {TEXT_MAX} octets"));
        }
        if self.inbox.len() >= INBOX_MAX {
            // drop the oldest message the phone has fetched; refuse if there is none
            match self.inbox.iter().position(|w| w.fetched > 0) {
                Some(i) => {
                    let w = self.inbox.remove(i);
                    self.note(format_args!(
                        "the MMSC: message {} dropped to make room (fetched, never answered)",
                        self.order(w.msg.id)
                    ));
                }
                None => return Err(alloc::format!("the MMSC holds {INBOX_MAX} messages for the phone")),
            }
        }
        if !self.room_for_a_notification() {
            return Err(String::from("the MMSC's notification queue is full"));
        }
        // an echo's pictures came from the phone and fit it
        let parts = parts
            .into_iter()
            .map(|p| {
                if p.media().starts_with("image/") && fit {
                    fit_picture(p)
                } else {
                    Ok(p)
                }
            })
            .collect::<Result<Vec<Part>, String>>()?;
        let id = self.number();
        self.n_in = self.n_in.wrapping_add(1);
        let msg = Message {
            id,
            from: String::from(from),
            to: Vec::new(),
            subject: String::from(subject),
            date: self.clock,
            parts: for_phone(parts),
        };
        let (pdu, size) = self.notification(&msg);
        let when = if delay == 0 {
            String::new()
        } else {
            alloc::format!(" in {delay} s")
        };
        let nth = self.order(id);
        self.note(format_args!(
            "the MMSC: message {nth} for the phone from {}: {} part(s) ({}), {size} octets; its notification queued for SMS{when}",
            if from.is_empty() { "the network" } else { from },
            msg.parts.len(),
            msg.types()
        ));
        self.inbox.push(Waiting { msg, fetched: 0 });
        self.pushes.push(Push {
            due: self.clock.saturating_add(delay),
            pdu,
        });
        Ok(nth)
    }

    /// Takes up to `room` notifications and delivery reports that are due, oldest first; no report while the phone is
    /// off (`on`), so that one waits here ([`Mmsc::hold_reports`]).
    pub fn take_pushes(&mut self, room: usize, on: bool) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.pushes.len() && out.len() < room {
            if self.pushes[i].due <= self.clock && (on || !self.pushes[i].reports()) {
                out.push(self.pushes.remove(i).pdu);
            } else {
                i += 1;
            }
        }
        out
    }

    /// The phone took a notification that begins with `start`, and may lose it: it goes once more `delay` seconds from
    /// now, unless the phone answers it before that, by a fetch or by any status (Deferred too). Nothing for a message
    /// it has fetched, or one whose notification waits already.
    pub fn again(&mut self, start: &[u8], delay: u64) {
        let of = |w: &Waiting| (w.fetched == 0).then(|| self.notification(&w.msg).0);
        let Some(pdu) = self.inbox.iter().filter_map(of).find(|n| n.starts_with(start)) else {
            return;
        };
        if self.pushes.iter().all(|p| p.pdu != pdu) && self.room_for_a_notification() {
            let due = self.clock.saturating_add(delay);
            self.pushes.push(Push { due, pdu });
        }
    }

    /// Whether the queue takes a notification. One goes before a delivery report: where the queue is full, the newest
    /// report makes room.
    fn room_for_a_notification(&mut self) -> bool {
        if self.pushes.len() < PUSH_MAX {
            return true;
        }
        let Some(i) = self.pushes.iter().rposition(Push::reports) else {
            return false;
        };
        self.pushes.remove(i);
        self.note(format_args!(
            "the MMSC: a delivery report dropped to make room for a notification"
        ));
        true
    }

    /// The phone may lose what comes in the next `for_s` seconds, and says nothing on a delivery report it took: those
    /// waiting go after them, once.
    pub fn hold_reports(&mut self, for_s: u64) {
        let until = self.clock.saturating_add(for_s);
        for p in self.pushes.iter_mut().filter(|p| p.reports()) {
            p.due = p.due.max(until);
        }
    }

    /// The phone answered message `id`'s notification: it goes no more.
    fn answered(&mut self, id: u32) {
        self.pushes.retain(|p| !p.names(id));
    }

    /// Queues the delivery reports on message `id` to `to`, which the phone asked for: each recipient with a number has
    /// taken it now.
    fn report(&mut self, id: u32, to: &[String]) {
        let nth = self.order(id);
        for to in to {
            if to.contains('@') {
                self.note(format_args!(
                    "the MMSC: no delivery report on message {nth} from {to}: an e-mail address sends none"
                ));
            } else if self.pushes.len() >= PUSH_MAX {
                self.note(format_args!(
                    "the MMSC: no delivery report on message {nth} from {to}: the notification queue is full"
                ));
            } else {
                self.pushes.push(Push {
                    due: self.clock.saturating_add(REPORT_DELAY_S),
                    pdu: pdu::delivery(&message_id(id), to, self.clock, pdu::status::RETRIEVED),
                });
                self.note(format_args!(
                    "the MMSC: message {nth} has reached {to}; its delivery report queued for SMS in {REPORT_DELAY_S} s"
                ));
            }
        }
    }

    /// The messages the phone sent since the last call, oldest first, each numbered as the log has it.
    pub fn take_sent(&mut self) -> Vec<Message> {
        let mut sent = core::mem::take(&mut self.sent);
        for m in &mut sent {
            m.id = self.order(m.id);
        }
        sent
    }

    /// Message `m`'s `m-notification-ind`, and the octets of the message it announces.
    fn notification(&self, m: &Message) -> (Vec<u8>, u32) {
        let size = self.retrieve_conf(m).len() as u32;
        let n = pdu::notification(&tid_of(m.id), &m.from, &m.subject, size, EXPIRY_S, &location(m.id));
        (n, size)
    }

    /// The messages the phone would not take since the last call, oldest first.
    pub fn take_refused(&mut self) -> Vec<Refused> {
        core::mem::take(&mut self.refused)
    }

    /// Message `m`'s `m-retrieve-conf`.
    fn retrieve_conf(&self, m: &Message) -> Vec<u8> {
        pdu::retrieve_conf(
            &pdu::Envelope {
                tid: &tid_of(m.id),
                message_id: &message_id(m.id),
                date: m.date,
                from: &m.from,
                to: &m.to,
                subject: &m.subject,
            },
            &m.parts,
        )
    }

    /// Answers the phone's request `r` to [`HOST`].
    pub fn serve(&mut self, r: &gate::Req) -> gate::Resp {
        let (_, path) = gate::split(&r.url);
        if r.method == "POST" {
            return self.post(r);
        }
        if r.method == "GET" || r.method == "HEAD" {
            let id = path.strip_prefix("/m/").and_then(|k| k.parse::<u32>().ok());
            if let Some(i) = id.and_then(|id| self.inbox.iter().position(|w| w.msg.id == id)) {
                let body = self.retrieve_conf(&self.inbox[i].msg);
                self.inbox[i].fetched = self.inbox[i].fetched.saturating_add(1);
                self.n_fetched = self.n_fetched.wrapping_add(1);
                self.answered(self.inbox[i].msg.id);
                let id = self.order(self.inbox[i].msg.id);
                self.note(format_args!(
                    "the MMSC: the phone fetched message {id} ({} octets)",
                    body.len()
                ));
                let mut a = gate::Resp::ok(pdu::MEDIA, if r.method == "HEAD" { Vec::new() } else { body });
                a.what = alloc::format!("MMS message {id}");
                return a;
            }
            self.note(format_args!("the MMSC: the phone asked for {path}: no such message"));
        }
        let mut a = gate::Resp::ok("text/plain", Vec::from(&b"no such message\n"[..]));
        a.status = 404;
        a
    }

    /// Answers a PDU the phone POSTed.
    fn post(&mut self, r: &gate::Req) -> gate::Resp {
        let Some(p) = pdu::read(&r.body, PARTS_MAX) else {
            self.note(format_args!(
                "the MMSC: the phone posted {} octets that are no MMS PDU",
                r.body.len()
            ));
            let mut a = gate::Resp::ok("text/plain", Vec::from(&b"not an MMS PDU\n"[..]));
            a.status = 400;
            return a;
        };
        let mut a = gate::Resp::ok("text/plain", Vec::new());
        match p.kind {
            pdu::ty::SEND_REQ => {
                let id = self.number();
                self.n_sent = self.n_sent.wrapping_add(1);
                let nth = self.order(id);
                let mut to = p.to.clone();
                to.extend(p.cc.iter().cloned());
                to.extend(p.bcc.iter().cloned());
                to.truncate(TO_MAX);
                let msg = Message {
                    id,
                    from: String::new(),
                    to,
                    subject: p.subject.clone(),
                    date: self.clock,
                    parts: p.parts.clone(),
                };
                self.note(format_args!(
                    "the MMSC: the phone sent message {nth} to {}: {} part(s) ({}), {} octets, MMS {}.{}",
                    if msg.to.is_empty() {
                        String::from("nobody")
                    } else {
                        msg.to.join(", ")
                    },
                    msg.parts.len(),
                    msg.types(),
                    r.body.len(),
                    (p.version >> 4) & 7,
                    p.version & 15
                ));
                if self.sent.len() >= SENT_MAX {
                    let old = self.sent.remove(0);
                    self.note(format_args!(
                        "the MMSC: message {} the phone sent dropped, never taken by the host",
                        self.order(old.id)
                    ));
                }
                let echo = self
                    .echo
                    .then(|| (msg.to.first().cloned(), msg.subject.clone(), msg.parts.clone()));
                if p.report {
                    self.report(id, &msg.to);
                }
                self.sent.push(msg);
                a = gate::Resp::ok(pdu::MEDIA, pdu::send_conf(&p.tid, pdu::RESPONSE_OK, &message_id(id)));
                a.what = alloc::format!("MMS message {nth} sent");
                if let Some((from, subject, parts)) = echo {
                    let from = from.unwrap_or_else(|| String::from(ECHO_FROM));
                    match self.deliver_as(&from, &subject, parts, false, ECHO_DELAY_S) {
                        Ok(e) => self.note(format_args!(
                            "the MMSC: message {nth} echoed back to the phone as message {e}"
                        )),
                        Err(why) => self.note(format_args!("the MMSC: message {nth} not echoed: {why}")),
                    }
                }
            }
            pdu::ty::NOTIFYRESP_IND | pdu::ty::ACKNOWLEDGE_IND => {
                let status = if p.kind == pdu::ty::ACKNOWLEDGE_IND {
                    pdu::status::RETRIEVED
                } else {
                    p.status
                };
                let at = self.inbox.iter().position(|w| tid_of(w.msg.id) == p.tid);
                if let Some(i) = at {
                    self.answered(self.inbox[i].msg.id);
                }
                match (at, status) {
                    (Some(_), pdu::status::DEFERRED) | (None, _) => {
                        self.note(format_args!(
                            "the MMSC: the phone says {} of transaction {}",
                            pdu::status::name(status),
                            p.tid
                        ));
                    }
                    (Some(i), s) => {
                        let w = self.inbox.remove(i);
                        if s == pdu::status::RETRIEVED {
                            self.n_retrieved = self.n_retrieved.wrapping_add(1);
                            self.note(format_args!(
                                "the MMSC: message {} retrieved by the phone ({})",
                                self.order(w.msg.id),
                                pdu::ty::name(p.kind)
                            ));
                        } else {
                            self.n_rejected = self.n_rejected.wrapping_add(1);
                            self.note(format_args!(
                                "the MMSC: message {} refused by the phone ({}: {})",
                                self.order(w.msg.id),
                                pdu::ty::name(p.kind),
                                pdu::status::name(s)
                            ));
                            // expired is no refusal
                            if matches!(s, pdu::status::REJECTED | pdu::status::UNRECOGNISED) {
                                self.refused.push(Refused {
                                    id: self.order(w.msg.id),
                                    octets: u32::try_from(w.msg.octets()).unwrap_or(u32::MAX),
                                    unknown: s == pdu::status::UNRECOGNISED,
                                });
                            }
                        }
                    }
                }
            }
            k => {
                self.note(format_args!("the MMSC: the phone posted {}", pdu::ty::name(k)));
            }
        }
        a
    }
}
